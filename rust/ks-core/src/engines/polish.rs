//! Polish: the herdr agent `email` rewrites markdown / email text, through dotfiles' `mdgen polish`.
//! One engine for every surface: the AI view (main app) and Hyper+E (quick agent, any app's selection).
//! The text goes to a file in ~/Library/Caches/bansho/polish/, the agent edits it, the file is read back.
//!   [ai] mdgen-bin (default ~/.local/bin/mdgen) · pandoc-bin (HTML <-> markdown for the clipboard)

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// What to ask for: `selection` = a snippet copied from an app (no subject, greeting or sign-off);
/// `note` = an extra instruction ("shorter", "layout only").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PolishRequest {
    pub selection: bool,
    pub note: String,
}

/// A finished run: the text read back, the agent's short reply, whether it changed anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Polished {
    pub text: String,
    pub reply: String,
    pub changed: bool,
}

/// `mdgen polish` exit codes (dotfiles markdown_generator/mdgen.py).
pub const EXIT_OK: i32 = 0;
pub const EXIT_UNCHANGED: i32 = 4;

fn ai_value(key: &str) -> Option<String> {
    let text = crate::app::config::read_config_text_pure()?;
    let v = crate::app::sections::parse_sections(&text).get("ai")?.get(key)?.trim().to_string();
    (!v.is_empty()).then_some(v)
}

pub fn mdgen_bin() -> String {
    crate::app::pathfmt::expand_tilde(&ai_value("mdgen-bin").unwrap_or_else(|| "~/.local/bin/mdgen".into()))
}

pub fn pandoc_bin() -> String {
    crate::app::pathfmt::expand_tilde(&ai_value("pandoc-bin").unwrap_or_else(|| "/opt/homebrew/bin/pandoc".into()))
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

/// The draft file for one surface (`ai-view`, `selection`).
pub fn draft_path(name: &str) -> PathBuf {
    Path::new(&home()).join("Library/Caches/bansho/polish").join(format!("{name}.md"))
}

/// launchd hands apps a bare PATH; mdgen needs python3, herdr and pandoc.
fn child_path() -> String {
    let h = home();
    format!("{h}/.local/bin:/opt/homebrew/bin:/usr/local/bin:{}", std::env::var("PATH").unwrap_or_default())
}

/// `mdgen polish` arguments after the binary.
pub fn args(path: &Path, req: &PolishRequest) -> Vec<String> {
    let mut a = vec!["polish".to_string(), path.to_string_lossy().into_owned()];
    if req.selection {
        a.push("--selection".into());
    }
    let note = req.note.split_whitespace().collect::<Vec<_>>().join(" ");
    if !note.is_empty() {
        a.push("--note".into());
        a.push(note);
    }
    a
}

/// The command as one shell line (the AI view's "copy the command").
pub fn command_line(path: &Path, req: &PolishRequest) -> String {
    let q = |s: &str| {
        if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-~".contains(c)) {
            s.to_string()
        } else {
            format!("'{}'", s.replace('\'', "'\\''"))
        }
    };
    let bin = mdgen_bin().replacen(&home(), "~", 1);
    std::iter::once(bin).chain(args(path, req)).map(|s| q(&s)).collect::<Vec<_>>().join(" ")
}

/// Write `text` to the surface's draft file and start `mdgen polish` on it (stdout = the agent's
/// reply, stderr = what failed). Read the result with [`read_back`] once it exits.
pub fn spawn(text: &str, name: &str, req: &PolishRequest) -> Result<(Child, PathBuf), String> {
    let path = draft_path(name);
    let child = spawn_with(&mdgen_bin(), &path, text, req)?;
    Ok((child, path))
}

/// [`spawn`] with an explicit binary and draft file (the AI view's `[ai] mdgen-bin`, tests).
pub fn spawn_with(bin: &str, path: &Path, text: &str, req: &PolishRequest) -> Result<Child, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, format!("{}\n", text.trim_end())).map_err(|e| format!("{}: {e}", path.display()))?;
    Command::new(bin)
        .args(args(path, req))
        .env("PATH", child_path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("couldn't start {bin}: {e} (dotfiles ./setup.sh links it)"))
}

/// The draft file after the run, trailing newlines trimmed.
pub fn read_back(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map(|s| s.trim_end().to_string())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The first non-blank line of `err` (mdgen's message), or `exit N`.
pub fn error_line(err: &str, code: i32) -> String {
    err.lines().map(str::trim).filter(|l| !l.is_empty()).next().map(str::to_string).unwrap_or_else(|| format!("exit {code}"))
}

/// Interpret a finished run (shared by [`run`] and the AI view's streaming child).
pub fn outcome(path: &Path, code: i32, reply: &str, err: &str) -> Result<Polished, String> {
    let reply = reply.trim().to_string();
    match code {
        EXIT_OK | EXIT_UNCHANGED => Ok(Polished { text: read_back(path)?, reply, changed: code == EXIT_OK }),
        _ => Err(error_line(err, code)),
    }
}

/// Blocking run (call off the main thread).
pub fn run(text: &str, name: &str, req: &PolishRequest) -> Result<Polished, String> {
    let (child, path) = spawn(text, name, req)?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let code = out.status.code().unwrap_or(-1);
    outcome(&path, code, &String::from_utf8_lossy(&out.stdout), &String::from_utf8_lossy(&out.stderr))
}

/// The first line of the agent's reply, short enough for a toast or a status line.
pub fn headline(reply: &str) -> String {
    let line = reply.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let mut s: String = line.chars().take(140).collect();
    if line.chars().count() > 140 {
        s.push('…');
    }
    s
}

fn pandoc(args: &[&str], input: &str) -> Option<String> {
    let mut child = Command::new(pandoc_bin())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let input = input.to_string();
    std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let out = child.wait_with_output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

/// A rich selection (Outlook, Teams, a browser) as markdown: bold, links, lists survive the trip.
pub fn html_to_markdown(html: &str) -> Option<String> {
    pandoc(&["-f", "html", "-t", "gfm-raw_html", "--wrap=none"], html).filter(|s| !s.trim().is_empty())
}

/// The polished markdown as an HTML fragment for the clipboard's rich flavor.
pub fn markdown_to_html(md: &str) -> Option<String> {
    pandoc(&["-f", "gfm", "-t", "html", "--wrap=none"], md).filter(|s| !s.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_shape() {
        let p = Path::new("/tmp/x.md");
        assert_eq!(args(p, &PolishRequest::default()), vec!["polish", "/tmp/x.md"]);
        let req = PolishRequest { selection: true, note: "  keep\n it short ".into() };
        assert_eq!(args(p, &req), vec!["polish", "/tmp/x.md", "--selection", "--note", "keep it short"]);
        assert!(command_line(p, &req).ends_with("polish /tmp/x.md --selection --note 'keep it short'"));
    }

    #[test]
    fn headline_takes_first_line_and_caps_length() {
        assert_eq!(headline("\n Fixed casing.\nMore detail"), "Fixed casing.");
        assert_eq!(headline(&"x".repeat(150)).chars().count(), 141);
        assert_eq!(headline(""), "");
    }

    #[test]
    fn pandoc_keeps_bold_links_and_lists() {
        if !std::path::Path::new(&pandoc_bin()).exists() {
            eprintln!("skipping: pandoc missing");
            return;
        }
        let md = html_to_markdown("<p>Hi <b>team</b>, see <a href=\"https://x.io\">this</a></p><ul><li>one</li></ul>").unwrap();
        assert_eq!(md, "Hi **team**, see [this](https://x.io)\n\n- one");
        let html = markdown_to_html("Hi **team**").unwrap();
        assert_eq!(html, "<p>Hi <strong>team</strong></p>");
    }

    /// Talks to the real agent (herdr running, dotfiles mdgen linked):
    /// `cargo test -p ks-core polish::tests::real_agent -- --ignored`
    #[test]
    #[ignore = "needs herdr + the email agent"]
    fn real_agent_round_trip() {
        let req = PolishRequest { selection: true, note: String::new() };
        let p = run("thx for the update, i will check it tmrw", "test", &req).expect("polish ran");
        assert!(p.changed, "reply: {}", p.reply);
        assert!(p.text.starts_with("Thanks"), "text: {}", p.text);
        let _ = std::fs::remove_file(draft_path("test"));
    }

    #[test]
    fn outcome_codes() {
        let dir = std::env::temp_dir().join(format!("polish-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("d.md");
        std::fs::write(&p, "Hello there.\n\n").unwrap();
        let ok = outcome(&p, 0, " Fixed casing.\n", "").unwrap();
        assert_eq!((ok.text.as_str(), ok.reply.as_str(), ok.changed), ("Hello there.", "Fixed casing.", true));
        assert!(!outcome(&p, EXIT_UNCHANGED, "No changes needed.", "unchanged").unwrap().changed);
        assert_eq!(outcome(&p, 1, "", "\nherdr not reachable\nmore").unwrap_err(), "herdr not reachable");
        assert_eq!(outcome(&p, 3, "", "").unwrap_err(), "exit 3");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
