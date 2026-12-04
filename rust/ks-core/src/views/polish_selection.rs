//! Hyper+E: polish the selection in any app (Outlook, Teams, Slack, a browser) with the herdr agent `email`.
//! Copies it (Cmd+C), turns rich text into markdown, runs [`crate::engines::polish`], puts the result back on
//! the clipboard as HTML + RTF + markdown text, and pastes it (Cmd+V) if the same app still has focus.
//! Watch or restart the agent: herdr prefix+a → email. Needs Accessibility (status menu ▸ Permissions…).

use crate::engines::polish::{self, PolishRequest};
use crate::platform::{clipboard, keys, run_on_main};
use std::time::{Duration, Instant};

const OK: &str = "checkmark.circle";
const WORKING: &str = "ellipsis.circle";
const ERR: &str = "exclamationmark.triangle";

fn toast(text: String, symbol: &'static str) {
    run_on_main(move || crate::ui::toast::show(&text, symbol));
}

/// The hotkey callback (main thread). Everything slow runs on a worker thread.
pub fn polish_selection() {
    if !crate::platform::permissions::accessibility() {
        crate::platform::permissions::request_accessibility();
        crate::ui::toast::show("Hyper+E needs Accessibility: bansho menu ▸ Permissions…", ERR);
        return;
    }
    let front = keys::frontmost_pid();
    std::thread::spawn(move || {
        keys::wait_modifiers_released(Duration::from_millis(800));
        let before = clipboard::change_count();
        keys::send_cmd(keys::KEY_C);
        let end = Instant::now() + Duration::from_millis(800);
        while clipboard::change_count() == before && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(15));
        }
        if clipboard::change_count() == before {
            return toast("Hyper+E: select some text first".into(), ERR);
        }
        let text = clipboard::get_html()
            .and_then(|h| polish::html_to_markdown(&h))
            .or_else(clipboard::get_text)
            .unwrap_or_default();
        if text.trim().is_empty() {
            return toast("Hyper+E: the selection has no text".into(), ERR);
        }
        crate::app::logging::ws_log(&format!("polish: selection {} chars", text.chars().count()));
        toast("Polishing… (herdr prefix+a → email)".into(), WORKING);
        let req = PolishRequest { selection: true, note: String::new() };
        match polish::run(&text, "selection", &req) {
            Ok(p) if p.changed => {
                let html = polish::markdown_to_html(&p.text);
                run_on_main(move || {
                    match &html {
                        Some(h) => clipboard::set_html(h, &p.text),
                        None => clipboard::set_text(&p.text),
                    };
                    if keys::frontmost_pid() == front {
                        keys::send_cmd(keys::KEY_V);
                        crate::ui::toast::show(&format!("Polished · {}", polish::headline(&p.reply)), OK);
                    } else {
                        crate::ui::toast::show("Polished text is on the clipboard (you switched apps)", OK);
                    }
                });
            }
            Ok(p) => toast(format!("No changes · {}", polish::headline(&p.reply)), OK),
            Err(e) => {
                crate::app::logging::ws_log(&format!("polish: failed: {e}"));
                toast(format!("Polish failed: {e}"), ERR)
            }
        }
    });
}
