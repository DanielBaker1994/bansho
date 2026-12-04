//! The AI view's rules and rich-text copy. The engine is `ks_core::engines::polish` (the herdr agent
//! `email`); `RichText` forwards to `pylib/ai_format.py` (pandoc + Outlook styling). The AppKit-only
//! pieces of `RichText` (`rtf` / `copy`) are implemented on macOS behind
//! `#[cfg(target_os = "macos")]` and fall back to no-ops elsewhere.

use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteTarget {
    Outlook,
}

impl PasteTarget {
    pub fn title(self) -> &'static str {
        match self {
            PasteTarget::Outlook => "Outlook",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            PasteTarget::Outlook => "outlook",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneMode {
    Diff,
    Markdown,
    Outlook,
}

impl PaneMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PaneMode::Diff => "diff",
            PaneMode::Markdown => "markdown",
            PaneMode::Outlook => "outlook",
        }
    }

    pub fn title(self) -> String {
        let raw = self.as_str();
        let mut chars = raw.chars();
        match chars.next() {
            Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    }

    pub fn target(self) -> Option<PasteTarget> {
        match self {
            PaneMode::Outlook => Some(PasteTarget::Outlook),
            _ => None,
        }
    }

    pub fn all(diff: bool) -> Vec<PaneMode> {
        let mut out = Vec::new();
        if diff {
            out.push(PaneMode::Diff);
        }
        out.push(PaneMode::Markdown);
        out.push(PaneMode::Outlook);
        out
    }
}

fn ai_call(method: &str, params: Value, timeout_secs: u64) -> Option<Value> {
    crate::app::python_helper::PythonHelper::shared()
        .call(
            method,
            params,
            Duration::from_secs(timeout_secs),
            Duration::from_secs(5),
        )
        .ok()
}

fn ai_box(method: &str, params: Value, timeout_secs: u64) -> Option<Value> {
    ai_call(method, params, timeout_secs).filter(Value::is_object)
}

fn ai_string(method: &str, params: Value, key: &str, timeout_secs: u64) -> Option<String> {
    ai_box(method, params, timeout_secs)?
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// `aiSetting` / `aiNumber` from AIWindow.swift: the `[ai]` entry with this key
/// in the live config (override merged).
pub fn ai_section_value(key: &str) -> Option<String> {
    let text = ks_core::app::config::read_config_text().unwrap_or_default();
    ks_core::app::sections::parse_sections(&text).get("ai")?.get(key).cloned()
}

pub fn ai_setting(key: &str, fallback: &str) -> String {
    let value = ai_section_value(key).map(|s| s.trim().to_string()).unwrap_or_default();
    if value.is_empty() {
        fallback.to_string()
    } else {
        value
    }
}

use ks_core::app::pathfmt::expand_tilde;

use ks_core::app::python_helper::is_executable;

pub struct RichText;

impl RichText {
    pub fn pandoc_bin() -> String {
        expand_tilde(&ai_setting("pandoc-bin", "/opt/homebrew/bin/pandoc"))
    }

    pub fn available() -> bool {
        is_executable(&Self::pandoc_bin())
    }

    pub fn markdown(md: &str, target: PasteTarget) -> String {
        ai_string(
            "ai.markdown",
            json!({"md": md, "target": target.key()}),
            "text",
            60,
        )
        .unwrap_or_else(|| md.to_string())
    }

    pub fn html(md: &str, target: PasteTarget) -> Option<String> {
        if !Self::available() {
            return None;
        }
        let params = json!({"md": md, "target": target.key(), "pandoc": Self::pandoc_bin()});
        ai_string("ai.html", params, "html", 60)
    }

    pub fn document(fragment: &str) -> String {
        format!("<html><head><meta charset=\"utf-8\"></head><body>{fragment}</body></html>")
    }

    /// Mirrors Swift `RichText.rtf(_:)`: parse [`Self::document`] as an HTML
    /// `NSAttributedString`, then serialize it to RTF data. `None` on any
    /// failure (including off-macOS).
    pub fn rtf(fragment: &str) -> Option<Vec<u8>> {
        #[cfg(target_os = "macos")]
        {
            Self::rtf_appkit(fragment)
        }
    }

    #[cfg(target_os = "macos")]
    fn rtf_appkit(fragment: &str) -> Option<Vec<u8>> {
        use objc2::runtime::AnyObject;
        use objc2::AnyThread;
        use objc2_app_kit::{
            NSAttributedStringDocumentFormats, NSCharacterEncodingDocumentOption,
            NSDocumentTypeDocumentAttribute, NSDocumentTypeDocumentOption, NSHTMLTextDocumentType,
            NSRTFTextDocumentType, NSAttributedStringDocumentAttributeKey,
            NSAttributedStringDocumentReadingOptionKey,
        };
        use objc2_foundation::{
            NSAttributedString, NSData, NSDictionary, NSNumber, NSRange, NSString,
        };

        let doc = Self::document(fragment);
        let data = NSData::with_bytes(doc.as_bytes());

        // Reading options: `[.documentType: .html, .characterEncoding: UTF-8]`
        // (`NSUTF8StringEncoding == 4`).
        let html_type: &AnyObject =
            unsafe { &*(NSHTMLTextDocumentType as *const NSString as *const AnyObject) };
        let encoding: objc2::rc::Retained<AnyObject> = NSNumber::new_u64(4).into();
        let read_keys: [&NSAttributedStringDocumentReadingOptionKey; 2] =
            unsafe { [NSDocumentTypeDocumentOption, NSCharacterEncodingDocumentOption] };
        let read_objs: [&AnyObject; 2] = [html_type, &encoding];
        let read_options: objc2::rc::Retained<
            NSDictionary<NSAttributedStringDocumentReadingOptionKey, AnyObject>,
        > = NSDictionary::from_slices(&read_keys, &read_objs);

        let mut attrs: Option<
            objc2::rc::Retained<NSDictionary<NSAttributedStringDocumentAttributeKey, AnyObject>>,
        > = None;
        let attr = unsafe {
            NSAttributedString::initWithData_options_documentAttributes_error(
                NSAttributedString::alloc(),
                &data,
                &read_options,
                Some(&mut attrs),
            )
        }
        .ok()?;

        // Write options: `[.documentType: .rtf]`.
        let rtf_type: &AnyObject =
            unsafe { &*(NSRTFTextDocumentType as *const NSString as *const AnyObject) };
        let write_keys: [&NSAttributedStringDocumentAttributeKey; 1] =
            unsafe { [NSDocumentTypeDocumentAttribute] };
        let write_objs: [&AnyObject; 1] = [rtf_type];
        let write_options: objc2::rc::Retained<
            NSDictionary<NSAttributedStringDocumentAttributeKey, AnyObject>,
        > = NSDictionary::from_slices(&write_keys, &write_objs);

        let range = NSRange::new(0, attr.length());
        let out =
            unsafe { attr.dataFromRange_documentAttributes_error(range, &write_options) }.ok()?;
        Some(out.to_vec())
    }

    /// Mirrors Swift `RichText.copy(markdown:fragment:for:)`: one pasteboard
    /// item carrying the HTML fragment, its RTF rendering, and the target's
    /// Markdown as plain text. A no-op off macOS.
    pub fn copy(markdown: &str, fragment: Option<&str>, target: PasteTarget) {
        #[cfg(target_os = "macos")]
        {
            Self::copy_appkit(markdown, fragment, target);
        }
    }

    #[cfg(target_os = "macos")]
    fn copy_appkit(markdown: &str, fragment: Option<&str>, target: PasteTarget) {
        use objc2::rc::Retained;
        use objc2::runtime::ProtocolObject;
        use objc2_app_kit::{
            NSPasteboard, NSPasteboardItem, NSPasteboardTypeHTML, NSPasteboardTypeRTF,
            NSPasteboardTypeString, NSPasteboardWriting,
        };
        use objc2_foundation::{NSArray, NSData, NSString};

        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        let item = NSPasteboardItem::new();
        if let Some(f) = fragment {
            let html = NSString::from_str(&Self::document(f));
            let _ = item.setString_forType(&html, unsafe { NSPasteboardTypeHTML });
            if let Some(rtf) = Self::rtf(f) {
                let _ = item.setData_forType(
                    &NSData::with_bytes(&rtf),
                    unsafe { NSPasteboardTypeRTF },
                );
            }
        }
        let text = NSString::from_str(&Self::markdown(markdown, target));
        let _ = item.setString_forType(&text, unsafe { NSPasteboardTypeString });

        let writable: Retained<ProtocolObject<dyn NSPasteboardWriting>> =
            ProtocolObject::from_retained(item);
        let objects = NSArray::from_retained_slice(&[writable]);
        pb.writeObjects(&objects);
    }
}

/// One AI-view rule: a `.md` file in `[ai] rules-dir`. Frontmatter `name`, `output` (diff | plain),
/// `placeholder`, `selection` (true = a reply / chat snippet: no subject, greeting or sign-off); the body
/// is an optional note for the email agent ("layout only, keep every word"). The agent's own rules
/// live in dotfiles (markdown_generator/email_agent/CLAUDE.md).
#[derive(Debug, Clone, PartialEq)]
pub struct AIRule {
    pub path: String,
    pub name: String,
    pub output: String,
    pub placeholder: String,
    pub selection: bool,
    pub note: String,
    pub warnings: Vec<String>,
}

impl AIRule {
    pub fn new(path: &str, name: &str) -> Self {
        AIRule {
            path: path.to_string(),
            name: name.to_string(),
            output: "diff".to_string(),
            placeholder: String::new(),
            selection: false,
            note: String::new(),
            warnings: Vec::new(),
        }
    }

    pub fn file(&self) -> String {
        Path::new(&self.path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn diff(&self) -> bool {
        self.output == "diff"
    }

    /// Parse a rule file's text (`---` frontmatter, `#` comment lines, then the note).
    pub fn parse(path: &str, text: &str) -> AIRule {
        let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut rule = AIRule::new(path, &stem);
        let mut lines = text.lines();
        let mut body: Vec<&str> = Vec::new();
        if text.trim_start().starts_with("---") {
            lines.next();
            let mut unknown = Vec::new();
            for l in lines.by_ref() {
                let t = l.trim();
                if t == "---" {
                    break;
                }
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                let Some((k, v)) = t.split_once(':') else { continue };
                let v = v.trim().trim_matches('"').to_string();
                match k.trim() {
                    "name" if !v.is_empty() => rule.name = v,
                    "output" => rule.output = if v == "plain" { "plain".into() } else { "diff".into() },
                    "placeholder" => rule.placeholder = v,
                    "selection" => rule.selection = v == "true",
                    other => unknown.push(other.to_string()),
                }
            }
            if !unknown.is_empty() {
                rule.warnings.push(format!("ignored: {} (old fm rule?)", unknown.join(", ")));
            }
        }
        body.extend(lines);
        rule.note = body.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
        rule
    }

    pub fn load(path: &str) -> AIRule {
        AIRule::parse(path, &std::fs::read_to_string(path).unwrap_or_default())
    }

    /// What `mdgen polish` is asked for this rule.
    pub fn request(&self) -> ks_core::engines::polish::PolishRequest {
        ks_core::engines::polish::PolishRequest { selection: self.selection, note: self.note.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_mode_shape() {
        assert_eq!(PaneMode::Diff.as_str(), "diff");
        assert_eq!(PaneMode::Markdown.title(), "Markdown");
        assert_eq!(PaneMode::Outlook.target(), Some(PasteTarget::Outlook));
        assert_eq!(PaneMode::Markdown.target(), None);
        let all = PaneMode::all(true);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0], PaneMode::Diff);
        assert_eq!(PaneMode::all(false), vec![PaneMode::Markdown, PaneMode::Outlook]);
        assert_eq!(PasteTarget::Outlook.key(), "outlook");
    }

    #[test]
    fn airule_parse() {
        let r = AIRule::parse(
            "/r/fmt.md",
            "---\n# comment\nname: Markdown Format\noutput: diff\nselection: true\ngreedy: true\n---\nLayout only,\nkeep every word.\n",
        );
        assert_eq!(r.file(), "fmt.md");
        assert_eq!(r.name, "Markdown Format");
        assert!(r.diff() && r.selection);
        assert_eq!(r.note, "Layout only, keep every word.");
        assert_eq!(r.warnings, vec!["ignored: greedy (old fm rule?)".to_string()]);
        let bare = AIRule::parse("/r/plain-note.md", "just a note");
        assert_eq!((bare.name.as_str(), bare.note.as_str(), bare.diff()), ("plain-note", "just a note", true));
        assert_eq!(bare.request().note, "just a note");
    }

    /// `RichText::rtf` builds an RTF document from the HTML wrapper. The
    /// AppKit text system is main-thread-bound, so skip (rather than hazard an
    /// off-thread call) when libtest's worker thread is not the main thread.
    #[cfg(target_os = "macos")]
    #[test]
    fn rtf_produces_rtf_document() {
        if objc2::MainThreadMarker::new().is_none() {
            eprintln!("skipping: not on the main thread");
            return;
        }
        match RichText::rtf("<b>hi</b>") {
            Some(data) => assert!(
                data.starts_with(b"{\\rtf"),
                "expected an RTF header, got {:?}",
                &data[..data.len().min(16)]
            ),
            None => eprintln!("skipping: NSAttributedString HTML->RTF unavailable"),
        }
    }
}
