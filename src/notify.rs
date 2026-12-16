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
    #[test]
    fn aumid_is_wired_everywhere() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let nsi = std::fs::read_to_string(root.join("installer/ankar.nsi")).unwrap();
        assert!(nsi.contains(super::APP_ID), "installer registers the same AUMID");
        let main = std::fs::read_to_string(root.join("src/main.rs")).unwrap();
        assert!(main.contains("notify::register_app_id()"), "startup sets the process AUMID");
    }
}
