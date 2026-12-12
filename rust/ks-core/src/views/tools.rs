//! The Health Checks output panel (`[health-checks]`, `SwitcherController.openTool`): a non-activating
//! `PopupPanel` at the floating level that streams a script's output (`jira-doctor.sh`) with its ANSI
//! colours. Window mechanics mirror `raiseToolPanel` / `reclaimToolKey`: ordered front with
//! `orderFrontRegardless` + `makeKey`, never activating the app.
//!
//! This was the module of five tool panels (prettyprint, filefast, text-table, permissions, health);
//! everything but Health Checks moved to Lens in Dec 2026 (BANSHO-MERGE-PLAN §5).

use serde_json::{json, Value};

use crate::app::config::AppSettings;

#[cfg(target_os = "macos")]
use objc2::rc::Retained;

/// The panels `openTool` maps onto this module (only one is left).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolKind {
    #[default]
    HealthChecks,
}

impl ToolKind {
    /// The `config.name` the panel registers under (the `tools` map key).
    pub fn name(self) -> &'static str {
        match self {
            ToolKind::HealthChecks => "health-checks",
        }
    }

    pub fn from_name(name: &str) -> Option<ToolKind> {
        match name {
            "health-checks" | "health" => Some(ToolKind::HealthChecks),
            _ => None,
        }
    }

    /// Swift's `isToolPanel` names this module owns.
    pub fn is_panel(name: &str) -> bool {
        ToolKind::from_name(name).is_some()
    }
}

/// The resolved `[section]` values the panel needs.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSpec {
    pub script: String,
    pub width: f64,
    pub height: f64,
    pub font: String,
}

impl ToolSpec {
    fn defaults(_kind: ToolKind) -> ToolSpec {
        ToolSpec { script: String::new(), width: 800.0, height: 640.0, font: "SF Mono".to_string() }
    }
}

/// A TOML basic string's value: one pair of surrounding quotes dropped and `\"` / `\\` / `\n` / `\t`
/// unescaped. Bare values pass through trimmed.
fn unquote_basic(v: &str) -> String {
    let Some(inner) = v.strip_prefix('"').and_then(|r| r.strip_suffix('"')) else {
        return v.trim_matches('"').trim().to_string();
    };
    let mut out = String::with_capacity(inner.len());
    let mut it = inner.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out.trim().to_string()
}

/// Resolve a `[section]`'s raw `key = value` pairs (a tiny pure parser; the full codec is the Python
/// `config_text` one and stays off this path).
pub fn section_vars(text: &str, section: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    let mut current = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(rest) = t.strip_prefix('[') {
            current = rest.trim_end_matches(']').trim().to_string();
            continue;
        }
        if current == section {
            if let Some((k, v)) = t.split_once('=') {
                let k = k.trim().to_string();
                out.entry(k).or_insert(unquote_basic(v.trim()));
            }
        }
    }
    out
}

impl ToolSpec {
    pub fn load(kind: ToolKind) -> ToolSpec {
        let mut spec = ToolSpec::defaults(kind);
        let Some(text) = crate::app::config::read_config_text() else {
            return spec;
        };
        let vars = section_vars(&text, kind.name());
        if let Some(v) = vars.get("script") {
            spec.script = v.clone();
        }
        if let Some(w) = vars.get("width").and_then(|s| s.parse::<f64>().ok()).filter(|w| *w > 0.0) {
            spec.width = w;
        }
        if let Some(h) = vars.get("height").and_then(|s| s.parse::<f64>().ok()).filter(|h| *h > 0.0) {
            spec.height = h;
        }
        if let Some(f) = vars.get("font").filter(|f| !f.is_empty()) {
            spec.font = f.clone();
        }
        spec
    }
}

pub fn copy_text(text: &str) {
    let _ = crate::platform::set_text(text);
}

/// One live tool panel (model + window handle; the window only exists on macOS and only after the first
/// [`ToolPanel::show`]).
pub struct ToolPanel {
    kind: ToolKind,
    spec: ToolSpec,
    shown: bool,
    frame: [f64; 4],
    /// The shared stdout buffer + "reader done" latch.
    health_out: std::sync::Arc<std::sync::Mutex<String>>,
    health_done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    health_started: bool,
    /// The app to hand focus back to when the panel closes itself.
    return_pid: Option<i32>,
    #[cfg(target_os = "macos")]
    window: Option<Retained<crate::ui::popup::PopupPanel>>,
    #[cfg(target_os = "macos")]
    editor: Option<Retained<objc2_app_kit::NSTextView>>,
    /// The last header click (`onHeaderButton`), drained by `poll`.
    click: std::rc::Rc<std::cell::Cell<i32>>,
    /// Set by the panel's own Esc handler. Read with `take_closed_by_esc`.
    esc_closed: std::rc::Rc<std::cell::Cell<bool>>,
    #[cfg(target_os = "macos")]
    chrome: Option<Retained<crate::ui::chrome::PopupChrome>>,
    #[cfg(target_os = "macos")]
    colors: Option<crate::ui::theme::PopupColors>,
    /// The health text last rendered (ANSI → attributed).
    health_shown: String,
}

impl ToolPanel {
    pub fn new(kind: ToolKind, settings: &AppSettings) -> ToolPanel {
        let mut spec = ToolSpec::load(kind);
        if spec.font.is_empty() {
            spec.font = settings.terminal_font.clone();
        }
        ToolPanel {
            kind,
            spec,
            shown: false,
            frame: [0.0, 0.0, 0.0, 0.0],
            health_out: std::sync::Arc::new(std::sync::Mutex::new(String::new())),
            health_done: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            health_started: false,
            return_pid: None,
            #[cfg(target_os = "macos")]
            window: None,
            #[cfg(target_os = "macos")]
            editor: None,
            click: std::rc::Rc::new(std::cell::Cell::new(0)),
            esc_closed: std::rc::Rc::new(std::cell::Cell::new(false)),
            #[cfg(target_os = "macos")]
            chrome: None,
            #[cfg(target_os = "macos")]
            colors: None,
            health_shown: String::new(),
        }
    }

    pub fn kind(&self) -> ToolKind {
        self.kind
    }

    pub fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    pub fn has_key(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.window.as_ref().map(|w| w.isKeyWindow()).unwrap_or(false)
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    pub fn window_number(&self) -> i64 {
        #[cfg(target_os = "macos")]
        {
            self.window.as_ref().map(|w| w.windowNumber() as i64).unwrap_or(0)
        }
        #[cfg(not(target_os = "macos"))]
        {
            0
        }
    }

    pub fn window_level(&self) -> i64 {
        #[cfg(target_os = "macos")]
        {
            self.window.as_ref().map(|w| w.level() as i64).unwrap_or(0)
        }
        #[cfg(not(target_os = "macos"))]
        {
            0
        }
    }

    pub fn frame(&self) -> [f64; 4] {
        self.frame
    }

    /// Build (once) the panel and order it front with the keyboard, without activating the app
    /// (`raiseToolPanel` + `reclaimToolKey`).
    #[cfg(target_os = "macos")]
    pub fn show(&mut self, mtm: objc2::MainThreadMarker) {
        self.show_macos(mtm);
        self.shown = true;
    }

    /// Order the panel out (`unregisterSubWindow`'s window half).
    pub fn hide(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(w) = &self.window {
            w.orderOut(None);
        }
        self.shown = false;
    }

    /// The main-thread tick: apply the health stream and header clicks. Cheap; safe to call every drain.
    pub fn poll(&mut self) {
        #[cfg(target_os = "macos")]
        {
            self.poll_macos();
            if self.shown && self.window.as_ref().is_some_and(|w| !w.isVisible()) {
                self.shown = false;
            }
        }
    }

    /// The `state.tools.<name>` document (the panel's `testState` + wid/level).
    pub fn test_state(&self) -> Value {
        json!({
            "shown": self.shown,
            "key": self.has_key(),
            "wid": self.window_number(),
            "level": self.window_level(),
            "frame": [
                self.frame[0] as i64,
                self.frame[1] as i64,
                self.frame[2] as i64,
                self.frame[3] as i64,
            ],
            "running": !self.health_done.load(std::sync::atomic::Ordering::Relaxed),
        })
    }

    /// Hand focus back to `pid` when the panel closes itself (`None` = stay).
    pub fn set_return_pid(&mut self, pid: Option<i32>) {
        self.return_pid = pid;
    }

    /// Whether the last close came from the panel's Esc (and clear it).
    pub fn take_closed_by_esc(&self) -> bool {
        self.esc_closed.replace(false)
    }

    /// The panel closed itself: order out and give focus back to the app the user came from (else the
    /// shared window would be raised in its place).
    fn hand_back(&mut self) {
        self.hide();
        if let Some(pid) = self.return_pid.take() {
            let _ = crate::platform::activate_pid(pid);
        }
    }

    /// Start the health-checks script streaming into the buffer (only once while a run is live; a fresh
    /// `show` after completion re-runs it). An empty script still shows the panel and reports `(exit 0)`.
    pub fn run_health(&mut self) {
        if self.health_started && !self.health_done.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        self.health_out.lock().unwrap().clear();
        self.health_done.store(false, std::sync::atomic::Ordering::Relaxed);
        self.health_started = true;
        let script = crate::app::paths::resolve_app_command(&self.spec.script);
        let out = self.health_out.clone();
        let done = self.health_done.clone();
        std::thread::spawn(move || {
            use std::io::Read;
            use std::process::{Command, Stdio};
            if script.trim().is_empty() {
                out.lock().unwrap().push_str("(exit 0)\n");
                done.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            }
            let mut cmd = Command::new("/bin/bash");
            cmd.arg("-c").arg(&script).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    out.lock().unwrap().push_str(&format!("cannot run {script}: {e}\n"));
                    done.store(true, std::sync::atomic::Ordering::Relaxed);
                    return;
                }
            };
            let stdout = child.stdout.take();
            let stderr = child.stderr.take();
            let out_o = out.clone();
            let read_out = std::thread::spawn(move || {
                if let Some(mut o) = stdout {
                    let mut chunk = [0u8; 4096];
                    while let Ok(n) = o.read(&mut chunk) {
                        if n == 0 {
                            break;
                        }
                        out_o.lock().unwrap().push_str(&String::from_utf8_lossy(&chunk[..n]));
                    }
                }
            });
            let out_e = out.clone();
            let read_err = std::thread::spawn(move || {
                if let Some(mut e) = stderr {
                    let mut chunk = [0u8; 4096];
                    while let Ok(n) = e.read(&mut chunk) {
                        if n == 0 {
                            break;
                        }
                        out_e.lock().unwrap().push_str(&String::from_utf8_lossy(&chunk[..n]));
                    }
                }
            });
            let code = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
            let _ = read_out.join();
            let _ = read_err.join();
            out.lock().unwrap().push_str(&format!("\n(exit {code})\n"));
            done.store(true, std::sync::atomic::Ordering::Relaxed);
        });
    }

    /// The health buffer (parity probes).
    pub fn buffer_text(&self) -> String {
        self.health_out.lock().unwrap().clone()
    }

    /// A header click: ✕ hides, the icon pops the app menu, 10 / 11 are copy output / copy config path.
    #[cfg(target_os = "macos")]
    fn header_click(&mut self, id: i32) {
        use crate::ui::chrome::{HEADER_CLOSE_ID, HEADER_ICON_ID};
        match id {
            HEADER_CLOSE_ID => self.hand_back(),
            HEADER_ICON_ID => {
                if let Some(ch) = &self.chrome {
                    let r = ch.icon_button_rect();
                    crate::app::menu::pop_status_menu(ch, r.x, r.max_y() + 4.0);
                }
            }
            10 | 11 => {
                if id == 10 {
                    copy_text(&self.health_out.lock().unwrap());
                } else {
                    copy_text(&crate::app::paths::Paths::from_env().commands_conf_path());
                }
                if let Some(ch) = &self.chrome {
                    ch.flash(id);
                }
            }
            _ => {}
        }
    }

    #[cfg(target_os = "macos")]
    fn show_macos(&mut self, mtm: objc2::MainThreadMarker) {
        use crate::ui::popup::{CardFrame, PopupConfig, PopupPanel};
        use objc2_app_kit::{NSAutoresizingMaskOptions, NSFont, NSScreen, NSScrollView, NSTextView};
        use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

        if self.window.is_none() {
            let colors = crate::ui::theme::section_colors(self.kind.name());
            let w = self.spec.width.max(420.0);
            let h = self.spec.height.max(220.0);
            let cfg = PopupConfig {
                name: self.kind.name().to_string(),
                frame: CardFrame { x: 0.0, y: 0.0, width: w, height: h },
                tool_panel: true,
                floating: true,
                enable_resize: true,
                ..PopupConfig::default()
            };
            let panel = PopupPanel::create(mtm, &cfg);
            panel.setTitle(&NSString::from_str(self.kind.name()));
            let icon = Some(crate::ui::style::glyph_icon(
                "heart.fill",
                "♥",
                crate::ui::theme::Rgba::new(1.0, 0.23, 0.19, 0.9),
                22.0,
            ));
            let frame = crate::ui::panel_frame::build(
                mtm,
                w,
                h,
                crate::ui::panel_frame::PanelSpec {
                    colors,
                    header_color: Some(crate::ui::theme::section_header_color(self.kind.name())),
                    title: None,
                    meta: "",
                    buttons: vec![("copy output".into(), 10), ("copy config path".into(), 11)],
                    icon,
                    tint_alpha: 0.78,
                },
            );
            let content = frame.content.clone();
            {
                let click = self.click.clone();
                frame.chrome.set_on_click(Box::new(move |id| click.set(id)));
            }
            self.chrome = Some(frame.chrome.clone());
            let ch = content.frame().size.height;

            let scroll = NSScrollView::new(mtm);
            scroll.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, ch.max(0.0))));
            scroll.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            scroll.setHasVerticalScroller(true);
            scroll.setAutohidesScrollers(true);
            scroll.setDrawsBackground(false);
            let text = NSTextView::new(mtm);
            text.setEditable(false);
            text.setSelectable(true);
            // Rich text: the health panel paints ANSI runs (the text storage's attributes).
            text.setRichText(true);
            text.setDrawsBackground(false);
            text.setTextColor(Some(&colors.text.to_nscolor()));
            text.setInsertionPointColor(Some(&colors.accent_on().to_nscolor()));
            let size = 13.0;
            let font = if self.spec.font.is_empty() {
                NSFont::monospacedSystemFontOfSize_weight(size, unsafe { objc2_app_kit::NSFontWeightRegular })
            } else {
                NSFont::fontWithName_size(&NSString::from_str(&self.spec.font), size).unwrap_or_else(|| {
                    NSFont::monospacedSystemFontOfSize_weight(size, unsafe { objc2_app_kit::NSFontWeightRegular })
                })
            };
            text.setFont(Some(&font));
            text.setTextContainerInset(NSSize::new(14.0, 14.0));
            text.setVerticallyResizable(true);
            text.setHorizontallyResizable(false);
            text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            if let Some(tc) = unsafe { text.textContainer() } {
                tc.setWidthTracksTextView(true);
            }
            unsafe {
                text.setAutomaticQuoteSubstitutionEnabled(false);
                text.setAutomaticDashSubstitutionEnabled(false);
            }
            text.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, ch.max(0.0))));
            scroll.setDocumentView(Some(&text));
            content.addSubview(&scroll);
            self.editor = Some(text);
            self.colors = Some(colors);

            panel.setContentView(Some(&frame.root));
            self.window = Some(panel);
        }
        if let Some(panel) = &self.window {
            let vf = NSScreen::mainScreen(mtm)
                .map(|s| s.visibleFrame())
                .unwrap_or(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 900.0)));
            let f = panel.frame();
            let x = vf.origin.x + (vf.size.width - f.size.width) / 2.0;
            let y = vf.origin.y + (vf.size.height - f.size.height) / 2.0 + vf.size.height * 0.06;
            panel.setFrameOrigin(NSPoint::new(x, y));
            panel.orderFrontRegardless();
            panel.makeKeyWindow();
            let pf = panel.frame();
            self.frame = [pf.origin.x, pf.origin.y, pf.size.width, pf.size.height];
        }
        self.run_health();
    }

    #[cfg(target_os = "macos")]
    fn poll_macos(&mut self) {
        let click = self.click.replace(0);
        if click != 0 {
            self.header_click(click);
        }
        // Streaming: render the buffer's ANSI colors as attributes.
        let text = self.health_out.lock().unwrap().clone();
        let text = if text.is_empty() && !self.health_done.load(std::sync::atomic::Ordering::Relaxed) {
            "running health-checks…".to_string()
        } else {
            text
        };
        if text != self.health_shown {
            self.health_shown = text.clone();
            if let (Some(editor), Some(c)) = (&self.editor, self.colors) {
                let font = editor.font().unwrap_or_else(|| objc2_app_kit::NSFont::systemFontOfSize(13.0));
                let attr = crate::ui::ansi_text::attributed(&text, &font, &c);
                if let Some(ts) = unsafe { editor.textStorage() } {
                    ts.setAttributedString(&attr);
                }
                {
                    use objc2_app_kit::NSStandardKeyBindingResponding;
                    unsafe { editor.scrollToEndOfDocument(None) };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_round_trip() {
        assert_eq!(ToolKind::from_name(ToolKind::HealthChecks.name()), Some(ToolKind::HealthChecks));
        assert_eq!(ToolKind::from_name("health"), Some(ToolKind::HealthChecks));
        assert!(ToolKind::is_panel("health"));
        assert!(!ToolKind::is_panel("prettyprint"), "moved to Lens");
        assert!(!ToolKind::is_panel("paths"));
    }

    #[test]
    fn section_vars_reads_the_section() {
        let t = "[a]\nx = 1\n[health-checks]\nscript = \"bash \\\"q\\\"\"\nwidth = 700\n[b]\nwidth = 1\n";
        let v = section_vars(t, "health-checks");
        assert_eq!(v.get("script").map(String::as_str), Some("bash \"q\""));
        assert_eq!(v.get("width").map(String::as_str), Some("700"));
        assert!(section_vars(t, "missing").is_empty());
    }

    #[test]
    fn tool_spec_defaults() {
        let s = ToolSpec::defaults(ToolKind::HealthChecks);
        assert_eq!((s.width, s.height), (800.0, 640.0));
    }

    #[test]
    fn health_with_no_script_reports_exit_zero() {
        let mut p = ToolPanel::new(ToolKind::HealthChecks, &AppSettings::default());
        p.spec.script.clear();
        p.run_health();
        for _ in 0..100 {
            if p.health_done.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(p.buffer_text(), "(exit 0)\n");
        assert_eq!(p.test_state()["running"], json!(false));
    }

    #[test]
    fn health_snapshot_reports_running() {
        let p = ToolPanel::new(ToolKind::HealthChecks, &AppSettings::default());
        assert!(!p.is_shown());
        assert_eq!(p.test_state()["shown"], json!(false));
    }
}
