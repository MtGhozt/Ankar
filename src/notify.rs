use crate::layout::SessionStatus;
use notify_rust::Notification;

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
    // TODO(ankar): app_id propio requiere registrar un AUMID (HKCU\Software\Classes\AppUserModelId\MtGhozt.Ankar o un acceso directo con AppUserModelID). Sin eso Windows muestra "Windows PowerShell".
    // WinRT toasts can block for a while; never show them from the UI thread.
    std::thread::spawn(move || {
        let _ = Notification::new()
            .summary(summary)
            .body(&body)
            .appname("Ankar")
            .timeout(5000)
            .show();
    });
}
