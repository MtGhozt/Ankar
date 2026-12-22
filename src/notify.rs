use crate::layout::SessionStatus;
use notify_rust::Notification;

/// Shared with `installer/ankar.nsi` (AppUserModelId registry key) and the startup call below.
pub const APP_ID: &str = "MtGhozt.Ankar";

/// Must run before any toast so Windows attributes it to Ankar, not the default host.
pub fn register_app_id() {
    #[cfg(windows)]
    {
        let id: Vec<u16> = APP_ID.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `id` is a NUL-terminated UTF-16 string valid for the call.
        unsafe {
            windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
        }
    }
}

#[cfg(windows)]
static HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Remembers the main window for taskbar flashing.
#[cfg(windows)]
pub fn set_window(window: &winit::window::Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(RawWindowHandle::Win32(h)) = window.window_handle().map(|h| h.as_raw()) {
        HWND.store(h.hwnd.get(), std::sync::atomic::Ordering::Relaxed);
    }
}

#[derive(Debug, PartialEq)]
pub enum Flash {
    Start,
    Stop,
}

/// Flash only for a toast while unfocused; stop once the window is focused again.
pub fn flash_decision(flashing: bool, focused: bool, toast_fired: bool) -> Option<Flash> {
    if focused {
        flashing.then_some(Flash::Stop)
    } else {
        toast_fired.then_some(Flash::Start)
    }
}

/// No-op without a window (headless tests, before startup).
pub fn flash_taskbar(flash: Flash) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FlashWindowEx, FLASHWINFO, FLASHW_ALL, FLASHW_STOP, FLASHW_TIMERNOFG,
        };
        let hwnd = HWND.load(std::sync::atomic::Ordering::Relaxed);
        if hwnd == 0 {
            return;
        }
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd: hwnd as windows_sys::Win32::Foundation::HWND,
            dwFlags: if flash == Flash::Start { FLASHW_ALL | FLASHW_TIMERNOFG } else { FLASHW_STOP },
            uCount: 3,
            dwTimeout: 0,
        };
        // SAFETY: `info` is a fully initialised FLASHWINFO for the main window.
        unsafe { FlashWindowEx(&info) };
    }
    #[cfg(not(windows))]
    let _ = flash;
}

pub fn session_status_changed(session_name: &str, status: SessionStatus, _window_focused: bool) {
    // Focus / active-tab gating lives in `status::agent_finish_notify` before this is called.
    let (summary, body) = match status {
        SessionStatus::Waiting => (
            "WAITING",
            format!("{session_name} finished working"),
        ),
        SessionStatus::Finished => (
            "EXITED",
            format!("{session_name} has exited"),
        ),
        SessionStatus::Idle | SessionStatus::Active => return,
    };
    // WinRT toasts can block for a while; never show them from the UI thread.
    std::thread::spawn(move || {
        let show = |app_id: Option<&str>| {
            let mut n = Notification::new();
            n.summary(summary).body(&body).appname("Ankar").timeout(5000);
            #[cfg(windows)]
            if let Some(id) = app_id {
                n.app_id(id);
            }
            #[cfg(not(windows))]
            let _ = app_id;
            n.show()
        };
        // Dev/portable runs without the installer's AUMID registration fall back to
        // notify-rust's default host (Windows labels that toast "Windows PowerShell").
        if show(Some(APP_ID)).is_err() {
            let _ = show(None);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{flash_decision, flash_taskbar, Flash};

    #[test]
    fn taskbar_flashes_for_unfocused_toasts_and_stops_on_focus() {
        assert_eq!(flash_decision(false, false, true), Some(Flash::Start));
        assert_eq!(flash_decision(false, false, false), None);
        assert_eq!(flash_decision(false, true, true), None, "focused: the user is already here");
        assert_eq!(flash_decision(true, true, false), Some(Flash::Stop));
        assert_eq!(flash_decision(true, false, false), None, "keep flashing while away");
        flash_taskbar(Flash::Start);
    }

    #[test]
    fn aumid_is_wired_everywhere() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let nsi = std::fs::read_to_string(root.join("installer/ankar.nsi")).unwrap();
        assert!(nsi.contains(super::APP_ID), "installer registers the same AUMID");
        let main = std::fs::read_to_string(root.join("src/main.rs")).unwrap();
        assert!(main.contains("notify::register_app_id()"), "startup sets the process AUMID");
    }
}
