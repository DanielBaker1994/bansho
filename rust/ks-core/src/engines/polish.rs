//! The AI view's two buttons, both dotfiles' `mdgen` on a markdown file in ~/Library/Caches/bansho/polish/:
//!   Polish          `mdgen polish`: the herdr agent `email` fixes grammar + markdown (rules:
//!                   ~/.dotfiles/markdown_generator/email_agent/CLAUDE.md), the file is read back
//!   Open in Outlook `mdgen email --open`: no AI, builds the .eml and opens the Outlook draft
//!   [ai] mdgen-bin (default ~/.local/bin/mdgen)

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// What to ask for: `note` = an extra instruction ("shorter"); empty = the agent's rules only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PolishRequest {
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

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

/// The draft file for one use (`ai-view` for Polish, `email` for Open in Outlook).
pub fn draft_path(name: &str) -> PathBuf {
    Path::new(&home()).join("Library/Caches/bansho/polish").join(format!("{name}.md"))
}

/// launchd hands apps a bare PATH; mdgen needs python3, herdr, pandoc and node.
fn child_path() -> String {
    let h = home();
    format!("{h}/.local/bin:/opt/homebrew/bin:/usr/local/bin:{}", std::env::var("PATH").unwrap_or_default())
}

/// `mdgen polish` arguments after the binary.
pub fn args(path: &Path, req: &PolishRequest) -> Vec<String> {
    let mut a = vec!["polish".to_string(), path.to_string_lossy().into_owned()];
    let note = req.note.split_whitespace().collect::<Vec<_>>().join(" ");
    if !note.is_empty() {
        a.push("--note".into());
        a.push(note);
    }
    a
}

/// Write `text` to the draft file and start `mdgen polish` on it (stdout = the agent's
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

/// Open in Outlook: write `text` to `path` and run `mdgen email <path> --open` (blocking; call off
/// the main thread). `Ok(status)`: mdgen's warning, else what happened (draft opened / clipboard only).
pub fn open_in_outlook(bin: &str, path: &Path, text: &str) -> Result<String, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, format!("{}\n", text.trim_end())).map_err(|e| format!("{}: {e}", path.display()))?;
    let out = Command::new(bin)
        .args(["email", &path.to_string_lossy(), "--open"])
        .env("PATH", child_path())
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("couldn't start {bin}: {e} (dotfiles ./setup.sh links it)"))?;
    let err = String::from_utf8_lossy(&out.stderr);
    match out.status.code().unwrap_or(-1) {
        0 if !err.trim().is_empty() => Ok(headline(&err)),
        // mdgen opens the draft only when Outlook is installed; it always copies the email.
        0 if Path::new("/Applications/Microsoft Outlook.app").exists() => Ok("Outlook draft opened (also on the clipboard)".into()),
        0 => Ok("No Outlook on this Mac: the email is on the clipboard (⌘V)".into()),
        code => Err(error_line(&err, code)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_shape() {
        let p = Path::new("/tmp/x.md");
        assert_eq!(args(p, &PolishRequest::default()), vec!["polish", "/tmp/x.md"]);
        let req = PolishRequest { note: "  keep\n it short ".into() };
        assert_eq!(args(p, &req), vec!["polish", "/tmp/x.md", "--note", "keep it short"]);
    }

    #[test]
    fn headline_takes_first_line_and_caps_length() {
        assert_eq!(headline("\n Fixed casing.\nMore detail"), "Fixed casing.");
        assert_eq!(headline(&"x".repeat(150)).chars().count(), 141);
        assert_eq!(headline(""), "");
    }

    #[cfg(unix)]
    #[test]
    fn open_in_outlook_runs_mdgen_email() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("polish-outlook-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("mdgen");
        std::fs::write(&bin, "#!/bin/sh\n[ \"$1 $3\" = 'email --open' ] || exit 9\ngrep -q Hello \"$2\" || exit 8\necho 'INFO: no Outlook, copied to the clipboard' >&2\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let note = open_in_outlook(bin.to_str().unwrap(), &dir.join("email.md"), "Hello team").unwrap();
        assert_eq!(note, "INFO: no Outlook, copied to the clipboard");
        std::fs::write(&bin, "#!/bin/sh\necho 'pandoc failed' >&2\nexit 3\n").unwrap();
        assert_eq!(open_in_outlook(bin.to_str().unwrap(), &dir.join("email.md"), "x").unwrap_err(), "pandoc failed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Talks to the real agent (herdr running, dotfiles mdgen linked):
    /// `cargo test -p ks-core polish::tests::real_agent -- --ignored`
    #[test]
    #[ignore = "needs herdr + the email agent"]
    fn real_agent_round_trip() {
        let p = run("thx for the update, i will check it tmrw", "test", &PolishRequest::default()).expect("polish ran");
        assert!(p.changed, "reply: {}", p.reply);
        assert!(p.text.contains("Thanks"), "text: {}", p.text);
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
