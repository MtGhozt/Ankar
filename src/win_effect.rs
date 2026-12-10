//! Windows DWM backdrop and layered-window opacity from Settings → Appearance.

use crate::config::{Config, WindowBackdrop};

#[cfg(windows)]
pub fn apply(window: &winit::window::Window, config: &Config) {
    use winit::platform::windows::{BackdropType, WindowExtWindows};

    let backdrop = match config.window_backdrop {
        WindowBackdrop::None => BackdropType::None,
        WindowBackdrop::Mica => BackdropType::MainWindow,
        WindowBackdrop::Acrylic => BackdropType::TransientWindow,
    };
    window.set_system_backdrop(backdrop);
    set_layered_opacity(window, config.window_opacity);
}

#[cfg(windows)]
fn set_layered_opacity(window: &winit::window::Window, pct: f32) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA,
        WS_EX_LAYERED,
    };

    let handle = match window.window_handle() {
        Ok(h) => h,
        Err(e) => {
            log::warn!("window opacity: no HWND ({e})");
            return;
        }
    };
    let hwnd = match handle.as_raw() {
        RawWindowHandle::Win32(h) => h.hwnd.get() as windows_sys::Win32::Foundation::HWND,
        _ => return,
    };

    let pct = Config::clamp_window_opacity(pct);
    unsafe {
        if pct >= 100.0 {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if style & WS_EX_LAYERED as isize != 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !(WS_EX_LAYERED as isize));
            }
            return;
        }
        let alpha = ((pct / 100.0) * 255.0).round() as u8;
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if style & WS_EX_LAYERED as isize == 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED as isize);
        }
        if SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA) == 0 {
            log::warn!("SetLayeredWindowAttributes failed");
        }
    }
}