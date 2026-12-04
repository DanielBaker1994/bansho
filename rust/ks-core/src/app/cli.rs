//! The CLI client side of `main.swift`: everything a `bansho MODE …`
//! invocation does *before* (or instead of) becoming the daemon — forward to a
//! running daemon, print replies, hand cold hotkey starts to
//! `bin/bansho.sh` so TCC attaches to the bundle, and the lock-retry
//! loop that keeps a second daemon from starting.

use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use crate::app::hotkey;
use crate::app::paths::Paths;
use crate::app::socket::DaemonLock;
use crate::engines::pane_shot::PaneShotArgs;
use crate::engines::screenshot_annotations::ShotArgs;

/// `ipcSocketTimeout`: how long a fire-and-forget launch message may take to connect.
const IPC_TIMEOUT: Duration = Duration::from_secs(1);

/// What `main` does after the client pass.
pub enum Outcome {
    /// Done: exit with this code.
    Exit(i32),
    /// Become the daemon, applying `mode` once it is up (`openCommand`).
    Daemon { mode: Option<String>, lock: DaemonLock },
    /// Become the quick agent (`bansho quick [show|screenshot]`), which
    /// owns Hyper+S / Hyper+X on its own socket and lock.
    Quick { action: crate::app::quick::StartAction, lock: DaemonLock },
}

/// `sendLaunchMessage`: connect (bounded), write `name\n`, no reply.
pub fn send_launch_message(sock: &str, name: &str) -> bool {
    let Ok(mut s) = connect_bounded(sock) else {
        return false;
    };
    let mut line = name.as_bytes().to_vec();
    line.push(b'\n');
    s.write_all(&line).is_ok()
}

/// `sendRequest`: write `msg\n` and read the whole reply until EOF (or the
/// timeout). `None` when no daemon answers the connect.
#[cfg(unix)]
pub fn send_request(sock: &str, msg: &str, timeout: Duration) -> Option<Vec<u8>> {
    let mut s = UnixStream::connect(sock).ok()?;
    let _ = s.set_read_timeout(Some(timeout));
    let mut line = msg.as_bytes().to_vec();
    line.push(b'\n');
    s.write_all(&line).ok()?;
    let mut out = Vec::new();
    let mut buf = [0u8; 65536];
    loop {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    Some(out)
}

#[cfg(unix)]
fn connect_bounded(sock: &str) -> std::io::Result<UnixStream> {
    // A unix-socket connect either succeeds or fails at once; the only wait is
    // a full backlog, which the write timeout bounds.
    let s = UnixStream::connect(sock)?;
    let _ = s.set_write_timeout(Some(IPC_TIMEOUT));
    Ok(s)
}

fn not_running() -> i32 {
    eprintln!("bansho is not running");
    1
}

/// Hand a cold start to `bin/bansho.sh MODE` (LaunchServices `open`, so
/// TCC attaches to the bundle) unless launchd started us. Returns only when it
/// cannot exec.
fn exec_launcher(paths: &Paths, mode: &str) {
    #[cfg(target_os = "macos")]
    {
        if unsafe { libc::getppid() } == 1 {
            return;
        }
        let script = format!("{}/bin/bansho.sh", paths.asset_dir());
        if is_executable(&script) {
            use std::os::unix::process::CommandExt;
            let _ = std::process::Command::new(&script).arg(mode).exec();
        }
    }
}

#[cfg(target_os = "macos")]
use crate::app::python_helper::is_executable;

/// The client pass. `args` is the full argv.
pub fn run(args: &[String], paths: &Paths) -> Outcome {
    let sock = paths.notes_socket_path();
    // macOS LaunchServices occasionally passes `-psn_0_…`; treat it as a bare launch.
    let arg1 = args.get(1).map(String::as_str).filter(|a| !a.starts_with("-psn_"));

    if std::env::var_os("WS_PING_ONLY").is_some() {
        let name = arg1.unwrap_or(&paths.switcher_window_name);
        return Outcome::Exit(if send_launch_message(&sock, name) { 0 } else { 1 });
    }

    let mut open_command: Option<String> = None;
    match arg1 {
        // Hyper+S: the quick agent owns the palette. No agent = exit 1, and
        // `bin/bansho.sh` cold-starts it (`quick show`).
        Some("toggle") | Some("quick-toggle") => {
            return Outcome::Exit(if send_launch_message(&paths.quick_socket_path(), "toggle") { 0 } else { 1 });
        }
        Some("quick-show") => {
            return Outcome::Exit(if send_launch_message(&paths.quick_socket_path(), "show") { 0 } else { 1 });
        }
        Some("quick-quit") => {
            return Outcome::Exit(if send_launch_message(&paths.quick_socket_path(), "quit") { 0 } else { not_running() });
        }
        Some("quick-state") => {
            let Some(data) = send_request(&paths.quick_socket_path(), "state", Duration::from_secs(3)) else {
                return Outcome::Exit(not_running());
            };
            let _ = std::io::stdout().write_all(&data);
            return Outcome::Exit(0);
        }
        Some("quick") => {
            // The agent: take its own lock, or hand the start action to the
            // one already running (`open -n` always starts a second process).
            let action = crate::app::quick::start_action(args.get(2).map(String::as_str));
            if let Some(lock) = DaemonLock::try_acquire(paths.quick_lock_path()) {
                return Outcome::Quick { action, lock };
            }
            // `quick resident` (the KeepAlive login item, via `open -W`): an
            // agent is already up, so stand by until it exits and take over,
            // instead of exiting (launchd would respawn us every 10 s).
            if args.get(2).map(String::as_str) == Some("resident") {
                if let Some(lock) = DaemonLock::acquire_blocking(paths.quick_lock_path()) {
                    return Outcome::Quick { action, lock };
                }
                return Outcome::Exit(1);
            }
            let qsock = paths.quick_socket_path();
            match action {
                crate::app::quick::StartAction::Show => {
                    send_launch_message(&qsock, "show");
                }
                crate::app::quick::StartAction::Screenshot => {
                    send_launch_message(&qsock, "screenshot");
                }
                crate::app::quick::StartAction::None => {}
            }
            return Outcome::Exit(0);
        }
        Some("jira-poll") => {
            let action = args.get(2).map(String::as_str).unwrap_or("toggle");
            if !["on", "off", "toggle", "setup", "dashboard"].contains(&action) {
                eprintln!("usage: bansho jira-poll on|off|toggle|setup|dashboard");
                return Outcome::Exit(2);
            }
            let msg = match action {
                "setup" => "jira-setup".to_string(),
                "dashboard" => "jira-dashboard".to_string(),
                a => format!("jira-poll-{a}"),
            };
            return Outcome::Exit(if send_launch_message(&sock, &msg) { 0 } else { not_running() });
        }
        Some(verb @ ("reload" | "restart")) => {
            let Some(data) = send_request(&sock, verb, Duration::from_secs(15)) else {
                return Outcome::Exit(not_running());
            };
            let reply = String::from_utf8_lossy(&data).trim().to_string();
            if reply.is_empty() {
                eprintln!("the running bansho is too old for '{verb}': restart it once");
                return Outcome::Exit(1);
            }
            println!("{reply}");
            return Outcome::Exit(if reply.contains("\"ok\":true") { 0 } else { 1 });
        }
        Some("background") => {
            // Silent start (login item / installer): if already up, stay quiet.
            if send_launch_message(&sock, "ping") {
                return Outcome::Exit(0);
            }
            open_command = Some("background".to_string());
        }
        Some("open") => {
            if send_launch_message(&sock, "open") {
                return Outcome::Exit(0);
            }
            exec_launcher(paths, "open");
            open_command = Some("open".to_string());
        }
        Some("setup") => {
            if send_launch_message(&sock, "setup") {
                return Outcome::Exit(0);
            }
            open_command = Some("setup".to_string());
        }
        Some(verb @ ("screenshot" | "quick-screenshot")) => {
            let words: Vec<String> = args[2..].to_vec();
            let parsed = match ShotArgs::parse(&words) {
                Ok(a) => a,
                Err(p) => {
                    eprintln!("bansho {verb}: {}", p.message);
                    return Outcome::Exit(2);
                }
            };
            let msg = std::iter::once("screenshot".to_string())
                .chain(words.iter().cloned())
                .collect::<Vec<_>>()
                .join("\t");
            // The quick agent first (it owns Hyper+X); `screenshot` then falls
            // back to a running main daemon, `quick-screenshot` does not.
            let mut targets = vec![paths.quick_socket_path()];
            if verb == "screenshot" {
                targets.push(sock.clone());
            }
            if parsed.wants_reply() {
                for t in &targets {
                    let Some(data) = send_request(t, &msg, Duration::from_secs(3600)) else { continue };
                    if data.is_empty() {
                        return Outcome::Exit(1);
                    }
                    let _ = std::io::stdout().write_all(&data);
                    return Outcome::Exit(0);
                }
                return Outcome::Exit(not_running());
            }
            if targets.iter().any(|t| send_launch_message(t, &msg)) {
                return Outcome::Exit(0);
            }
            if verb == "quick-screenshot" {
                // No agent: exit 1. `bin/bansho.sh screenshot` (which
                // calls this) cold-starts it; exec'ing the launcher from here
                // would loop.
                return Outcome::Exit(1);
            }
            exec_launcher(paths, "screenshot");
            open_command = Some("screenshot".to_string());
        }
        // The quick agent first (always running), then the main daemon.
        Some("pane-shot") => return Outcome::Exit(pane_shot(&[paths.quick_socket_path(), sock.clone()], &args[2..])),
        Some(mode) if hotkey::is_hotkey_mode(mode) => {
            if send_launch_message(&sock, mode) {
                return Outcome::Exit(0);
            }
            exec_launcher(paths, mode);
            open_command = Some(if mode == "window" { "files".to_string() } else { mode.to_string() });
        }
        _ => {}
    }
    let arg = arg1.unwrap_or("");
    if arg == "show" {
        open_command = Some("show".to_string());
    }

    // `acquireDaemonLock` + the hand-over loop: a second launch delivers its
    // message to the daemon that holds the lock; a lock holder that never
    // answers is reported, never doubled.
    let lock_path = format!("{sock}.lock");
    if let Some(lock) = DaemonLock::try_acquire(&lock_path) {
        return Outcome::Daemon { mode: open_command, lock };
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let msg = if arg == "background" {
            "ping"
        } else if open_command.is_none() && arg != "setup" {
            // Explicit bare launch while already running: show & focus the window.
            "open"
        } else {
            arg
        };
        if send_launch_message(&sock, msg) {
            return Outcome::Exit(0);
        }
        let wait_until = Instant::now() + Duration::from_millis(250);
        while Instant::now() < wait_until {
            if let Some(lock) = DaemonLock::try_acquire(&lock_path) {
                return Outcome::Daemon { mode: open_command, lock };
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if Instant::now() >= deadline {
            crate::app::logging::ws_log(
                "another daemon holds the lock but does not answer — not starting a second one",
            );
            return Outcome::Exit(1);
        }
    }
}

/// `bansho pane-shot [ARGS]` (`-` reads the ANSI from stdin), sent to
/// the first of `socks` that answers.
fn pane_shot(socks: &[String], rest: &[String]) -> i32 {
    let mut words: Vec<String> = rest.to_vec();
    let mut tmp: Option<String> = None;
    match PaneShotArgs::parse(&words) {
        Ok(a) => {
            if a.file.as_deref() == Some("-") {
                if let Some(i) = words.iter().position(|w| w == "-") {
                    let path = std::env::temp_dir()
                        .join(format!("pane-shot-{}.ansi", std::process::id()))
                        .to_string_lossy()
                        .into_owned();
                    let mut input = Vec::new();
                    let _ = std::io::stdin().read_to_end(&mut input);
                    let _ = std::fs::write(&path, &input);
                    words[i] = path.clone();
                    tmp = Some(path);
                }
            }
        }
        Err(p) => {
            eprintln!("bansho pane-shot: {}", p.message);
            return 2;
        }
    }
    let msg = std::iter::once("pane-shot".to_string()).chain(words).collect::<Vec<_>>().join("\t");
    let reply = socks.iter().find_map(|s| send_request(s, &msg, Duration::from_secs(60)));
    if let Some(t) = tmp {
        let _ = std::fs::remove_file(t);
    }
    let Some(data) = reply else {
        return not_running();
    };
    let line = String::from_utf8_lossy(&data).trim().to_string();
    if line.is_empty() || line.starts_with("error: ") {
        let why = if line.is_empty() { "no answer" } else { &line[7..] };
        eprintln!("bansho pane-shot: {why}");
        return 1;
    }
    println!("{line}");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(words: &[&str]) -> Vec<String> {
        words.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    #[cfg(unix)]
    fn launch_and_request_against_a_live_socket() {
        use std::os::unix::net::UnixListener;
        let path = std::env::temp_dir().join(format!("ws-cli-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..2 {
                let (mut c, _) = listener.accept().unwrap();
                let mut buf = [0u8; 256];
                let n = c.read(&mut buf).unwrap();
                let line = String::from_utf8_lossy(&buf[..n]).to_string();
                if line.starts_with("reload") {
                    c.write_all(b"{\"ok\":true}\n").unwrap();
                }
                seen.push(line);
            }
            seen
        });
        let sock = path.to_string_lossy().into_owned();
        assert!(send_launch_message(&sock, "notes"));
        let reply = send_request(&sock, "reload", Duration::from_secs(5)).unwrap();
        assert_eq!(String::from_utf8_lossy(&reply), "{\"ok\":true}\n");
        assert_eq!(server.join().unwrap(), vec!["notes\n".to_string(), "reload\n".to_string()]);
        let _ = std::fs::remove_file(&path);
        assert!(!send_launch_message(&sock, "notes"), "no daemon: false");
    }

    #[test]
    #[cfg(unix)]
    fn bare_and_psn_launches_forward_open_while_background_forwards_ping() {
        use std::os::unix::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("ws-cli-reopen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("bansho");
        std::fs::write(&bin, "").unwrap();
        let paths = Paths::resolve_at(
            bin.to_str().unwrap(),
            None,
            Some(dir.to_str().unwrap()),
            Some("/Users/x"),
        );
        let sock = paths.notes_socket_path();
        let _lock = DaemonLock::try_acquire(format!("{sock}.lock")).unwrap();
        let listener = UnixListener::bind(&sock).unwrap();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..4 {
                let (mut c, _) = listener.accept().unwrap();
                let mut buf = [0u8; 256];
                let n = c.read(&mut buf).unwrap();
                seen.push(String::from_utf8_lossy(&buf[..n]).to_string());
            }
            seen
        });
        assert!(matches!(run(&v(&["bansho"]), &paths), Outcome::Exit(0)));
        assert!(matches!(run(&v(&["bansho", "-psn_0_12345"]), &paths), Outcome::Exit(0)));
        assert!(matches!(run(&v(&["bansho", "open"]), &paths), Outcome::Exit(0)));
        assert!(matches!(run(&v(&["bansho", "background"]), &paths), Outcome::Exit(0)));
        assert_eq!(
            server.join().unwrap(),
            vec!["open\n", "open\n", "open\n", "ping\n"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
