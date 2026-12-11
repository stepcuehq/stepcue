//! Keeping the prompter window out of screen capture, and reporting whether that worked.
//!
//! On Windows 10 2004 (build 19041) and later, `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`
//! removes the window from captures made through the desktop compositor: OBS Display Capture,
//! Zoom, Teams and most recorders. On older builds Windows falls back to `WDA_MONITOR`, which shows
//! a black box instead, so we never claim the window is hidden there.

use serde::Serialize;
use tauri::WebviewWindow;

#[derive(Debug, Clone, Default, Serialize)]
pub struct CaptureStatus {
    /// True when the window is confirmed excluded from capture.
    pub hidden: bool,
    /// Raw display affinity read back from Windows (0x11 = excluded from capture).
    pub affinity: u32,
    pub os_build: u32,
    pub message: String,
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    pub const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;
    pub const FIRST_SUPPORTED_BUILD: u32 = 19041;

    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        csd: [u16; 128],
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetWindowDisplayAffinity(hwnd: *mut c_void, affinity: *mut u32) -> i32;
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }

    pub fn affinity(hwnd: *mut c_void) -> Option<u32> {
        let mut a = 0u32;
        // SAFETY: hwnd comes from a live Tauri window; `a` is a valid out-pointer.
        (unsafe { GetWindowDisplayAffinity(hwnd, &mut a) } != 0).then_some(a)
    }

    pub fn os_build() -> u32 {
        let mut info = OsVersionInfoW { size: std::mem::size_of::<OsVersionInfoW>() as u32, major: 0, minor: 0, build: 0, platform: 0, csd: [0; 128] };
        // SAFETY: `info` is a correctly sized OSVERSIONINFOW with its size field set.
        if unsafe { RtlGetVersion(&mut info) } == 0 { info.build } else { 0 }
    }
}

/// Turns capture exclusion on or off and reads back what Windows actually applied.
///
/// Setting the environment variable `STEPCUE_ALLOW_CAPTURE=1` keeps the window capturable, for
/// screenshots of StepCue itself (README images, bug reports). The UI then shows a red badge.
pub fn protect(window: &WebviewWindow, on: bool) -> CaptureStatus {
    let on = on && std::env::var_os("STEPCUE_ALLOW_CAPTURE").is_none();
    let set = window.set_content_protected(on);
    status(window, set.err().map(|e| e.to_string()))
}

#[cfg(windows)]
fn status(window: &WebviewWindow, set_error: Option<String>) -> CaptureStatus {
    let os_build = win::os_build();
    let affinity = window.hwnd().ok().and_then(|h| win::affinity(h.0));
    let hidden = affinity == Some(win::WDA_EXCLUDEFROMCAPTURE);
    let message = if let Some(e) = set_error {
        format!("Could not hide the window from capture: {e}")
    } else if os_build != 0 && os_build < win::FIRST_SUPPORTED_BUILD {
        format!("Windows build {os_build} is older than 19041 (version 2004): recorders will show a black box, not hide the prompter")
    } else if affinity.is_none() {
        "Could not read the window's capture setting".into()
    } else if hidden {
        "Hidden from screen capture".into()
    } else {
        "Visible to screen capture".into()
    };
    CaptureStatus { hidden, affinity: affinity.unwrap_or(0), os_build, message }
}

#[cfg(not(windows))]
fn status(_window: &WebviewWindow, set_error: Option<String>) -> CaptureStatus {
    let message = match set_error {
        Some(e) => format!("Could not hide the window from capture: {e}"),
        None if cfg!(target_os = "macos") => {
            "Best effort on macOS: recorders built on ScreenCaptureKit (macOS 15.4+) can still capture the prompter. Run the self-test.".into()
        }
        None => "This platform has no way to hide windows from capture".into(),
    };
    CaptureStatus { hidden: false, affinity: 0, os_build: 0, message }
}
