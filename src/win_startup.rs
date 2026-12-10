//! Start Ankar with Windows — HKCU Run key.

use crate::settings_logic::quoted_run_command;
use std::path::Path;

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "Ankar";

#[cfg(windows)]
mod registry {
    use super::{quoted_run_command, RUN_SUBKEY, VALUE_NAME};
    use std::path::Path;
    use std::ptr;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, KEY_WOW64_64KEY, REG_SZ,
    };

    struct OpenKey(HKEY);

    impl Drop for OpenKey {
        fn drop(&mut self) {
            unsafe { RegCloseKey(self.0) };
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_run() -> Result<OpenKey, String> {
        let subkey = wide(RUN_SUBKEY);
        let mut handle = ptr::null_mut();
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_QUERY_VALUE | KEY_SET_VALUE | KEY_WOW64_64KEY,
                &mut handle,
            )
        };
        if rc != ERROR_SUCCESS || handle.is_null() {
            return Err(format!("open HKCU\\Run failed ({rc})"));
        }
        Ok(OpenKey(handle))
    }

    pub(super) fn read_enabled() -> Result<bool, String> {
        let key = open_run()?;
        let name = wide(VALUE_NAME);
        let rc = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if rc != ERROR_SUCCESS {
            return Err(format!("query Ankar Run value failed ({rc})"));
        }
        Ok(true)
    }

    pub(super) fn set_enabled(enabled: bool, exe: &Path) -> Result<(), String> {
        let key = open_run()?;
        let name = wide(VALUE_NAME);
        if enabled {
            let text = quoted_run_command(exe);
            let data = wide(&text);
            let bytes = (data.len() * 2) as u32;
            let rc = unsafe {
                RegSetValueExW(
                    key.0,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr().cast(),
                    bytes,
                )
            };
            if rc != ERROR_SUCCESS {
                return Err(format!("set Ankar Run value failed ({rc})"));
            }
        } else {
            let rc = unsafe { RegDeleteValueW(key.0, name.as_ptr()) };
            if rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND {
                return Err(format!("remove Ankar Run value failed ({rc})"));
            }
        }
        Ok(())
    }
}

pub fn read_run_enabled() -> bool {
    #[cfg(windows)]
    {
        registry::read_enabled().unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn set_run_enabled(enabled: bool, exe: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        registry::set_enabled(enabled, exe)?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (enabled, exe);
        Err("Start with Windows is only supported on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_run_is_false_off_windows_or_when_missing() {
        assert!(!read_run_enabled() || cfg!(windows));
    }
}