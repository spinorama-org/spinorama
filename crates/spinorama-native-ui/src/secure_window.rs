//! Screen-capture protection for licence-restricted measurements.
//!
//! Measurements with `public_api = false` in `meta.toml` are not
//! published on the web at all; token holders see them in this app.
//! While one is on screen the window is excluded from screenshots
//! and screen recording where the platform supports it:
//!
//! - macOS: `NSWindow.sharingType = .none`
//! - Windows: `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`
//! - Android: `WindowManager.LayoutParams.FLAG_SECURE`
//!   (vendored `gpui-android::set_window_secure`)
//!
//! iOS has no equivalent public API and Linux/Wayland/X11 compositors
//! offer no per-window opt-out, so those builds are a no-op; the
//! restriction there rests on the authenticated API alone.
//!
//! This is a deterrent, not DRM: it stops casual copies (OS
//! screenshots, recorder apps), not a camera pointed at the screen.

// Rust guideline compliant 2026-02-21

#[cfg(any(target_os = "macos", target_os = "windows"))]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[cfg(target_os = "ios")]
static IOS_CAPTURE_PROTECTOR: std::sync::OnceLock<Box<dyn Fn(bool) + Send + Sync>> =
    std::sync::OnceLock::new();

#[cfg(target_os = "ios")]
pub fn set_ios_capture_protector(handler: impl Fn(bool) + Send + Sync + 'static) {
    let _ = IOS_CAPTURE_PROTECTOR.set(Box::new(handler));
}

/// Applies or lifts capture protection for `window`. Callers invoke
/// this only when the desired state changes.
pub(crate) fn set_capture_protected(window: &mut gpui::Window, protected: bool) {
    #[cfg(target_os = "macos")]
    macos(window, protected);
    #[cfg(target_os = "windows")]
    windows(window, protected);
    #[cfg(target_os = "android")]
    {
        let _ = window;
        gpui_android::set_window_secure(protected);
    }
    #[cfg(target_os = "ios")]
    {
        let _ = window;
        if let Some(handler) = IOS_CAPTURE_PROTECTOR.get() {
            handler(protected);
        }
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "android",
        target_os = "ios"
    )))]
    {
        let _ = (window, protected);
    }
}

/// `NSWindowSharingType`: none excludes the window from screen
/// capture and sharing; read-only is the default.
#[cfg(target_os = "macos")]
fn macos(window: &mut gpui::Window, protected: bool) {
    use objc2::{msg_send, runtime::AnyObject};

    const SHARING_NONE: usize = 0;
    const SHARING_READ_ONLY: usize = 1;

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let sharing = if protected {
        SHARING_NONE
    } else {
        SHARING_READ_ONLY
    };
    // SAFETY: on the main thread (GPUI render), `ns_view` is a live
    // NSView owned by the window; `window` and `setSharingType:` are
    // the documented AppKit accessors with these signatures.
    unsafe {
        let ns_view = handle.ns_view.as_ptr().cast::<AnyObject>();
        if ns_view.is_null() {
            return;
        }
        let ns_window: *mut AnyObject = msg_send![&*ns_view, window];
        if ns_window.is_null() {
            return;
        }
        let _: () = msg_send![&*ns_window, setSharingType: sharing];
    }
}

#[cfg(target_os = "windows")]
fn windows(window: &mut gpui::Window, protected: bool) {
    use std::ffi::c_void;

    // WDA_NONE / WDA_EXCLUDEFROMCAPTURE (WinUser.h).
    const WDA_NONE: u32 = 0x0000_0000;
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowDisplayAffinity(hwnd: *mut c_void, affinity: u32) -> i32;
    }

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let affinity = if protected {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    // SAFETY: `hwnd` is the live top-level window of this process;
    // SetWindowDisplayAffinity only accepts our own windows.
    unsafe {
        SetWindowDisplayAffinity(handle.hwnd.get() as *mut c_void, affinity);
    }
}
