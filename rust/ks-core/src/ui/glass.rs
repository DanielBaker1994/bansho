//! Liquid Glass tokens and the pure photo-background rules (no AppKit).
//!
//! A port of Lens's `LensTheme` (tokens + contrast `pairs`) and
//! `PhotoBackgrounds` (choice, rotation, scrim maths). `[theme] style =
//! "glass"` (default) draws every window as blurred see-through violet-navy
//! glass; `"card"` is the opaque look this app had before. The AppKit side is
//! `glass_surface.rs`; the colours the views read come from
//! `theme::glass_colors()`.

use super::theme::Rgba;

// ---- tokens (the table in the Liquid Glass note) -----------------------------------------------

/// Violet-navy tint `#12102A`.
pub const TINT: Rgba = Rgba::new(0x12 as f64 / 255.0, 0x10 as f64 / 255.0, 0x2A as f64 / 255.0, 1.0);
/// An in-window overlay (shortcuts sheet, action picker) over the window's own glass: near opaque, or the list
/// behind it shows through as ghost text.
pub const OVERLAY_OPACITY: f64 = 0.97;
/// Tint opacity without a photo. The mockup's 0.5 gives white text only 3.5:1 over a white page.
pub const TINT_OPACITY: f64 = 0.90;
/// The tint over a photo (the photo layer is opaque, the scrim sets the contrast).
pub const PHOTO_TINT_OPACITY: f64 = 0.18;
pub const SCRIM_MIN: f64 = 0.18;
pub const SCRIM_MAX: f64 = 0.90;
/// Rotation skips photos whose average scrim is above this.
pub const MAX_AVERAGE_SCRIM: f64 = 0.7;
/// Photo blur radius in points on a panel / on a toast or popover; saturation boost.
pub const PHOTO_BLUR: f64 = 7.0;
pub const PHOTO_BLUR_SMALL: f64 = 10.0;
pub const PHOTO_SATURATION: f64 = 1.35;
/// Number of horizontal bands the scrim is measured in.
pub const SCRIM_BANDS: usize = 8;

pub const TEXT: Rgba = Rgba::new(1.0, 1.0, 1.0, 1.0);
/// Dim text = white at 74 %.
pub const DIM_ALPHA: f64 = 0.74;
/// Section headers: white 62 %, bold, letter-spaced.
pub const SECTION_ALPHA: f64 = 0.62;
pub const ACCENT: Rgba = Rgba::new(0x7F as f64 / 255.0, 0xE0 as f64 / 255.0, 1.0, 1.0);
pub const ACCENT2: Rgba = Rgba::new(0xB1 as f64 / 255.0, 0x8C as f64 / 255.0, 1.0, 1.0);
pub const SUCCESS: Rgba = Rgba::new(0x81 as f64 / 255.0, 0xB2 as f64 / 255.0, 0x9A as f64 / 255.0, 1.0);
/// Success as TEXT (`#9ACCB0`): the `success` token is too dim on the selected row (3.6:1); this holds 4.5:1 there.
pub const SUCCESS_TEXT: Rgba = Rgba::new(0x9A as f64 / 255.0, 0xCC as f64 / 255.0, 0xB0 as f64 / 255.0, 1.0);
pub const WARNING: Rgba = Rgba::new(1.0, 0xC4 as f64 / 255.0, 0x6B as f64 / 255.0, 1.0);
pub const DANGER: Rgba = Rgba::new(0xC9 as f64 / 255.0, 0x4F as f64 / 255.0, 0x6D as f64 / 255.0, 1.0);
pub const INFO: Rgba = Rgba::new(0x63 as f64 / 255.0, 0xCD as f64 / 255.0, 0xCF as f64 / 255.0, 1.0);
/// Removed / error text (danger is for icons and borders only).
pub const REMOVED_TEXT: Rgba = Rgba::new(1.00, 0.66, 0.64, 1.0);

/// Fill alphas (white or black over the glass).
pub const HEADER_ALPHA: f64 = 0.18; // black
pub const HIGHLIGHT_ALPHA: f64 = 0.16; // white: the selected row
pub const TRACK_ALPHA: f64 = 0.08; // white: pill track
pub const TRACK_BORDER_ALPHA: f64 = 0.14;
pub const SEARCH_ALPHA: f64 = 0.20; // black
pub const SEARCH_BORDER_ALPHA: f64 = 0.12;
pub const BADGE_ALPHA: f64 = 0.12;
pub const PANEL_BORDER_ALPHA: f64 = 0.20;
pub const SPECULAR_ALPHA: f64 = 0.45;
/// The specular edge fades out over this fraction of the panel height.
pub const SPECULAR_SPAN: f64 = 0.22;
pub const ROW_RING_ALPHA: f64 = 0.14;
pub const ROW_TOP_ALPHA: f64 = 0.30;
pub const PILL_TOP_ALPHA: f64 = 0.42;
pub const PILL_BOTTOM_ALPHA: f64 = 0.20;

pub const RADIUS_PANEL: f64 = 26.0;
pub const RADIUS_CARD: f64 = 20.0;
pub const RADIUS_ROW: f64 = 16.0;
pub const RADIUS_BADGE: f64 = 8.0;

/// A row radius: 16 in glass, but never more than half the row's height (small rows stay pills).
pub fn row_radius(height: f64) -> f64 {
    RADIUS_ROW.min((height / 2.0).max(0.0))
}

/// `fg` at `alpha` over opaque `base`.
fn over(fg: Rgba, alpha: f64, base: Rgba) -> Rgba {
    base.opaque().blended(alpha, fg.opaque())
}

// ---- contrast pairs (`LensTheme.pairs`) ---------------------------------------------------------

/// A text colour on the background it must be readable on (4.5:1).
#[derive(Clone, Debug)]
pub struct Pair {
    pub name: String,
    pub fg: Rgba,
    pub bg: Rgba,
}

impl Pair {
    pub fn ratio(&self) -> f64 {
        self.fg.contrast(self.bg)
    }
}

/// Backdrops a translucent surface is checked over (a white page and a black one).
pub fn backdrops() -> [(&'static str, Rgba); 2] {
    [("white", Rgba::WHITE), ("black", Rgba::BLACK)]
}

/// The surfaces a text token sits on, composited over `backdrop` with tint opacity `tint_alpha`:
/// the panel, the selected row, the header strip and the inner wells (search box, track, badge).
fn surfaces(backdrop: Rgba, tint_alpha: f64) -> Vec<(&'static str, Rgba)> {
    let bg = over(TINT, tint_alpha, backdrop);
    vec![
        ("background", bg),
        ("highlight", over(Rgba::WHITE, HIGHLIGHT_ALPHA, bg)),
        ("header", over(Rgba::BLACK, HEADER_ALPHA, bg)),
        ("search", over(Rgba::BLACK, SEARCH_ALPHA, bg)),
        ("track", over(Rgba::WHITE, TRACK_ALPHA, bg)),
        ("badge", over(Rgba::WHITE, BADGE_ALPHA, bg)),
    ]
}

fn pairs_over(backdrop_name: &str, backdrop: Rgba, tint_alpha: f64) -> Vec<Pair> {
    let sfx = if backdrop_name.is_empty() { String::new() } else { format!(" over {backdrop_name}") };
    let surf = surfaces(backdrop, tint_alpha);
    let mut out = Vec::new();
    for (bg_name, b) in &surf {
        out.push(Pair { name: format!("text on {bg_name}{sfx}"), fg: TEXT, bg: *b });
        out.push(Pair { name: format!("dim on {bg_name}{sfx}"), fg: over(TEXT, DIM_ALPHA, *b), bg: *b });
    }
    // Coloured TEXT (the app draws success / warning / danger text with these, danger as REMOVED_TEXT):
    // on the panel, the selected row, the header and the inner wells.
    for (bg_name, b) in &surf {
        for (n, c) in [
            ("accent", ACCENT),
            ("accent2", ACCENT2),
            ("success text", SUCCESS_TEXT),
            ("warning", WARNING),
            ("info", INFO),
            ("danger text", REMOVED_TEXT),
        ] {
            // accent2 is a decoration colour (never selected-row text): panel only.
            if n == "accent2" && *bg_name != "background" {
                continue;
            }
            out.push(Pair { name: format!("{n} on {bg_name}{sfx}"), fg: c, bg: *b });
        }
    }
    out
}

/// Every text pair over a white and a black page (no photo).
pub fn pairs() -> Vec<Pair> {
    backdrops().iter().flat_map(|(n, b)| pairs_over(n, *b, TINT_OPACITY)).collect()
}

/// The pairs over a photo pixel (after its scrim): tint opacity `PHOTO_TINT_OPACITY`.
pub fn photo_pairs(backdrop: Rgba) -> Vec<Pair> {
    pairs_over("photo", backdrop, PHOTO_TINT_OPACITY)
}

// ---- photo setting, choice and rotation -----------------------------------------------------------

/// `[theme] photo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhotoSetting {
    Rotate,
    Off,
    File(String),
}

impl PhotoSetting {
    /// Missing / empty = rotate.
    pub fn parse(s: Option<&str>) -> PhotoSetting {
        match s.map(str::trim).filter(|s| !s.is_empty()) {
            None => PhotoSetting::Rotate,
            Some(p) if p.eq_ignore_ascii_case("rotate") => PhotoSetting::Rotate,
            Some(p) if p.eq_ignore_ascii_case("off") => PhotoSetting::Off,
            Some(p) => PhotoSetting::File(p.to_string()),
        }
    }
}

/// Which picture sits behind a glass window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// A file name inside `backgrounds/`.
    Bundled(String),
    /// An absolute path (the owner's own picture).
    Custom(String),
    /// Aurora only.
    None,
}

/// `~` expanded against `home`; `None` when `s` is not a path (a bare file name = a bundled one).
pub fn custom_path(s: &str, home: &str) -> Option<String> {
    if let Some(rest) = s.strip_prefix('~') {
        return Some(format!("{home}{rest}"));
    }
    s.starts_with('/').then(|| s.to_string())
}

/// A different photo than `last` (when there is another); `random` takes a count and returns `0..count`.
/// Photos whose measured average scrim is above [`MAX_AVERAGE_SCRIM`] are skipped; unmeasured ones stay in;
/// if every one is too bright the whole list is used.
pub fn rotate(
    bundled: &[String],
    last: Option<&str>,
    average_scrim: &std::collections::HashMap<String, f64>,
    random: &mut dyn FnMut(usize) -> usize,
) -> Option<String> {
    let mut names: Vec<String> = bundled.to_vec();
    names.sort();
    if names.is_empty() {
        return None;
    }
    let visible: Vec<String> =
        names.iter().filter(|n| average_scrim.get(*n).copied().unwrap_or(0.0) <= MAX_AVERAGE_SCRIM).cloned().collect();
    if !visible.is_empty() {
        names = visible;
    }
    let pool: Vec<String> = names.iter().filter(|n| Some(n.as_str()) != last).cloned().collect();
    let list = if pool.is_empty() { names } else { pool };
    let i = random(list.len()).min(list.len() - 1);
    Some(list[i].clone())
}

/// The choice for one open. A missing / unreadable custom file or an unknown bundled name falls back to rotate.
pub fn pick(
    photo: &PhotoSetting,
    bundled: &[String],
    last: Option<&str>,
    average_scrim: &std::collections::HashMap<String, f64>,
    home: &str,
    custom_readable: &dyn Fn(&str) -> bool,
    random: &mut dyn FnMut(usize) -> usize,
) -> Choice {
    let rotated = |random: &mut dyn FnMut(usize) -> usize| {
        rotate(bundled, last, average_scrim, random).map(Choice::Bundled).unwrap_or(Choice::None)
    };
    match photo {
        PhotoSetting::Off => Choice::None,
        PhotoSetting::Rotate => rotated(random),
        PhotoSetting::File(f) => match custom_path(f, home) {
            Some(path) if custom_readable(&path) => Choice::Custom(path),
            Some(_) => rotated(random),
            None if bundled.iter().any(|b| b == f) => Choice::Bundled(f.clone()),
            None => rotated(random),
        },
    }
}

// ---- scrim sized to the photo (`PhotoBackgrounds`) ---------------------------------------------------

/// sRGB grey (0..1) whose WCAG relative luminance is `lum`.
pub fn grey_for_luminance(lum: f64) -> f64 {
    let l = lum.clamp(0.0, 1.0);
    if l <= 0.0031308 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

/// The smallest black-scrim opacity (clamped to `SCRIM_MIN..=SCRIM_MAX`) under which white text and dim text
/// (white 74 %) stay >= `target`:1 over a photo pixel of relative luminance `luminance` after scrim + violet tint,
/// on the panel, the selected row, the header and the inner wells.
pub fn scrim_for_luminance(luminance: f64, target: f64) -> f64 {
    let g = grey_for_luminance(luminance);
    let ok = |s: f64| {
        let px = Rgba::new(g, g, g, 1.0).blended(s, Rgba::BLACK);
        photo_pairs(px)
            .iter()
            .filter(|p| p.name.starts_with("text ") || p.name.starts_with("dim "))
            .all(|p| p.ratio() >= target)
    };
    let (mut lo, mut hi) = (SCRIM_MIN, SCRIM_MAX);
    if ok(lo) {
        return lo;
    }
    if !ok(hi) {
        return hi;
    }
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if ok(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

/// Per band: the scrim for that band's 95th-percentile luminance, then widened to the brighter neighbour so the
/// smooth gradient between two stops never dips below what either band needs.
pub fn scrim_for_bands(bands: &[f64], target: f64) -> Vec<f64> {
    let raw: Vec<f64> = bands.iter().map(|b| scrim_for_luminance(*b, target)).collect();
    (0..raw.len())
        .map(|i| {
            let mut m = raw[i];
            if i > 0 {
                m = m.max(raw[i - 1]);
            }
            if i + 1 < raw.len() {
                m = m.max(raw[i + 1]);
            }
            m
        })
        .collect()
}

/// Mean of the band scrims: how much of the photo is left (low = visible).
pub fn average(scrims: &[f64]) -> f64 {
    if scrims.is_empty() {
        SCRIM_MAX
    } else {
        scrims.iter().sum::<f64>() / scrims.len() as f64
    }
}

/// 95th-percentile relative luminance of each of `bands` horizontal bands, top to bottom, of a row-major luminance
/// grid (the small downsampled photo) after a 3x3 box blur, centre-cropped to the window's `aspect`
/// (width / height) as aspect-fill does.
pub fn band_luminance(luma: &[f64], width: usize, height: usize, bands: usize, aspect: f64, percentile: f64) -> Vec<f64> {
    if width == 0 || height == 0 || luma.len() != width * height || bands == 0 {
        return vec![1.0; bands.max(1)];
    }
    let mut blur = luma.to_vec();
    for y in 0..height {
        for x in 0..width {
            let mut sum = 0.0;
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let yy = (y as i64 + dy).clamp(0, height as i64 - 1) as usize;
                    let xx = (x as i64 + dx).clamp(0, width as i64 - 1) as usize;
                    sum += luma[yy * width + xx];
                }
            }
            blur[y * width + x] = sum / 9.0;
        }
    }
    let (mut x0, mut x1, mut y0, mut y1) = (0usize, width, 0usize, height);
    if width as f64 / height as f64 > aspect {
        let w = ((height as f64 * aspect).round() as usize).max(1);
        x0 = (width - w.min(width)) / 2;
        x1 = x0 + w.min(width);
    } else {
        let h = ((width as f64 / aspect).round() as usize).max(1);
        y0 = (height - h.min(height)) / 2;
        y1 = y0 + h.min(height);
    }
    let rows = y1 - y0;
    (0..bands)
        .map(|b| {
            let ra = y0 + rows * b / bands;
            let rb = (ra + 1).max(y0 + rows * (b + 1) / bands);
            let mut vals: Vec<f64> = Vec::new();
            for y in ra..rb.min(y1) {
                for x in x0..x1 {
                    vals.push(blur[y * width + x]);
                }
            }
            vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            if vals.is_empty() {
                1.0
            } else {
                vals[((vals.len() as f64 * percentile) as usize).min(vals.len() - 1)]
            }
        })
        .collect()
}

/// WCAG relative luminance of an sRGB pixel (0..1 channels).
pub fn pixel_luminance(r: f64, g: f64, b: f64) -> f64 {
    Rgba::new(r, g, b, 1.0).luminance()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn fixed(i: usize) -> impl FnMut(usize) -> usize {
        move |n| i % n
    }

    #[test]
    fn glass_text_pairs_hold_4_5_over_white_and_black_pages() {
        for p in pairs() {
            assert!(p.ratio() >= 4.5, "{}: {:.2}", p.name, p.ratio());
        }
    }

    #[test]
    fn scrim_extremes_and_monotonic() {
        assert!((scrim_for_luminance(0.0, 4.5) - SCRIM_MIN).abs() < 1e-9, "dusk needs only the minimum");
        let snow = scrim_for_luminance(0.9, 4.5);
        assert!(snow > 0.5 && snow <= SCRIM_MAX, "snow {snow}");
        let mut last = 0.0;
        for i in 0..=20 {
            let s = scrim_for_luminance(i as f64 / 20.0, 4.5);
            assert!(s >= last - 1e-9);
            assert!((SCRIM_MIN..=SCRIM_MAX).contains(&s));
            last = s;
        }
    }

    #[test]
    fn photo_pairs_hold_at_the_scrim_for_every_luminance() {
        for i in 0..=20 {
            let lum = i as f64 / 20.0;
            let s = scrim_for_luminance(lum, 4.5);
            let g = grey_for_luminance(lum);
            let px = Rgba::new(g, g, g, 1.0).blended(s, Rgba::BLACK);
            for p in photo_pairs(px).iter().filter(|p| p.name.starts_with("text ") || p.name.starts_with("dim ")) {
                // The clamp at SCRIM_MAX may leave a near-white pixel short; below it the target holds.
                if s < SCRIM_MAX {
                    assert!(p.ratio() >= 4.5 - 1e-6, "lum {lum}: {} {:.3}", p.name, p.ratio());
                }
            }
        }
    }

    #[test]
    fn bands_widen_to_the_brighter_neighbour() {
        let s = scrim_for_bands(&[0.0, 0.9, 0.0], 4.5);
        let hi = scrim_for_luminance(0.9, 4.5);
        assert!(s.iter().all(|v| (v - hi).abs() < 1e-9), "{s:?}");
        let s = scrim_for_bands(&[0.0, 0.0, 0.0, 0.9], 4.5);
        assert!((s[0] - SCRIM_MIN).abs() < 1e-9 && (s[2] - hi).abs() < 1e-9 && (s[3] - hi).abs() < 1e-9, "{s:?}");
        assert_eq!(average(&[]), SCRIM_MAX);
        assert!((average(&[0.2, 0.4]) - 0.3).abs() < 1e-12);
    }

    #[test]
    fn band_luminance_takes_the_95th_percentile_per_band_after_a_blur() {
        // Top half black, bottom half white, a flat grid: bands follow the halves.
        let (w, h) = (16, 16);
        let luma: Vec<f64> = (0..w * h).map(|i| if i / w < h / 2 { 0.0 } else { 1.0 }).collect();
        let b = band_luminance(&luma, w, h, 4, 1.0, 0.95);
        assert!(b[0] < 0.01 && b[3] > 0.99, "{b:?}");
        // A single hot pixel in a dark band dominates the 95th percentile only when it covers > 5 % of the band.
        let mut luma = vec![0.0; w * h];
        luma[3 * w + 3] = 1.0;
        let b = band_luminance(&luma, w, h, 4, 1.0, 0.95);
        assert!(b[0] < 0.2, "{b:?}");
        // Bad input = fully bright.
        assert_eq!(band_luminance(&[], 0, 0, 3, 1.0, 0.95), vec![1.0; 3]);
        // Aspect crop: a very wide photo cropped to a square only sees its centre columns.
        let (w, h) = (32, 8);
        let luma: Vec<f64> = (0..w * h).map(|i| if i % w < 8 || i % w >= 24 { 1.0 } else { 0.0 }).collect();
        let b = band_luminance(&luma, w, h, 2, 1.0, 0.95);
        assert!(b.iter().all(|v| *v < 0.2), "{b:?}");
    }

    #[test]
    fn rotation_never_repeats_and_skips_bright_photos() {
        let names: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let mut avg = HashMap::new();
        avg.insert("b".to_string(), 0.8);
        for seed in 0..6 {
            let got = rotate(&names, Some("a"), &avg, &mut fixed(seed)).unwrap();
            assert_eq!(got, "c", "a is the last one, b is too bright");
        }
        // Every photo too bright: the whole list is used (still no immediate repeat).
        avg.insert("a".into(), 0.9);
        avg.insert("c".into(), 0.9);
        assert_ne!(rotate(&names, Some("a"), &avg, &mut fixed(0)).unwrap(), "a");
        // A single photo repeats (nothing else to show).
        assert_eq!(rotate(&["x".to_string()], Some("x"), &HashMap::new(), &mut fixed(0)).as_deref(), Some("x"));
        assert_eq!(rotate(&[], None, &HashMap::new(), &mut fixed(0)), None);
        // Unmeasured photos stay in.
        assert!(rotate(&names, None, &HashMap::new(), &mut fixed(1)).is_some());
    }

    #[test]
    fn pick_handles_off_bundled_custom_and_bad_paths() {
        let b: Vec<String> = vec!["01.jpg".into(), "02.jpg".into()];
        let avg = HashMap::new();
        let ok = |p: &str| p == "/tmp/mine.jpg";
        let go = |p: PhotoSetting| pick(&p, &b, None, &avg, "/Users/me", &ok, &mut |_| 0);
        assert_eq!(go(PhotoSetting::Off), Choice::None);
        assert_eq!(go(PhotoSetting::File("02.jpg".into())), Choice::Bundled("02.jpg".into()));
        assert_eq!(go(PhotoSetting::File("/tmp/mine.jpg".into())), Choice::Custom("/tmp/mine.jpg".into()));
        assert_eq!(go(PhotoSetting::File("/tmp/missing.jpg".into())), Choice::Bundled("01.jpg".into()), "bad path = rotate");
        assert_eq!(go(PhotoSetting::File("nope.jpg".into())), Choice::Bundled("01.jpg".into()));
        let tilde = pick(&PhotoSetting::File("~/p.jpg".into()), &b, None, &avg, "/Users/me", &|p| p == "/Users/me/p.jpg", &mut |_| 0);
        assert_eq!(tilde, Choice::Custom("/Users/me/p.jpg".into()));
        assert_eq!(pick(&PhotoSetting::Rotate, &[], None, &avg, "", &ok, &mut |_| 0), Choice::None);
    }

    #[test]
    fn photo_setting_parses() {
        assert_eq!(PhotoSetting::parse(None), PhotoSetting::Rotate);
        assert_eq!(PhotoSetting::parse(Some("  ")), PhotoSetting::Rotate);
        assert_eq!(PhotoSetting::parse(Some("OFF")), PhotoSetting::Off);
        assert_eq!(PhotoSetting::parse(Some("rotate")), PhotoSetting::Rotate);
        assert_eq!(PhotoSetting::parse(Some("a.jpg")), PhotoSetting::File("a.jpg".into()));
    }

    #[test]
    fn row_radius_never_exceeds_half_the_height() {
        assert_eq!(row_radius(60.0), 16.0);
        assert_eq!(row_radius(24.0), 12.0);
        assert_eq!(row_radius(-1.0), 0.0);
    }
}
