//! The macOS privacy grants bansho needs, in one place: how to tell whether
//! each is on, how to ask for it, the System Settings pane that holds it and a
//! plain-words hint for finding it by hand. The Permissions tool panel
//! (`views::tools`, `ToolKind::Permissions`) is the only UI on top of this, so
//! the quick agent and the main app get the same screen.

/// One privacy grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    /// Covers Desktop, Documents, Downloads, removable / network volumes and
    /// every other folder: the one that ends the per-folder prompts.
    FullDiskAccess,
    /// Hyper+X screenshots.
    ScreenRecording,
    /// Dock badge counts (the AX helper).
    Accessibility,
}

pub const ALL: [Permission; 3] =
    [Permission::FullDiskAccess, Permission::ScreenRecording, Permission::Accessibility];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Granted,
    Missing,
}

impl Permission {
    pub fn title(self) -> &'static str {
        match self {
            Permission::FullDiskAccess => "Full Disk Access",
            Permission::ScreenRecording => "Screen Recording",
            Permission::Accessibility => "Device Control and Data Access",
        }
    }

    /// What bansho uses it for.
    pub fn purpose(self) -> &'static str {
        match self {
            Permission::FullDiskAccess => {
                "opening any folder (Desktop, Documents, Downloads, other drives) without per-folder prompts"
            }
            Permission::ScreenRecording => "Hyper+X screenshots",
            Permission::Accessibility => "reading the number badges on Dock icons",
        }
    }

    /// The `x-apple.systempreferences:` URL of the pane that holds the grant.
    pub fn settings_url(self) -> &'static str {
        match self {
            Permission::FullDiskAccess => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"
            }
            Permission::ScreenRecording => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            }
            Permission::Accessibility => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
        }
    }

    /// Where to find it by hand, and what to do there.
    pub fn hint(self) -> &'static str {
        match self {
            Permission::FullDiskAccess => {
                "System Settings ▸ Privacy & Security ▸ Full Disk Access. If bansho is not in the\n    list press + (or drag the app in from the Finder window), then turn it ON.\n    macOS cannot prompt for this one. Quit and reopen bansho afterwards."
            }
            Permission::ScreenRecording => {
                "System Settings ▸ Privacy & Security ▸ Screen & System Audio Recording.\n    Turn bansho ON (the button also asks macOS to list it)."
            }
            Permission::Accessibility => {
                "System Settings ▸ Privacy & Security ▸ Device Control and Data Access\n    (older macOS calls this row \"Accessibility\"). Turn bansho ON (the button also asks macOS to list it)."
            }
        }
    }

    pub fn status(self) -> Status {
        let granted = match self {
            Permission::FullDiskAccess => full_disk_access(),
            Permission::ScreenRecording => screen_recording(),
            Permission::Accessibility => accessibility(),
        };
        if granted {
            Status::Granted
        } else {
            Status::Missing
        }
    }

    /// The one-click action: ask macOS where that can be done (Screen Recording
    /// and Accessibility only list the app after a request), then open the pane.
    pub fn open(self) -> bool {
        match self {
            Permission::FullDiskAccess => {}
            Permission::ScreenRecording => {
                if !screen_recording() {
                    request_screen_recording();
                }
            }
            Permission::Accessibility => {
                if !accessibility() {
                    request_accessibility();
                }
            }
        }
        crate::platform::open_url(self.settings_url())
    }
}

/// Full Disk Access has no query API. The TCC database is readable only with
/// it, so a successful open is the probe (EPERM = off).
pub fn full_disk_access() -> bool {
    #[cfg(target_os = "macos")]
    {
        std::fs::File::open("/Library/Application Support/com.apple.TCC/TCC.db").is_ok()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

pub fn screen_recording() -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::views::screenshot::screen_capture_permitted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

fn request_screen_recording() {
    #[cfg(target_os = "macos")]
    {
        crate::views::screenshot::request_screen_capture_access();
    }
}

#[cfg(target_os = "macos")]
mod ax {
    use std::ffi::c_void;
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        pub fn AXIsProcessTrusted() -> bool;
        pub fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
        pub static kAXTrustedCheckOptionPrompt: *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        pub static kCFBooleanTrue: *const c_void;
        pub static kCFTypeDictionaryKeyCallBacks: u8;
        pub static kCFTypeDictionaryValueCallBacks: u8;
        pub fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            count: isize,
            key_callbacks: *const u8,
            value_callbacks: *const u8,
        ) -> *const c_void;
        pub fn CFRelease(cf: *const c_void);
    }
}

pub fn accessibility() -> bool {
    #[cfg(target_os = "macos")]
    {
        unsafe { ax::AXIsProcessTrusted() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// `AXIsProcessTrustedWithOptions({prompt: true})`: makes macOS list the app
/// under Accessibility (and show its own dialog).
pub fn request_accessibility() {
    #[cfg(target_os = "macos")]
    unsafe {
        let keys = [ax::kAXTrustedCheckOptionPrompt];
        let values = [ax::kCFBooleanTrue];
        let dict = ax::CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &ax::kCFTypeDictionaryKeyCallBacks,
            &ax::kCFTypeDictionaryValueCallBacks,
        );
        ax::AXIsProcessTrustedWithOptions(dict);
        if !dict.is_null() {
            ax::CFRelease(dict);
        }
    }
}

/// The panel's text (ANSI colors: green = on, red = off), one block per grant.
pub fn report() -> String {
    let mut out = String::new();
    for p in ALL {
        let (mark, color) = match p.status() {
            Status::Granted => ("✓ ON ", "\u{1b}[32m"),
            Status::Missing => ("✗ OFF", "\u{1b}[31m"),
        };
        out.push_str(&format!(
            "{color}{mark}\u{1b}[0m  \u{1b}[1m{}\u{1b}[0m — used for {}\n",
            p.title(),
            p.purpose()
        ));
        if p.status() == Status::Missing {
            out.push_str(&format!("    Where: {}\n", p.hint()));
        }
        out.push('\n');
    }
    out.push_str(
        "Click a button above to open that pane. The list refreshes by itself when you come back.\n\
         \"Reveal app\" shows bansho.app in Finder so you can drag it into a list.\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_permission_has_a_pane_and_a_hint() {
        for p in ALL {
            assert!(p.settings_url().starts_with("x-apple.systempreferences:"));
            assert!(!p.hint().is_empty() && !p.title().is_empty());
        }
    }

    #[test]
    fn report_names_every_permission() {
        let r = report();
        for p in ALL {
            assert!(r.contains(p.title()), "{r}");
        }
    }
}
