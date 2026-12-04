//! `wsLog` (bansho.swift) — the app's own log sink.
//!
//! The Swift original teed every log line to stderr AND a file
//! (`appendToFile(debugLogPath, …)`, `debugLogPath = "/tmp/ws-debug.log"`).
//! The Rust port kept only the in-memory `Vec` and stderr, so `controller.log`
//! and the daemon's `eprintln!` never reached disk. This restores the file half
//! and lands it in the date-based log dir: `logs/YYYY_MM_DD/daemon.log`
//! (`WS_LOG_DIR` aware), the same place pylib/log_hub.py writes.
//!
//! Behaviour, matching Swift: every line goes to stderr *and* the file. stderr
//! is still what `log stream --predicate 'process == "bansho"'` shows.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

/// (day bucket, open file — `None` when it could not be opened). Opening
/// lazily and only on a day change keeps the hot path free of `date`
/// subprocesses while still rolling at midnight; a failed open is not retried
/// until the next day, so it never costs a fork per line.
static SINK: OnceLock<Mutex<Option<(u64, Option<File>)>>> = OnceLock::new();

fn day_bucket() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86400)
        .unwrap_or(0)
}

/// Append `line` to the date-based daemon log (best effort; a failure is
/// silent — logging must never take the app down, same as Swift's `try?`).
fn append_to_file(line: &str) {
    let cell = SINK.get_or_init(|| Mutex::new(None));
    let mut guard = match cell.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    let bucket = day_bucket();
    if guard.as_ref().map(|(b, _)| *b) != Some(bucket) {
        let path = crate::app::paths::Paths::from_env().log_path("daemon");
        // Nothing else is guaranteed to have made today's folder (the quick
        // agent can be the first writer of the day).
        if let Some(dir) = std::path::Path::new(&path).parent() {
            let _ = std::fs::create_dir_all(dir);
            if let Some(root) = dir.parent() {
                prune_old_days(root);
            }
        }
        let file = OpenOptions::new().create(true).append(true).open(&path).ok();
        *guard = Some((bucket, file));
    }
    if let Some((_, Some(file))) = guard.as_mut() {
        let _ = writeln!(file, "{line}");
    }
}

/// Keep 7 days of logs (~/.dotfiles/CONVENTIONS.md): remove `YYYY_MM_DD` folders under the logs
/// root last touched before that. Runs on a day change only; skipped for a flat `WS_LOG_DIR`.
fn prune_old_days(root: &std::path::Path) {
    if std::env::var("WS_LOG_DIR").is_ok_and(|d| !d.is_empty()) {
        return;
    }
    let Some(cutoff) = std::time::SystemTime::now().checked_sub(std::time::Duration::from_secs(7 * 86400)) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for e in entries.flatten() {
        let name = e.file_name();
        let b = name.as_encoded_bytes();
        let is_day = b.len() == 10 && b[4] == b'_' && b[7] == b'_' && b.iter().filter(|c| c.is_ascii_digit()).count() == 8;
        let old = e.metadata().is_ok_and(|m| m.is_dir() && m.modified().is_ok_and(|t| t < cutoff));
        if is_day && old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// `wsLog(_:)`: write to stderr (`ws: msg`) and to `logs/YYYY_MM_DD/daemon.log` as
/// `2026-12-03T21:14:02 INFO daemon: msg` (~/.dotfiles/CONVENTIONS.md).
pub fn ws_log(msg: &str) {
    eprintln!("ws: {msg}");
    let stamp = local_stamp();
    for line in msg.lines() {
        append_to_file(&format!("{stamp} INFO daemon: {line}"));
    }
}

/// Local time as `YYYY-MM-DDTHH:MM:SS` (libc, no `date` fork).
fn local_stamp() -> String {
    let mut t: libc::time_t = 0;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::time(&mut t);
        if libc::localtime_r(&t, &mut tm).is_null() {
            return "0000-00-00T00:00:00".to_string();
        }
    }
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// The last socket request's receive time (`hotkey: … recv->shown` latency).
static LAST_RECV: Mutex<Option<(std::time::Instant, String)>> = Mutex::new(None);

/// Stamp a socket request as just received (called from `socket.rs`).
pub fn note_recv(msg: &str) {
    if let Ok(mut g) = LAST_RECV.lock() {
        *g = Some((std::time::Instant::now(), msg.split('\t').next().unwrap_or("").to_string()));
    }
}

/// Take the pending receive stamp if it is fresh (< 2 s) and, when `verb`
/// is given, belongs to that request verb. Returns (verb, elapsed ms).
pub fn take_recv_ms(verb: Option<&str>) -> Option<(String, u128)> {
    let mut g = LAST_RECV.lock().ok()?;
    let (at, msg) = g.as_ref()?.clone();
    if at.elapsed().as_secs_f64() >= 2.0 || verb.is_some_and(|v| v != msg) {
        return None;
    }
    *g = None;
    Some((msg, at.elapsed().as_millis()))
}

/// Log `hotkey: <msg> recv->shown <N>ms` for the request that opened a panel.
pub fn log_hotkey_shown(verb: Option<&str>) {
    if let Some((msg, ms)) = take_recv_ms(verb) {
        ws_log(&format!("hotkey: {msg} recv->shown {ms}ms"));
    }
}

/// Send panics to `daemon.log` too. The app is launched by LaunchServices, so
/// its stderr goes nowhere: without this a panic on the main thread quits the
/// app (exit 101, no crash report) and leaves no trace of where it happened.
/// The default hook still runs afterwards, so stderr output is unchanged.
pub fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("<unnamed>");
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let bt = std::backtrace::Backtrace::force_capture();
        append_to_file(&format!(
            "{} ERROR daemon: PANIC (unix time {secs}, pid {}, thread '{name}'): {info}\n{bt}",
            local_stamp(),
            std::process::id()
        ));
        default_hook(info);
    }));
}

/// Active gate for the main-thread stall watchdog: when the app has no visible
/// UI, the watchdog parks on this `Condvar` (0 wakeups/sec) so macOS App Nap
/// and deep CPU idle work normally.
#[cfg(target_os = "macos")]
static WATCHDOG_GATE: OnceLock<(Mutex<bool>, std::sync::Condvar)> = OnceLock::new();

/// Pause (`false`) or resume (`true`) the main-thread stall watchdog.
#[cfg(target_os = "macos")]
pub fn set_watchdog_active(active: bool) {
    let (mu, cv) = WATCHDOG_GATE.get_or_init(|| (Mutex::new(true), std::sync::Condvar::new()));
    let mut g = match mu.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if *g != active {
        *g = active;
        if active {
            cv.notify_all();
        }
    }
}

/// Main-thread stall watchdog (macOS). While UI is active, every 500ms a
/// background thread asks the main queue to bump a counter; if the main thread
/// has not answered for 1s it logs "MAIN THREAD STALLED", runs `/usr/bin/sample`
/// on ourselves into `logs/YYYY_MM_DD/stall-<unix>.txt` (shows exactly what the
/// main thread is blocked on), and logs when it recovers and how long it was
/// stuck. When all windows/panels are hidden, the thread parks completely.
#[cfg(target_os = "macos")]
pub fn start_main_thread_watchdog() {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    let acked = Arc::new(AtomicU64::new(0));
    let a2 = acked.clone();
    let _ = std::thread::Builder::new().name("main-watchdog".into()).spawn(move || {
        let (mu, cv) = WATCHDOG_GATE.get_or_init(|| (Mutex::new(true), std::sync::Condvar::new()));
        let mut seq = 0u64;
        let mut stalled_since: Option<Instant> = None;
        loop {
            {
                let mut active = match mu.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                while !*active {
                    stalled_since = None;
                    active = match cv.wait(active) {
                        Ok(g) => g,
                        Err(p) => p.into_inner(),
                    };
                }
            }
            seq += 1;
            let sent = Instant::now();
            let ack = a2.clone();
            let s = seq;
            dispatch2::DispatchQueue::main().exec_async(move || ack.store(s, Ordering::SeqCst));
            std::thread::sleep(Duration::from_millis(500));
            if a2.load(Ordering::SeqCst) >= seq {
                if let Some(t0) = stalled_since.take() {
                    ws_log(&format!("main thread recovered after {:.1}s stall", t0.elapsed().as_secs_f64()));
                }
                continue;
            }
            // Not answered within 500ms: give it a second, then report.
            std::thread::sleep(Duration::from_millis(500));
            if a2.load(Ordering::SeqCst) >= seq {
                continue;
            }
            let t0 = *stalled_since.get_or_insert(sent);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let pid = std::process::id();
            let out = crate::app::paths::Paths::from_env().log_path(&format!("stall-{stamp}")).replace(".log", ".txt");
            ws_log(&format!(
                "MAIN THREAD STALLED {:.1}s (menu-bar clicks/UI frozen) — sampling to {out}",
                t0.elapsed().as_secs_f64()
            ));
            let _ = std::process::Command::new("/usr/bin/sample")
                .args([&pid.to_string(), "2", "-file", &out])
                .output();
            // Wait for recovery without re-sampling every second.
            while a2.load(Ordering::SeqCst) < seq {
                std::thread::sleep(Duration::from_millis(250));
                if t0.elapsed() > Duration::from_secs(600) {
                    break;
                }
            }
            if let Some(t0) = stalled_since.take() {
                ws_log(&format!("main thread recovered after {:.1}s stall", t0.elapsed().as_secs_f64()));
            }
        }
    });
}

/// Unix time in seconds (fractional).
pub fn now_secs_f64() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Unix time in whole seconds.
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_old_days_removes_only_old_day_folders() {
        let root = std::env::temp_dir().join(format!("ks-log-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["2020_01_01", "2099_12_31", "notes"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 86400);
        for d in ["2020_01_01", "notes"] {
            std::fs::File::open(root.join(d)).unwrap().set_modified(old).unwrap();
        }
        prune_old_days(&root);
        assert!(!root.join("2020_01_01").exists(), "old day folder removed");
        assert!(root.join("2099_12_31").exists(), "recent day folder kept");
        assert!(root.join("notes").exists(), "non-day folder kept");
        let _ = std::fs::remove_dir_all(&root);
    }
}
