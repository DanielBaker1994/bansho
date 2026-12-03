//! Port of `ScreenshotText.swift` — the copy-text (OCR) model.
//!
//! `ShotOCR::join` / `summary` are pure; `recognize` drives Vision
//! (`VNRecognizeTextRequest`, `.accurate`) over a `CGImage`, applying the
//! Swift crop-upscale rule (a capture under `MIN_HEIGHT` is doubled first).

use super::screenshot_annotations::Rect;

#[cfg(target_os = "macos")]
use core::ptr;
#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2::AnyThread;
#[cfg(target_os = "macos")]
use objc2_core_graphics::{
    kCGColorSpaceSRGB, CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext,
    CGImage, CGImageAlphaInfo, CGInterpolationQuality,
};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSArray, NSDictionary, NSPoint, NSRect, NSSize, NSString};
#[cfg(target_os = "macos")]
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};

#[derive(Clone, Debug, PartialEq)]
pub struct ShotOCRConfig {
    pub languages: Vec<String>,
    pub correction: bool,
    /// Vision's `.accurate` level instead of `.fast` (`[screenshot]
    /// text-accuracy`). Measured on macOS 27 (26A428), M2: the first
    /// `.accurate` call ever compiles the model (~43 s at default QoS, ~220 s
    /// at background QoS) into `~/Library/Caches/<bundle id>/
    /// com.apple.e5rt.e5bundlecache/<OS build>/`; every later process with
    /// the same bundle id loads it in ~150 ms (relaunches, rebuilds and
    /// re-signs included). Then 50–170 ms a drag, and far better than
    /// `.fast` (code 28% → 2% char errors, any non-Latin script).
    pub accurate: bool,
    /// `text-accuracy = auto`: load `.accurate` in the background at start
    /// ([`ShotOCR::warm_up_in_background`]) and use it once it is ready (or
    /// once another bansho process compiled it, [`ShotOCR::accurate_cached`]),
    /// `.fast` until then.
    pub auto_accurate: bool,
}

/// Whether this process has loaded Vision's `.accurate` model (set by the
/// background warm-up when `auto_accurate`).
static ACCURATE_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl Default for ShotOCRConfig {
    fn default() -> Self {
        ShotOCRConfig {
            languages: Vec::new(),
            correction: false,
            accurate: false,
            auto_accurate: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShotOCRLine {
    pub text: String,
    pub bounding_box: Rect,
}

impl ShotOCRLine {
    pub fn new(text: &str, bounding_box: Rect) -> Self {
        ShotOCRLine {
            text: text.to_string(),
            bounding_box,
        }
    }
}

pub struct ShotOCR;

impl ShotOCR {
    pub const MIN_HEIGHT: i64 = 64;

    /// Swift's crop-upscale rule: an image shorter than `MIN_HEIGHT` is
    /// upscaled 2× before recognition.
    pub fn upscale_factor(height: i64) -> i64 {
        if height < Self::MIN_HEIGHT {
            2
        } else {
            1
        }
    }

    /// Pixel budget for the upscaled `.fast` input: the largest of 3× / 2×
    /// that stays under it is used.
    pub const FAST_UPSCALE_BUDGET: i64 = 16_000_000;

    /// The scale to recognise at. `.fast` misreads small screen text at
    /// native size: "Owner" came out "Owne r" on a Retina capture of an
    /// 11 pt monospace table (fixed at 3×, still split at 2×), and
    /// "2026_11_27" as "2026 11 27" (fixed at 2×). Cost on an M2: +15 ms for
    /// a 600×130 px drag at 3×, but a whole 3420×2214 screen goes 150 →
    /// 350 ms at 2× and 650 ms at 3×. So `.fast` takes the biggest of 3× / 2×
    /// whose result fits [`Self::FAST_UPSCALE_BUDGET`] (a typical drag gets
    /// 3×, a whole laptop screen 1×). `.accurate` keeps the Swift rule.
    pub fn scale_for(width: i64, height: i64, accurate: bool) -> i64 {
        let px = width.saturating_mul(height);
        if !accurate {
            for k in [3, 2] {
                if px.saturating_mul(k * k) <= Self::FAST_UPSCALE_BUDGET {
                    return k;
                }
            }
        }
        Self::upscale_factor(height)
    }

    /// The clean-up every Copy Text gets: Vision reads `<` / `>` on screen
    /// as the single guillemets `‹` / `›` (even with correction off: `c <= d`
    /// came out `c ‹= d`), then [`Self::tidy_paths`].
    pub fn tidy(text: &str) -> String {
        Self::tidy_paths(&text.replace('\u{2039}', "<").replace('\u{203A}', ">"))
    }

    /// Undo the space `.fast` puts before a file extension in a path:
    /// "/x/daemon. log" → "/x/daemon.log". Only when the word before the dot
    /// holds a `/` and the word after is a short lowercase extension, so
    /// prose ("End. Next", "and/or. Then") is left alone.
    pub fn tidy_paths(text: &str) -> String {
        text.split('\n')
            .map(|line| {
                let mut out = String::with_capacity(line.len());
                let mut rest = line;
                while let Some(i) = rest.find(". ") {
                    let (head, tail) = rest.split_at(i + 1);
                    let word_start = head.rfind([' ', '\t']).map(|j| j + 1).unwrap_or(0);
                    let word = &head[word_start..];
                    let ext_len = tail[1..]
                        .chars()
                        .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                        .count();
                    let ext_end = tail[1..].chars().nth(ext_len);
                    let ext_ok = (1..=5).contains(&ext_len)
                        && ext_end.is_none_or(|c| c.is_whitespace() || ",;:)]'\"".contains(c));
                    out.push_str(head);
                    if word.contains('/') && word.len() > 2 && ext_ok {
                        rest = &tail[1..];
                    } else {
                        rest = tail;
                    }
                }
                out.push_str(rest);
                out
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Vision boxes are normalized with a bottom-left origin; `join` wants
    /// pixel coordinates with a top-left origin.
    pub fn map_box(
        min_x: f64,
        min_y: f64,
        width: f64,
        height: f64,
        img_w: f64,
        img_h: f64,
    ) -> Rect {
        Rect::new(
            min_x * img_w,
            (1.0 - (min_y + height)) * img_h,
            width * img_w,
            height * img_h,
        )
    }

    /// [`Self::recognize`], but `.accurate` runs on a worker thread (joined,
    /// ~55 ms): on the app's main thread it failed every time with
    /// "CRImageReaderError error 1" after the background warm-up had loaded
    /// the model, while the same request on a plain thread read the text.
    #[cfg(target_os = "macos")]
    pub fn recognize_text(img: &CGImage, cfg: &ShotOCRConfig) -> Vec<ShotOCRLine> {
        if !cfg.accurate || objc2::MainThreadMarker::new().is_none() {
            let lines = Self::recognize(img, cfg);
            if lines.is_empty() && cfg.accurate {
                return Self::recognize(img, &ShotOCRConfig { accurate: false, ..cfg.clone() });
            }
            return lines;
        }
        struct ImgRef<'a>(&'a CGImage);
        // SAFETY: a CGImage is immutable and thread-safe (CoreGraphics); the
        // scoped worker is joined before `img` goes out of scope.
        unsafe impl Send for ImgRef<'_> {}
        let r = ImgRef(img);
        let cfg2 = cfg.clone();
        let out = std::thread::scope(|sc| {
            sc.spawn(move || {
                let r = r;
                Self::recognize(r.0, &cfg2)
            })
            .join()
        });
        match out {
            Ok(lines) if !lines.is_empty() => lines,
            // `.accurate` read nothing (or failed): never leave the user with
            // "No text found" — read it again with `.fast`.
            _ => Self::recognize(img, &ShotOCRConfig { accurate: false, ..cfg.clone() }),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn recognize(img: &CGImage, cfg: &ShotOCRConfig) -> Vec<ShotOCRLine> {
        let scale = Self::scale_for(
            CGImage::width(Some(img)) as i64,
            CGImage::height(Some(img)) as i64,
            cfg.accurate,
        ) as usize;
        // Always redrawn into plain 8-bit sRGB RGBA, even at 1x: `.accurate`
        // refuses the capture's own pixel format (a 16-bit / display-profile
        // bitmap from the PNG decode) with "CRImageReaderError error 1" and
        // reads nothing; `.fast` happened to accept it.
        let upscaled_owner = upscaled(img, scale.max(1));
        let input: &CGImage = upscaled_owner.as_deref().unwrap_or(img);

        let req = VNRecognizeTextRequest::new();
        req.setRecognitionLevel(if cfg.accurate {
            VNRequestTextRecognitionLevel::Accurate
        } else {
            VNRequestTextRecognitionLevel::Fast
        });
        req.setUsesLanguageCorrection(cfg.correction);
        if cfg.languages.is_empty() {
            req.setAutomaticallyDetectsLanguage(true);
        } else {
            let langs: Vec<Retained<NSString>> =
                cfg.languages.iter().map(|s| NSString::from_str(s)).collect();
            req.setRecognitionLanguages(&NSArray::from_retained_slice(&langs));
        }

        let options = NSDictionary::dictionary();
        let handler = unsafe {
            VNImageRequestHandler::initWithCGImage_options(
                VNImageRequestHandler::alloc(),
                input,
                &options,
            )
        };
        let req_ref: &VNRequest = unsafe { &*(Retained::as_ptr(&req) as *const VNRequest) };
        if let Err(e) = handler.performRequests_error(&NSArray::arrayWithObject(req_ref)) {
            crate::app::logging::ws_log(&format!(
                "screenshot: OCR ({}) failed: {}",
                if cfg.accurate { "accurate" } else { "fast" },
                e.localizedDescription()
            ));
            return Vec::new();
        }

        let w = CGImage::width(Some(img)) as f64;
        let h = CGImage::height(Some(img)) as f64;
        let mut out = Vec::new();
        if let Some(results) = req.results() {
            for o in results.iter() {
                let Some(top) = o.topCandidates(1).firstObject() else {
                    continue;
                };
                let text = top.string().to_string();
                if text.trim().is_empty() {
                    continue;
                }
                let b = unsafe { o.boundingBox() };
                out.push(ShotOCRLine::new(
                    &text,
                    Self::map_box(b.origin.x, b.origin.y, b.size.width, b.size.height, w, h),
                ));
            }
        }
        out
    }

    /// Live Text (VisionKit `ImageAnalyzer`) on encoded image bytes, through
    /// the `bin/ks-livetext` helper (the API is Swift-only on macOS). Copy
    /// Text's stand-in for `.fast` while `.accurate` is still compiling: Live
    /// Text runs in a system service, so it reads at accurate quality with no
    /// per-app compile (~0.1–0.5 s a call; ~3 s if the service was cold). Text
    /// only, no boxes: table columns become lines. `None` when the helper is
    /// missing, fails, times out (10 s) or reads nothing.
    #[cfg(target_os = "macos")]
    pub fn live_text(png: &[u8]) -> Option<String> {
        use std::io::Read;
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let helper = Self::live_text_helper()?;
        let tmp = std::env::temp_dir().join(format!(
            "ks-livetext-{}-{}.png",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&tmp, png).ok()?;
        let child = std::process::Command::new(&helper)
            .arg(&tmp)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn();
        let out = child.ok().and_then(|mut child| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        let mut s = String::new();
                        child.stdout.take()?.read_to_string(&mut s).ok()?;
                        return status.success().then_some(s);
                    }
                    Ok(None) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(15))
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return None;
                    }
                }
            }
        });
        let _ = std::fs::remove_file(&tmp);
        out.filter(|s| !s.trim().is_empty())
    }

    /// The built `ks-livetext`: the installed app's copy, else the checkout's.
    #[cfg(target_os = "macos")]
    fn live_text_helper() -> Option<std::path::PathBuf> {
        let paths = crate::app::paths::Paths::from_env();
        [
            std::path::Path::new(paths.asset_dir()).join("bin/ks-livetext"),
            std::path::PathBuf::from(crate::app::paths::resolve_app_path("~/.config/bansho/bin/ks-livetext")),
        ]
        .into_iter()
        .find(|p| p.is_file())
    }

    /// Which reader a Copy Text uses: `.accurate` when it is ready, else
    /// (`auto` only) Live Text while it compiles, else `.fast`.
    pub fn reader(accurate_now: bool, auto_accurate: bool) -> &'static str {
        if accurate_now {
            "accurate"
        } else if auto_accurate {
            "livetext"
        } else {
            "fast"
        }
    }

    /// Every QR / barcode payload in `img`, top to bottom (Vision's barcode
    /// request; empty when there is none or it fails).
    #[cfg(target_os = "macos")]
    pub fn barcodes(img: &CGImage) -> Vec<String> {
        use objc2_vision::VNDetectBarcodesRequest;
        let req = unsafe { VNDetectBarcodesRequest::new() };
        let options = NSDictionary::dictionary();
        let handler = unsafe {
            VNImageRequestHandler::initWithCGImage_options(VNImageRequestHandler::alloc(), img, &options)
        };
        let req_ref: &VNRequest = unsafe { &*(Retained::as_ptr(&req) as *const VNRequest) };
        if handler.performRequests_error(&NSArray::arrayWithObject(req_ref)).is_err() {
            return Vec::new();
        }
        let mut found: Vec<(f64, String)> = Vec::new();
        if let Some(results) = unsafe { req.results() } {
            for o in results.iter() {
                let Some(p) = (unsafe { o.payloadStringValue() }) else { continue };
                let p = p.to_string();
                if p.trim().is_empty() || found.iter().any(|(_, q)| *q == p) {
                    continue;
                }
                // Vision's origin is bottom-left: a higher y is nearer the top.
                let y = unsafe { o.boundingBox() }.origin.y;
                found.push((-y, p));
            }
        }
        found.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        found.into_iter().map(|(_, p)| p).collect()
    }

    pub fn join(lines: &[ShotOCRLine]) -> String {
        ShotOCR::join_columns(lines, 0.0)
    }

    /// Most leading spaces [`ShotOCR::join_columns`] gives a row: deeper
    /// offsets are centred text (a button row, a heading), not indentation.
    pub const MAX_INDENT: usize = 24;

    /// [`ShotOCR::join`], but two blocks on one row whose horizontal gap is
    /// wider than `column_gap` × the line height are joined with a tab
    /// instead of a space — table columns survive the copy (`[screenshot]
    /// text-column-gap`; `0` = always a space, the Swift behavior). A tab only
    /// when another row has a block on the same left (or right) edge: a lone
    /// wide gap in code or prose stays a space. Rows that start right of the
    /// block's left margin keep that offset as leading spaces (offset ÷ the
    /// average character width), so pasted code keeps its indentation.
    pub fn join_columns(lines: &[ShotOCRLine], column_gap: f64) -> String {
        let mut sorted = lines.to_vec();
        sorted.sort_by(|a, b| {
            a.bounding_box
                .mid_y()
                .partial_cmp(&b.bounding_box.mid_y())
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut rows: Vec<Vec<ShotOCRLine>> = Vec::new();
        for l in sorted {
            let mut placed = false;
            if let Some(i) = rows.len().checked_sub(1) {
                let band = rows[i][0].bounding_box;
                if (band.min_y()..=band.max_y()).contains(&l.bounding_box.mid_y())
                    || (l.bounding_box.min_y()..=l.bounding_box.max_y()).contains(&band.mid_y())
                {
                    rows[i].push(l.clone());
                    placed = true;
                }
            }
            if !placed {
                rows.push(vec![l]);
            }
        }
        for row in rows.iter_mut() {
            row.sort_by(|a, b| {
                a.bounding_box
                    .min_x()
                    .partial_cmp(&b.bounding_box.min_x())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }

        // Average character width over every block (box width ÷ characters).
        let (mut wsum, mut csum) = (0.0, 0usize);
        for l in rows.iter().flatten() {
            let n = l.text.trim().chars().count();
            if n > 0 && l.bounding_box.w > 0.0 {
                wsum += l.bounding_box.w;
                csum += n;
            }
        }
        let cw = if csum > 0 { wsum / csum as f64 } else { 0.0 };
        let left = rows
            .iter()
            .map(|r| r[0].bounding_box.min_x())
            .fold(f64::INFINITY, f64::min);
        // Indent only against a real margin: two or more rows start on it.
        let margin_rows = rows
            .iter()
            .filter(|r| cw > 0.0 && r[0].bounding_box.min_x() - left < cw * 0.5)
            .count();

        let shares_edge = |ri: usize, cell: &Rect, tol: f64| {
            rows.iter().enumerate().any(|(rj, r)| {
                rj != ri
                    && r.iter().any(|o| {
                        (o.bounding_box.min_x() - cell.min_x()).abs() <= tol
                            || (o.bounding_box.max_x() - cell.max_x()).abs() <= tol
                    })
            })
        };

        let mut out = String::new();
        let mut prev: Option<Rect> = None;
        for (ri, row) in rows.iter().enumerate() {
            let mut b = row[0].bounding_box;
            for l in row.iter().skip(1) {
                b = b.union(&l.bounding_box);
            }
            if let Some(p) = prev {
                out.push('\n');
                let lh = p.h.min(b.h);
                if b.min_y() - p.max_y() > lh {
                    out.push('\n');
                }
            }
            if margin_rows >= 2 {
                let indent = ((row[0].bounding_box.min_x() - left) / cw).round();
                if indent >= 1.0 && indent <= Self::MAX_INDENT as f64 {
                    out.push_str(&" ".repeat(indent as usize));
                }
            }
            let mut prev_cell: Option<Rect> = None;
            for l in row {
                if let Some(p) = prev_cell {
                    let gap = l.bounding_box.min_x() - p.max_x();
                    let lh = p.h.min(l.bounding_box.h);
                    let tab = column_gap > 0.0
                        && lh > 0.0
                        && gap > column_gap * lh
                        && shares_edge(ri, &l.bounding_box, (lh * 0.6).max(cw));
                    out.push(if tab { '\t' } else { ' ' });
                }
                out.push_str(l.text.trim());
                prev_cell = Some(l.bounding_box);
            }
            prev = Some(b);
        }
        out.trim_end().trim_start_matches('\n').to_string()
    }

    pub fn text(lines: &[ShotOCRLine]) -> String {
        ShotOCR::join(lines)
    }

    /// `String(text.prefix(max))` — keep at most `max` Unicode scalars. The
    /// `lastOutput["text"]` field is capped at 4000 so a giant capture cannot
    /// balloon the socket `state` JSON.
    pub fn truncate(s: &str, max: usize) -> String {
        if s.chars().count() <= max {
            s.to_string()
        } else {
            s.chars().take(max).collect()
        }
    }

    pub fn summary(s: &str) -> String {
        let n = s.split('\n').filter(|x| !x.is_empty()).count();
        if n > 1 {
            format!("{} lines", n)
        } else {
            format!("{} characters", s.chars().count())
        }
    }

    /// `ShotOCR.warmUp`: draw a small "Warm up text" bitmap with CoreText and
    /// run a recognition pass over it, returning the elapsed milliseconds.
    /// `0` when the bitmap context cannot be created. CoreGraphics, CoreText
    /// and Vision only, so any thread; launch prewarms use
    /// [`Self::warm_up_in_background`].
    /// `may_compile`: this process may pay the one-time `.accurate` compile
    /// (only the process that owns Hyper+X, the quick agent, passes `true`).
    /// Others load `.accurate` only once it is compiled (~150 ms).
    #[cfg(target_os = "macos")]
    pub fn warm_up_in_background(cfg: ShotOCRConfig, may_compile: bool) {
        // Never on the main thread: a cold Vision load compiles the text model
        // for the Neural Engine and can take many seconds — on main it froze
        // the freshly launched window (2026-11-25 stall sample).
        let _ = std::thread::Builder::new().name("ks-ocr-warmup".into()).spawn(move || {
            // QOS_CLASS_UTILITY (0x11): off the P-core rush, but not
            // QOS_CLASS_BACKGROUND, which made the one-time `.accurate`
            // compile take ~220 s instead of ~43 s (measured 2026-12-03).
            extern "C" {
                fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
            }
            unsafe {
                let _ = pthread_set_qos_class_self_np(0x11, 0);
            }
            let ms = ShotOCR::warm_up(&cfg);
            crate::app::logging::ws_log(&format!("screenshot: OCR warm-up {ms} ms (background)"));
            if !(cfg.auto_accurate && !cfg.accurate) {
                return;
            }
            let cached = Self::accurate_cached();
            if !cached && !may_compile {
                crate::app::logging::ws_log("screenshot: accurate OCR not compiled yet (the quick agent compiles it); fast until then");
                return;
            }
            let acc = ShotOCRConfig { accurate: true, ..cfg.clone() };
            let (ms, lines) = ShotOCR::warm_up_lines(&acc);
            if lines > 0 {
                ACCURATE_READY.store(true, std::sync::atomic::Ordering::SeqCst);
                Self::mark_accurate_cached();
                let how = if cached { "loaded from the model cache" } else { "compiled once for this bundle id + macOS build" };
                crate::app::logging::ws_log(&format!("screenshot: accurate OCR ready after {ms} ms ({how})"));
            } else {
                crate::app::logging::ws_log(&format!("screenshot: accurate OCR did not load ({ms} ms); staying on fast"));
            }
        });
    }

    /// Whether `.accurate` is loaded in this process (see `auto_accurate`).
    pub fn accurate_ready() -> bool {
        ACCURATE_READY.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The level a Copy Text uses now: explicit `accurate`, or `auto` once
    /// the accurate model is ready here or compiled by another bansho process
    /// (then this one loads it in ~150 ms on first use).
    pub fn use_accurate(accurate: bool, auto_accurate: bool) -> bool {
        accurate || (auto_accurate && (Self::accurate_ready() || Self::accurate_cached()))
    }

    /// Our marker beside Vision's compiled-model cache:
    /// `~/Library/Caches/<bundle id>/bansho-ocr-accurate`, holding the macOS
    /// build it was compiled on. Kept in the same folder so a cache purge
    /// drops both. `None` outside an app bundle (tests, CLIs).
    #[cfg(target_os = "macos")]
    fn accurate_marker() -> Option<(std::path::PathBuf, String)> {
        let bid = objc2_foundation::NSBundle::mainBundle().bundleIdentifier()?.to_string();
        let home = std::env::var("HOME").ok()?;
        let dir = std::path::Path::new(&home).join("Library/Caches").join(bid);
        let ver = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersionString().to_string();
        Some((dir, Self::os_build(&ver)?.to_string()))
    }

    /// `"Version 27.0 (Build 26A428)"` → `"26A428"`.
    pub fn os_build(version: &str) -> Option<&str> {
        let i = version.find("Build ")? + "Build ".len();
        let b = version[i..].trim_end_matches(')').trim();
        (!b.is_empty()).then_some(b)
    }

    /// The `.accurate` model is compiled for this bundle id and macOS build:
    /// our marker names this build and Vision's cache folder for it holds
    /// at least the three `.accurate` bundles (the fast model adds two).
    #[cfg(target_os = "macos")]
    pub fn accurate_cached() -> bool {
        let Some((dir, build)) = Self::accurate_marker() else { return false };
        let marked = std::fs::read_to_string(dir.join("bansho-ocr-accurate")).map(|s| s.trim() == build).unwrap_or(false);
        let entries = std::fs::read_dir(dir.join("com.apple.e5rt.e5bundlecache").join(&build))
            .map(|d| d.flatten().filter(|e| std::fs::read_dir(e.path()).map(|mut x| x.next().is_some()).unwrap_or(false)).count())
            .unwrap_or(0);
        marked && entries >= 3
    }

    #[cfg(not(target_os = "macos"))]
    pub fn accurate_cached() -> bool {
        false
    }

    #[cfg(target_os = "macos")]
    fn mark_accurate_cached() {
        if let Some((dir, build)) = Self::accurate_marker() {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("bansho-ocr-accurate"), format!("{build}\n"));
        }
    }

    #[cfg(target_os = "macos")]
    pub fn warm_up(cfg: &ShotOCRConfig) -> i64 {
        Self::warm_up_lines(cfg).0
    }

    /// [`Self::warm_up`] plus how many lines it read (0 = the model did not
    /// work).
    #[cfg(target_os = "macos")]
    pub fn warm_up_lines(cfg: &ShotOCRConfig) -> (i64, usize) {
        use objc2::runtime::AnyObject;
        use objc2_core_graphics::CGColor;
        use objc2_core_text::{
            kCTFontAttributeName, kCTForegroundColorAttributeName, CTFont, CTLine,
        };
        use objc2_foundation::{NSMutableAttributedString, NSRange};

        let start = std::time::Instant::now();
        let (w, h) = (240i64, 48i64);
        let Some(space) = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })) else {
            return (0, 0);
        };
        let Some(ctx) = (unsafe {
            CGBitmapContextCreate(
                ptr::null_mut(),
                w as usize,
                h as usize,
                8,
                0,
                Some(&*space),
                CGImageAlphaInfo::PremultipliedLast.0,
            )
        }) else {
            return (0, 0);
        };
        let white = CGColor::new_srgb(1.0, 1.0, 1.0, 1.0);
        CGContext::set_fill_color_with_color(Some(&*ctx), Some(&*white));
        CGContext::fill_rect(
            Some(&*ctx),
            NSRect::new(NSPoint::ZERO, NSSize::new(w as f64, h as f64)),
        );
        let name = NSString::from_str("Helvetica");
        let font: Retained<CTFont> =
            unsafe { CTFont::with_name(ffi_cast(&*name), 24.0, ptr::null()).into() };
        let text = NSString::from_str("Warm up text");
        let attr =
            NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &text);
        let len = text.len_utf16();
        let font_obj: &AnyObject = ffi_cast(&*font);
        unsafe {
            attr.addAttribute_value_range(
                ffi_cast::<_, NSString>(kCTFontAttributeName),
                font_obj,
                NSRange::new(0, len),
            );
        }
        let black = CGColor::new_srgb(0.0, 0.0, 0.0, 1.0);
        let color_obj: &AnyObject = ffi_cast(&*black);
        unsafe {
            attr.addAttribute_value_range(
                ffi_cast::<_, NSString>(kCTForegroundColorAttributeName),
                color_obj,
                NSRange::new(0, len),
            );
        }
        let line: Retained<CTLine> =
            unsafe { CTLine::with_attributed_string(ffi_cast(&*attr)).into() };
        CGContext::set_text_position(Some(&*ctx), 8.0, 14.0);
        unsafe { line.draw(&ctx) };
        let lines = CGBitmapContextCreateImage(Some(&*ctx)).map(|img| Self::recognize(&img, cfg).len()).unwrap_or(0);
        (start.elapsed().as_millis() as i64, lines)
    }
}

/// Toll-free reinterpret one CoreFoundation reference as another (mirrors the
/// `ffi_cast` helper in `views/screenshot.rs`).
#[cfg(target_os = "macos")]
fn ffi_cast<T, U>(r: &T) -> &U {
    unsafe { &*(r as *const T as *const U) }
}

#[cfg(target_os = "macos")]
fn upscaled(img: &CGImage, k: usize) -> Option<impl std::ops::Deref<Target = CGImage>> {
    let iw = CGImage::width(Some(img));
    let ih = CGImage::height(Some(img));
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let ctx = unsafe {
        CGBitmapContextCreate(
            ptr::null_mut(),
            iw * k,
            ih * k,
            8,
            0,
            Some(&*space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }?;
    CGContext::set_interpolation_quality(Some(&*ctx), CGInterpolationQuality::High);
    CGContext::draw_image(
        Some(&*ctx),
        NSRect::new(NSPoint::ZERO, NSSize::new((iw * k) as f64, (ih * k) as f64)),
        Some(img),
    );
    CGBitmapContextCreateImage(Some(&*ctx))
}

/// PNG width/height from the `IHDR` chunk (be u32s at bytes 16..24); `None`
/// when the bytes are not a PNG. Pure std (W6-D).
fn png_size(png: &[u8]) -> Option<(f64, f64)> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if png.len() < 24 || !png.starts_with(&SIG) || png[12..16] != b"IHDR"[..] {
        return None;
    }
    let be = |i: usize| u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]) as f64;
    Some((be(16), be(20)))
}

/// Parse `tesseract <image> stdout` output. The plain-text mode emits no
/// bounding boxes, so each non-empty line is boxed full-width (`img_w`) and
/// stacked to fill `img_h` (one equal band per line) — enough for
/// [`ShotOCR::join`] to keep tesseract's top→bottom reading order.
fn parse_tesseract_stdout(stdout: &str, img_w: f64, img_h: f64) -> Vec<ShotOCRLine> {
    let texts: Vec<&str> = stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if texts.is_empty() {
        return Vec::new();
    }
    let w = if img_w > 0.0 { img_w } else { 1.0 };
    let lh = if img_h > 0.0 { img_h / texts.len() as f64 } else { 1.0 };
    texts
        .into_iter()
        .enumerate()
        .map(|(i, t)| ShotOCRLine::new(t, Rect::new(0.0, i as f64 * lh, w, lh)))
        .collect()
}

/// Vision-style codes (`en-US`) → tesseract's (`en`), dropping region suffix
/// and duplicates; `None` when nothing usable is left (tesseract default).
fn tesseract_langs(languages: &[String]) -> Option<String> {
    let mut out: Vec<String> = Vec::new();
    for l in languages {
        let b = l.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
        if !b.is_empty() && b.chars().all(|c| c.is_ascii_alphabetic()) && !out.contains(&b) {
            out.push(b);
        }
    }
    if out.is_empty() { None } else { Some(out.join("+")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(t: &str, x: f64, y: f64) -> ShotOCRLine {
        ShotOCRLine::new(t, Rect::new(x, y, 100.0, 20.0))
    }

    #[test]
    fn join_empty_and_rows() {
        assert_eq!(ShotOCR::join(&[]), "", "nothing → empty");
        assert_eq!(
            ShotOCR::join(&[line("second", 0.0, 30.0), line("first", 0.0, 0.0)]),
            "first\nsecond",
            "rows top → bottom"
        );
        assert_eq!(
            ShotOCR::join(&[line("right", 200.0, 2.0), line("left", 0.0, 0.0)]),
            "left right",
            "one row, left → right"
        );
        assert_eq!(
            ShotOCR::join(&[line("a", 0.0, 0.0), line("b", 0.0, 25.0), line("c", 0.0, 90.0)]),
            "a\nb\n\nc",
            "a tall gap = a paragraph"
        );
        assert_eq!(ShotOCR::join(&[line("  pad  ", 0.0, 0.0)]), "pad", "trimmed");
    }

    #[test]
    fn join_columns_tabs_wide_gaps_only() {
        // Boxes are 100 wide, 20 tall: x=110 is a 10 pt gap, x=300 a 100 pt one.
        // Two rows, so the x=300 column edge is shared.
        let rows = [
            line("Name", 0.0, 0.0), line("In", 110.0, 0.0), line("Owner", 300.0, 0.0),
            line("a.pdf", 0.0, 30.0), line("Docs", 110.0, 30.0), line("daniel", 300.0, 30.0),
        ];
        assert_eq!(
            ShotOCR::join_columns(&rows, 1.5),
            "Name In\tOwner\na.pdf Docs\tdaniel",
            "only the wide gap tabs"
        );
        assert_eq!(ShotOCR::join_columns(&rows, 0.0), "Name In Owner\na.pdf Docs daniel", "0 = the old join");
        assert_eq!(ShotOCR::join(&rows), ShotOCR::join_columns(&rows, 0.0));
    }

    fn boxed(t: &str, x: f64, y: f64, w: f64) -> ShotOCRLine {
        ShotOCRLine::new(t, Rect::new(x, y, w, 20.0))
    }

    #[test]
    fn join_columns_tabs_need_a_shared_edge() {
        // One wide gap on one row only (code, prose): a space, not a tab.
        let lone = [line("let v", 0.0, 0.0), line("= vec![]", 300.0, 0.0), line("next line", 0.0, 30.0)];
        assert_eq!(ShotOCR::join_columns(&lone, 1.0), "let v = vec![]\nnext line");
        // Right-aligned numbers share a right edge: still a column.
        let right = [
            boxed("Size", 0.0, 0.0, 40.0), boxed("12 KB", 300.0, 0.0, 50.0),
            boxed("Total", 0.0, 30.0, 50.0), boxed("1.2 MB", 290.0, 30.0, 60.0),
        ];
        assert_eq!(ShotOCR::join_columns(&right, 1.0), "Size\t12 KB\nTotal\t1.2 MB");
    }

    #[test]
    fn join_columns_keeps_indentation() {
        // 10 px per character: an 8-char line is 80 wide.
        let code = [
            boxed("fn main", 0.0, 0.0, 70.0),
            boxed("let x = 1;", 40.0, 25.0, 100.0),
            boxed("if x {", 40.0, 50.0, 60.0),
            boxed("go();", 80.0, 75.0, 50.0),
            boxed("}", 0.0, 100.0, 10.0),
        ];
        assert_eq!(
            ShotOCR::join_columns(&code, 1.0),
            "fn main\n    let x = 1;\n    if x {\n        go();\n}"
        );
        // Small box jitter (under half a character) is not indentation.
        let jitter = [boxed("one", 0.0, 0.0, 30.0), boxed("two", 3.0, 25.0, 30.0), boxed("six", 1.0, 50.0, 30.0)];
        assert_eq!(ShotOCR::join_columns(&jitter, 1.0), "one\ntwo\nsix");
        // Far right of the margin = centred text, not indentation.
        let centred = [boxed("Title text", 0.0, 0.0, 100.0), boxed("body line", 0.0, 25.0, 90.0), boxed("OK", 400.0, 50.0, 20.0)];
        assert_eq!(ShotOCR::join_columns(&centred, 1.0), "Title text\nbody line\nOK");
        // No margin to measure against (one row starts left): no indent.
        let single = [boxed("a", 0.0, 0.0, 10.0), boxed("b", 50.0, 25.0, 10.0)];
        assert_eq!(ShotOCR::join_columns(&single, 1.0), "a\nb");
    }

    #[test]
    fn tidy_maps_guillemets_to_angle_brackets() {
        assert_eq!(ShotOCR::tidy("if a \u{2039}= b { x \u{2039}\u{2039} 3 }"), "if a <= b { x << 3 }");
        assert_eq!(ShotOCR::tidy("Vec\u{2039}u8\u{203A} at /x/a. rs"), "Vec<u8> at /x/a.rs");
    }

    #[test]
    fn reader_prefers_accurate_then_live_text_then_fast() {
        assert_eq!(ShotOCR::reader(true, true), "accurate");
        assert_eq!(ShotOCR::reader(true, false), "accurate", "text-accuracy = accurate");
        assert_eq!(ShotOCR::reader(false, true), "livetext", "auto while the model compiles");
        assert_eq!(ShotOCR::reader(false, false), "fast", "text-accuracy = fast");
    }

    #[test]
    fn os_build_parses_the_version_string() {
        assert_eq!(ShotOCR::os_build("Version 27.0 (Build 26A428)"), Some("26A428"));
        assert_eq!(ShotOCR::os_build("Version 27.0"), None);
    }

    #[test]
    fn summary_test() {
        assert_eq!(ShotOCR::summary("one line"), "8 characters");
        assert_eq!(ShotOCR::summary("a\nb\nc"), "3 lines");
    }

    #[test]
    fn truncate_caps_the_reported_text() {
        assert_eq!(ShotOCR::truncate("abc", 4000), "abc", "short text untouched");
        assert_eq!(ShotOCR::truncate("abc", 3), "abc", "exact length kept");
        assert_eq!(ShotOCR::truncate("abcdef", 3), "abc", "long text clipped");
        assert_eq!(ShotOCR::truncate("", 0), "", "empty stays empty");
    }

    #[test]
    fn fast_ocr_doubles_screen_sized_images() {
        assert_eq!(ShotOCR::scale_for(784, 170, false), 3, "a drag: 3x");
        assert_eq!(ShotOCR::scale_for(2048, 1536, false), 2, "a 1024x768@2 screen: 2x");
        assert_eq!(ShotOCR::scale_for(3420, 2214, false), 1, "a whole MacBook screen: native");
        assert_eq!(ShotOCR::scale_for(6016, 3384, false), 1, "a 6K screen: native");
        assert_eq!(ShotOCR::scale_for(784, 170, true), 1, "accurate keeps the Swift rule");
        assert_eq!(ShotOCR::scale_for(784, 40, true), 2, "short images always doubled");
    }

    #[test]
    fn tidy_paths_rejoins_split_extensions() {
        assert_eq!(
            ShotOCR::tidy_paths("Error: ENOENT /Users/a/logs/daemon. log"),
            "Error: ENOENT /Users/a/logs/daemon.log"
        );
        assert_eq!(ShotOCR::tidy_paths("see ~/x/a. md, then"), "see ~/x/a.md, then");
        assert_eq!(ShotOCR::tidy_paths("End. Next line"), "End. Next line", "prose untouched");
        assert_eq!(ShotOCR::tidy_paths("and/or. Then"), "and/or. Then", "long next word is prose");
        assert_eq!(ShotOCR::tidy_paths("a/b. c\nd/e. f"), "a/b.c\nd/e.f", "per line");
        assert_eq!(ShotOCR::tidy_paths("tail /x/y. "), "tail /x/y. ", "nothing after the space");
    }

    #[test]
    fn upscale_rule() {
        assert_eq!(ShotOCR::upscale_factor(0), 2);
        assert_eq!(ShotOCR::upscale_factor(63), 2);
        assert_eq!(ShotOCR::upscale_factor(64), 1, "MIN_HEIGHT is not short");
        assert_eq!(ShotOCR::upscale_factor(1000), 1);
    }

    #[test]
    fn box_mapping() {
        let r = ShotOCR::map_box(0.25, 0.5, 0.5, 0.25, 400.0, 200.0);
        assert_eq!(r, Rect::new(100.0, 50.0, 200.0, 50.0), "bottom-left → top-left px");
        let full = ShotOCR::map_box(0.0, 0.0, 1.0, 1.0, 400.0, 200.0);
        assert_eq!(full, Rect::new(0.0, 0.0, 400.0, 200.0), "whole image");
    }

    #[test]
    fn tesseract_stdout_parsing_keeps_reading_order() {
        let lines = parse_tesseract_stdout("first\n  second  \n\nthird\n", 400.0, 60.0);
        assert_eq!(lines.len(), 3, "blank lines dropped");
        assert_eq!(lines[0].bounding_box, Rect::new(0.0, 0.0, 400.0, 20.0));
        assert_eq!(lines[1].bounding_box, Rect::new(0.0, 20.0, 400.0, 20.0));
        assert_eq!(lines[2].bounding_box, Rect::new(0.0, 40.0, 400.0, 20.0));
        assert_eq!(
            ShotOCR::text(&lines),
            "first\nsecond\nthird",
            "join preserves tesseract order"
        );
        assert!(parse_tesseract_stdout("", 10.0, 10.0).is_empty(), "empty → no lines");
        assert!(parse_tesseract_stdout("  \n \n", 10.0, 10.0).is_empty(), "blank → no lines");
    }

    #[test]
    fn png_size_reads_ihdr() {
        let mut png = vec![0u8; 24];
        png[..8].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&640u32.to_be_bytes());
        png[20..24].copy_from_slice(&480u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((640.0, 480.0)));
        assert_eq!(png_size(b"not a png"), None, "bad magic");
        assert_eq!(png_size(&[]), None, "too short");
    }

    #[test]
    fn tesseract_languages_map_to_base_codes() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(tesseract_langs(&v(&["en-US", "de", "en"])).as_deref(), Some("en+de"));
        assert_eq!(tesseract_langs(&[]), None, "none → tesseract default");
        assert_eq!(tesseract_langs(&v(&["", "??"])), None, "unusable → default");
    }
}
