//! User PATH edits for the installer. Hidden CLI (`--path-add` / `--path-remove`).
//! List logic never expands `%VARS%` and never reorders entries.

/// Non-empty segments, original spelling and order.
fn entries(value: &str) -> Vec<&str> {
    value.split(';').filter(|entry| !entry.is_empty()).collect()
}

/// Case-insensitive, one or more trailing `\` ignored.
fn same_dir(a: &str, b: &str) -> bool {
    a.trim_end_matches('\\')
        .eq_ignore_ascii_case(b.trim_end_matches('\\'))
}

/// `Ok(None)` means `dir` is already present and nothing should be written.
pub(crate) fn add_dir(original: &str, dir: &str) -> Result<Option<String>, &'static str> {
    if dir.is_empty() || dir.contains(';') {
        return Err("directory must be one PATH entry");
    }
    let orig = entries(original);
    if orig.iter().any(|entry| same_dir(entry, dir)) {
        return Ok(None);
    }
    let mut parts = Vec::with_capacity(orig.len() + 1);
    parts.extend(orig);
    parts.push(dir);
    let new = parts.join(";");
    ensure_add(original, &new, dir)?;
    Ok(Some(new))
}

/// `Ok(None)` means `dir` is absent and nothing should be written.
pub(crate) fn remove_dir(original: &str, dir: &str) -> Result<Option<String>, &'static str> {
    if dir.is_empty() || dir.contains(';') {
        return Err("directory must be one PATH entry");
    }
    let orig = entries(original);
    if !orig.iter().any(|entry| same_dir(entry, dir)) {
        return Ok(None);
    }
    let kept: Vec<&str> = orig
        .into_iter()
        .filter(|entry| !same_dir(entry, dir))
        .collect();
    let new = kept.join(";");
    ensure_remove(original, &new, dir)?;
    Ok(Some(new))
}

/// New value must keep every original entry, in order, plus exactly `dir`.
fn ensure_add(original: &str, new: &str, dir: &str) -> Result<(), &'static str> {
    let orig = entries(original);
    let neu = entries(new);
    let mut used = vec![false; neu.len()];
    let mut at = 0;
    for entry in &orig {
        let Some(pos) = neu[at..].iter().position(|item| *item == *entry) else {
            return Err("refusing to write PATH: an existing entry would be lost");
        };
        let abs = at + pos;
        used[abs] = true;
        at = abs + 1;
    }
    let extras: Vec<&str> = neu
        .iter()
        .enumerate()
        .filter(|(index, _)| !used[*index])
        .map(|(_, item)| *item)
        .collect();
    if extras.len() != 1 || extras[0] != dir {
        return Err("refusing to write PATH: add would change more than one entry");
    }
    Ok(())
}

fn ensure_remove(original: &str, new: &str, dir: &str) -> Result<(), &'static str> {
    let orig = entries(original);
    let neu = entries(new);
    let removed = orig.iter().filter(|entry| same_dir(entry, dir)).count();
    let mut at = 0;
    for entry in &orig {
        if same_dir(entry, dir) {
            continue;
        }
        let Some(pos) = neu[at..].iter().position(|item| *item == *entry) else {
            return Err("refusing to write PATH: an existing entry would be lost");
        };
        at += pos + 1;
    }
    if neu.iter().any(|entry| same_dir(entry, dir)) || neu.len() + removed != orig.len() {
        return Err("refusing to write PATH: remove would change more than the directory");
    }
    Ok(())
}

pub fn add_user_path(dir: &str) -> Result<(), String> {
    edit_user_path(dir, true)
}

pub fn remove_user_path(dir: &str) -> Result<(), String> {
    edit_user_path(dir, false)
}

#[cfg(windows)]
fn edit_user_path(dir: &str, add: bool) -> Result<(), String> {
    let key = open_user_env()?;
    let (kind, original) = read_user_path(key.0)?;
    let edited = if add {
        add_dir(&original, dir)
    } else {
        remove_dir(&original, dir)
    };
    let Some(new_value) = edited.map_err(str::to_string)? else {
        return Ok(());
    };
    write_user_path(key.0, kind, &new_value)?;
    broadcast_environment();
    Ok(())
}

#[cfg(not(windows))]
fn edit_user_path(_dir: &str, _add: bool) -> Result<(), String> {
    Err("PATH editing is only available on Windows".into())
}

#[cfg(windows)]
mod registry {
    use std::ptr;
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, LPARAM,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_QUERY_VALUE, KEY_SET_VALUE, KEY_WOW64_64KEY, REG_EXPAND_SZ, REG_SZ,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };

    // shortcut: refuse a single value over 1 MiB, raise if a real user PATH exceeds that.
    const MAX_VALUE_BYTES: u32 = 1024 * 1024;

    pub(super) struct OpenKey(pub HKEY);

    impl Drop for OpenKey {
        fn drop(&mut self) {
            unsafe { RegCloseKey(self.0) };
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub(super) fn open_user_env() -> Result<OpenKey, String> {
        let subkey = wide("Environment");
        let mut handle = ptr::null_mut();
        // SAFETY: `subkey` is null-terminated; `handle` is written only on success.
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
            return Err(format!("open HKCU\\Environment failed ({rc})"));
        }
        Ok(OpenKey(handle))
    }

    pub(super) fn read_user_path(key: HKEY) -> Result<(u32, String), String> {
        match query_string(key)? {
            None => Ok((REG_EXPAND_SZ, String::new())),
            Some(found) => Ok(found),
        }
    }

    fn query_string(key: HKEY) -> Result<Option<(u32, String)>, String> {
        let name = wide("Path");
        let mut kind = 0u32;
        let mut bytes = 0u32;
        // SAFETY: size query; null data pointer asks for the byte length only.
        let rc = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                ptr::null_mut(),
                &mut bytes,
            )
        };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if rc != ERROR_SUCCESS && rc != ERROR_MORE_DATA {
            return Err(format!("read Path failed ({rc})"));
        }
        if bytes > MAX_VALUE_BYTES {
            return Err(format!("Path value is {bytes} bytes; refusing to read it"));
        }
        let mut guard = 0u8;
        loop {
            let mut buf = vec![0u8; bytes as usize];
            let mut got = bytes;
            // SAFETY: `buf` covers `got` bytes; `name` is null-terminated.
            let rc = unsafe {
                RegQueryValueExW(
                    key,
                    name.as_ptr(),
                    ptr::null(),
                    &mut kind,
                    buf.as_mut_ptr(),
                    &mut got,
                )
            };
            if rc == ERROR_MORE_DATA {
                if got > MAX_VALUE_BYTES {
                    return Err(format!("Path value is {got} bytes; refusing to read it"));
                }
                bytes = got.max(bytes.saturating_add(2));
                guard += 1;
                if guard > 8 {
                    return Err("Path value size kept changing".into());
                }
                continue;
            }
            if rc == ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            if rc != ERROR_SUCCESS {
                return Err(format!("read Path failed ({rc})"));
            }
            if kind != REG_SZ && kind != REG_EXPAND_SZ {
                return Err(format!("Path type {kind} is not a string; not writing"));
            }
            let (chunks, rest) = buf[..got as usize].as_chunks::<2>();
            if !rest.is_empty() {
                return Err("Path value is not UTF-16; not writing".into());
            }
            let mut units: Vec<u16> = chunks.iter().copied().map(u16::from_le_bytes).collect();
            if let Some(end) = units.iter().position(|&unit| unit == 0) {
                units.truncate(end);
            }
            let text = String::from_utf16(&units)
                .map_err(|_| "Path is not valid Unicode; not writing".to_string())?;
            return Ok(Some((kind, text)));
        }
    }

    pub(super) fn write_user_path(key: HKEY, kind: u32, text: &str) -> Result<(), String> {
        let units = wide(text);
        let bytes = u32::try_from(units.len().saturating_mul(2)).unwrap_or(u32::MAX);
        if bytes > MAX_VALUE_BYTES {
            return Err("refusing to write a PATH larger than 1 MiB".into());
        }
        let name = wide("Path");
        // SAFETY: `units` is null-terminated UTF-16 and `bytes` includes that NUL.
        let rc = unsafe {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                kind,
                units.as_ptr().cast(),
                bytes,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(format!("write Path failed ({rc})"));
        }
        Ok(())
    }

    /// Other apps pick up the new user PATH. A hung window must not undo the write.
    pub(super) fn broadcast_environment() {
        let name = wide("Environment");
        let mut result = 0usize;
        let _ = unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                name.as_ptr() as LPARAM,
                SMTO_ABORTIFHUNG,
                5_000,
                &mut result,
            )
        };
    }
}

#[cfg(windows)]
use registry::{broadcast_environment, open_user_env, read_user_path, write_user_path};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_path_stays_intact_when_adding() {
        let stem = format!(r"C:\dir\{}", "n".repeat(80));
        let parts: Vec<String> = (0..60).map(|i| format!("{stem}{i}")).collect();
        let original = parts.join(";");
        assert!(original.len() > 4000, "{}", original.len());
        let new = add_dir(&original, r"D:\Ankar").unwrap().unwrap();
        assert_eq!(new, format!("{original};D:\\Ankar"));
        for part in &parts {
            assert!(new.contains(part), "{part}");
        }
    }

    #[test]
    fn add_skips_a_dir_that_is_already_present() {
        assert_eq!(add_dir(r"C:\Windows;C:\Ankar", r"C:\Ankar").unwrap(), None);
        assert_eq!(add_dir(r"C:\Ankar\", r"c:\ankar").unwrap(), None);
        assert_eq!(add_dir(r"c:\ankar", r"C:\Ankar\").unwrap(), None);
    }

    #[test]
    fn remove_drops_only_the_target() {
        let new = remove_dir(r"C:\A;C:\Ankar\;C:\Ankar\bin;C:\B", r"c:\ankar")
            .unwrap()
            .unwrap();
        assert_eq!(new, r"C:\A;C:\Ankar\bin;C:\B");
    }

    #[test]
    fn percent_vars_are_not_expanded() {
        let original = r"%USERPROFILE%\bin;C:\Windows";
        let added = add_dir(original, r"C:\Ankar").unwrap().unwrap();
        assert_eq!(added, r"%USERPROFILE%\bin;C:\Windows;C:\Ankar");
        assert!(!added.contains("Users"));
        let removed = remove_dir(&added, r"C:\Ankar").unwrap().unwrap();
        assert_eq!(removed, original);
    }

    #[test]
    fn empty_segments_are_dropped() {
        let new = add_dir(r";C:\A;;C:\B;", r"C:\C").unwrap().unwrap();
        assert_eq!(new, r"C:\A;C:\B;C:\C");
    }

    #[test]
    fn add_refuses_to_drop_existing_entries() {
        let original = r"C:\keep;%USERPROFILE%\bin";
        assert!(ensure_add(original, r"C:\Ankar", r"C:\Ankar").is_err());
        let new = add_dir(original, r"C:\Ankar").unwrap().unwrap();
        assert_eq!(new, r"C:\keep;%USERPROFILE%\bin;C:\Ankar");
        assert!(ensure_add(original, &new, r"C:\Ankar").is_ok());
    }
}
