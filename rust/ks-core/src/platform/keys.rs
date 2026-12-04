//! Synthesized Cmd+C / Cmd+V into the frontmost app (Hyper+E polish). Needs the Accessibility grant.

use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation};
use std::time::{Duration, Instant};

pub const KEY_C: u16 = 8;
pub const KEY_V: u16 = 9;

/// Wait (up to `max`) until no modifier is held, so Hyper's keys don't ride along on our Cmd+C.
pub fn wait_modifiers_released(max: Duration) {
    let held = CGEventFlags::MaskCommand | CGEventFlags::MaskControl | CGEventFlags::MaskAlternate | CGEventFlags::MaskShift;
    let end = Instant::now() + max;
    while Instant::now() < end && CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState).intersects(held) {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Press and release Cmd+`key` in whatever app has focus.
pub fn send_cmd(key: u16) {
    for down in [true, false] {
        let ev = CGEvent::new_keyboard_event(None, key, down);
        CGEvent::set_flags(ev.as_deref(), CGEventFlags::MaskCommand);
        CGEvent::post(CGEventTapLocation::HIDEventTap, ev.as_deref());
    }
}

/// The frontmost app's pid (-1 if none): Hyper+E pastes only into the app it copied from.
pub fn frontmost_pid() -> i32 {
    objc2_app_kit::NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|a| a.processIdentifier())
        .unwrap_or(-1)
}
