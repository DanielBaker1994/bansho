//! The AI view's right-pane modes and its Outlook preview HTML (`RichText` forwards to
//! `pylib/ai_format.py`: pandoc + Outlook styling). The engine is `ks_core::engines::polish`.

use serde_json::{json, Value};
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
    Outlook,
}

impl PaneMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PaneMode::Diff => "diff",
            PaneMode::Outlook => "outlook",
        }
    }

    pub fn title(self) -> String {
        match self {
            PaneMode::Diff => "Changes".into(),
            PaneMode::Outlook => "Outlook".into(),
        }
    }

    pub fn target(self) -> Option<PasteTarget> {
        match self {
            PaneMode::Outlook => Some(PasteTarget::Outlook),
            _ => None,
        }
    }

    pub fn all() -> Vec<PaneMode> {
        vec![PaneMode::Diff, PaneMode::Outlook]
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

    pub fn html(md: &str, target: PasteTarget) -> Option<String> {
        if !Self::available() {
            return None;
        }
        let params = json!({"md": md, "target": target.key(), "pandoc": Self::pandoc_bin()});
        ai_string("ai.html", params, "html", 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_mode_shape() {
        assert_eq!(PaneMode::Diff.as_str(), "diff");
        assert_eq!(PaneMode::Diff.title(), "Changes");
        assert_eq!(PaneMode::Outlook.target(), Some(PasteTarget::Outlook));
        assert_eq!(PaneMode::Diff.target(), None);
        assert_eq!(PaneMode::all(), vec![PaneMode::Diff, PaneMode::Outlook]);
        assert_eq!(PasteTarget::Outlook.key(), "outlook");
    }
}
