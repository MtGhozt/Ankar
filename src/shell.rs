use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellKind {
    PowerShell,
    Cmd,
    GitBash,
    Wsl { distro: Option<String> },
}

impl ShellKind {
    /// PowerShell single-quoted literal, including the surrounding `'`.
    pub fn quote_powershell_literal(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('\'');
        for ch in s.chars() {
            if ch == '\'' {
                out.push_str("''");
            } else {
                out.push(ch);
            }
        }
        out.push('\'');
        out
    }

    /// cmd.exe literal for one `cd` argument. `%` expands even inside quotes, so each
    /// percent is caret-escaped outside the quotes (`"a"^%"b"`).
    pub fn quote_cmd_literal(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        let mut buf = String::new();
        let flush = |out: &mut String, buf: &mut String| {
            if buf.is_empty() {
                return;
            }
            out.push('"');
            for ch in buf.chars() {
                if ch == '"' {
                    out.push_str("\"\"");
                } else {
                    out.push(ch);
                }
            }
            out.push('"');
            buf.clear();
        };
        for ch in s.chars() {
            if ch == '%' {
                flush(&mut out, &mut buf);
                out.push_str("^%");
            } else {
                buf.push(ch);
            }
        }
        flush(&mut out, &mut buf);
        if out.is_empty() {
            out.push_str("\"\"");
        }
        out
    }

    /// bash single-quoted literal, including the surrounding `'`.
    pub fn quote_bash_literal(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('\'');
        for ch in s.chars() {
            if ch == '\'' {
                out.push_str("'\\''");
            } else {
                out.push(ch);
            }
        }
        out.push('\'');
        out
    }
}

#[derive(Clone, Debug)]
pub struct ShellProfile {
    pub id: String,
    pub name: String,
    pub kind: ShellKind,
    pub program: String,
    pub args: Vec<String>,
}

/// One argv after `-Command`. No embedded `"` or newline, so Windows argv quoting and
/// Windows PowerShell 5.1's quote strip leave `$` and the OSC bytes intact.
const POWERSHELL_CWD_HOOK: &str = "$global:__ankarPrompt=$function:prompt; function global:prompt { $text = if ($global:__ankarPrompt) { & $global:__ankarPrompt }; $loc = $executionContext.SessionState.Path.CurrentLocation; if ($loc.Provider.Name -eq 'FileSystem') { $p = $loc.ProviderPath; $e = [char]27; $g = [char]7; $u = ([uri]$p).AbsoluteUri; try { [Console]::Write(('{0}]9;9;{1}{2}{0}]7;{3}{2}' -f $e, $p, $g, $u)); $Host.UI.RawUI.WindowTitle = $p } catch { } }; $text }";

/// Bash runs this before each prompt. `printf` interprets `\033` in the format string.
const WSL_CWD_HOOK: &str = r#"printf '\033]9;9;%s\007' "$PWD"; printf '\033]0;%s\007' "$PWD""#;

pub fn powershell_args() -> Vec<String> {
    vec![
        "-NoLogo".into(),
        "-NoExit".into(),
        "-Command".into(),
        POWERSHELL_CWD_HOOK.into(),
    ]
}

/// cmd `PROMPT` value. `$E` is ESC; `$P` is the cwd. Prepended so a custom prompt still shows.
pub fn cmd_prompt(existing: Option<&str>) -> String {
    let base = existing.unwrap_or("").trim();
    if base.contains("]9;9;") {
        return base.to_string();
    }
    let base = if base.is_empty() { "$P$G" } else { base };
    format!("$E]9;9;$P$E\\$E]0;$P$E\\{base}")
}

/// Keeps a distro's login shell. `WSLENV` is what lets the variable cross into Linux.
/// shortcut: a bashrc that assigns `PROMPT_COMMAND` wins; wrap after rc if that shows up.
pub fn wsl_prompt_command(existing: Option<&str>) -> String {
    let base = existing.unwrap_or("").trim();
    if base.contains("]9;9;") {
        return base.to_string();
    }
    if base.is_empty() {
        WSL_CWD_HOOK.to_string()
    } else {
        format!("{WSL_CWD_HOOK}; {base}")
    }
}

pub fn wslenv_with_prompt(existing: Option<&str>) -> String {
    let existing = existing.unwrap_or("");
    let listed = existing.split(':').any(|entry| entry.split('/').next() == Some("PROMPT_COMMAND"));
    if listed {
        return existing.to_string();
    }
    if existing.is_empty() {
        "PROMPT_COMMAND".into()
    } else {
        format!("{existing}:PROMPT_COMMAND")
    }
}

impl ShellProfile {
    pub fn powershell() -> Self {
        let candidates = [
            r"C:\Program Files\PowerShell\7\pwsh.exe",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        ];
        let program = candidates
            .iter()
            .find(|p| PathBuf::from(p).exists())
            .unwrap_or(&"powershell.exe")
            .to_string();
        Self {
            id: "powershell".into(),
            name: "PowerShell".into(),
            kind: ShellKind::PowerShell,
            program,
            args: powershell_args(),
        }
    }

    pub fn cmd() -> Self {
        Self {
            id: "cmd".into(),
            name: "Command Prompt".into(),
            kind: ShellKind::Cmd,
            program: r"C:\Windows\System32\cmd.exe".into(),
            args: vec![],
        }
    }

    pub fn git_bash(program: String) -> Self {
        Self {
            id: "git-bash".into(),
            name: "Git Bash".into(),
            kind: ShellKind::GitBash,
            program,
            args: vec!["--login".into(), "-i".into()],
        }
    }

    pub fn wsl(distro: Option<String>) -> Self {
        let (id, name, args) = match &distro {
            Some(d) => (
                format!("wsl:{d}"),
                format!("WSL ({d})"),
                vec!["-d".into(), d.clone()],
            ),
            None => ("wsl".into(), "WSL".into(), vec![]),
        };
        Self {
            id,
            name,
            kind: ShellKind::Wsl { distro },
            program: "wsl.exe".into(),
            args,
        }
    }
}

/// Built-in profiles that need no process spawn. WSL distros come later from `wsl_profiles`.
pub fn list_profiles() -> Vec<ShellProfile> {
    let mut profiles = vec![ShellProfile::powershell(), ShellProfile::cmd()];
    if let Some(path) = git_bash_exe() {
        profiles.push(ShellProfile::git_bash(path.to_string_lossy().into_owned()));
    }
    profiles
}

/// WSL profiles, one per distro. Runs `wsl.exe -l -q`, so call it off the UI thread.
pub fn wsl_profiles() -> Vec<ShellProfile> {
    if !PathBuf::from(r"C:\Windows\System32\wsl.exe").exists() {
        return Vec::new();
    }
    let distros = list_wsl_distros();
    if distros.is_empty() {
        return vec![ShellProfile::wsl(None)];
    }
    distros.into_iter().map(|d| ShellProfile::wsl(Some(d))).collect()
}

/// Profile `id` from `profiles`. A WSL id (`wsl`, `wsl:<distro>`) still resolves before
/// discovery finishes; anything else unknown falls back to the default shell.
pub fn profile_for_id(profiles: &[ShellProfile], id: &str) -> ShellProfile {
    if let Some(p) = profiles.iter().find(|p| p.id == id) {
        return p.clone();
    }
    match id.strip_prefix("wsl") {
        Some("") => ShellProfile::wsl(None),
        Some(rest) => match rest.strip_prefix(':').filter(|d| !d.is_empty()) {
            Some(distro) => ShellProfile::wsl(Some(distro.to_string())),
            None => default_profile(),
        },
        None => default_profile(),
    }
}

pub fn default_profile() -> ShellProfile {
    ShellProfile::powershell()
}

/// `C:\foo` or `C:/foo` → `/mnt/c/foo`. UNC and non-drive paths return `None`.
pub fn win_path_to_wsl(path: &str) -> Option<String> {
    let path = path.trim();
    if path.starts_with(r"\\") || path.starts_with("//") {
        return None;
    }
    let bytes = path.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    let drive = (bytes[0] as char).to_ascii_lowercase();
    let rest = path.get(2..).unwrap_or("");
    let rest = rest.strip_prefix(['\\', '/']).unwrap_or(rest);
    let mut out = String::with_capacity(6 + rest.len());
    out.push_str("/mnt/");
    out.push(drive);
    out.push('/');
    for ch in rest.chars() {
        out.push(if ch == '\\' { '/' } else { ch });
    }
    Some(out)
}

pub fn is_wsl_program(program: &str) -> bool {
    program
        .rsplit(['\\', '/'])
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("wsl.exe") || name.eq_ignore_ascii_case("wsl"))
}

pub fn is_cmd_program(program: &str) -> bool {
    program.rsplit(['\\', '/']).next().is_some_and(|name| {
        name.eq_ignore_ascii_case("cmd.exe") || name.eq_ignore_ascii_case("cmd")
    })
}

pub fn is_git_bash_program(program: &str) -> bool {
    program.rsplit(['\\', '/']).next().is_some_and(|name| {
        name.eq_ignore_ascii_case("bash.exe") || name.eq_ignore_ascii_case("bash")
    })
}

/// `bash.exe` from Git for Windows when installed.
pub fn git_bash_exe() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(root) = read_git_for_windows_install_path() {
            let candidate = root.join("bin").join("bash.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let fallback = PathBuf::from(r"C:\Program Files\Git\bin\bash.exe");
        if fallback.is_file() {
            Some(fallback)
        } else {
            None
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn read_git_for_windows_install_path() -> Option<PathBuf> {
    use std::ptr;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY,
        REG_SZ,
    };

    struct RegKey(windows_sys::Win32::System::Registry::HKEY);
    impl Drop for RegKey {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { RegCloseKey(self.0) };
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let sub = wide(r"SOFTWARE\GitForWindows");
    let mut handle = ptr::null_mut();
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            sub.as_ptr(),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut handle,
        )
    };
    if rc != ERROR_SUCCESS || handle.is_null() {
        return None;
    }
    let key = RegKey(handle);
    let name = wide("InstallPath");
    let mut buf = [0u16; 512];
    let mut len = (buf.len() * 2) as u32;
    let mut kind = 0u32;
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            ptr::null(),
            &mut kind,
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if rc != ERROR_SUCCESS || kind != REG_SZ {
        return None;
    }
    let chars = (len as usize / 2).min(buf.len());
    let end = buf[..chars].iter().position(|&c| c == 0).unwrap_or(chars);
    let text = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(PathBuf::from(text))
    }
}

fn translate_cwd_for_wsl(cwd: Option<PathBuf>) -> Option<PathBuf> {
    cwd.map(|p| {
        win_path_to_wsl(&p.to_string_lossy())
            .map(PathBuf::from)
            .unwrap_or(p)
    })
}

/// Working directory passed to ConPTY when opening a tab for this profile.
pub fn spawn_cwd(profile: &ShellProfile, cwd: Option<PathBuf>) -> Option<PathBuf> {
    if matches!(profile.kind, ShellKind::Wsl { .. }) {
        translate_cwd_for_wsl(cwd)
    } else {
        cwd
    }
}

/// Same as [`spawn_cwd`] when only the executable name is known (session restore).
pub fn spawn_cwd_for_program(program: &str, cwd: Option<PathBuf>) -> Option<PathBuf> {
    if is_wsl_program(program) {
        translate_cwd_for_wsl(cwd)
    } else {
        cwd
    }
}

/// `wsl -l -q` returns UTF-16LE on Windows.
pub fn list_wsl_distros() -> Vec<String> {
    let mut cmd = Command::new("wsl.exe");
    cmd.args(["-l", "-q"]);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = match cmd.output() {
        Ok(o) if o.status.success() => o.stdout,
        _ => return Vec::new(),
    };

    let text = decode_wsl_list(&output);
    text.lines()
        .map(|l| l.trim().trim_start_matches('\u{feff}').to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn decode_wsl_list(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes.len().is_multiple_of(2) {
        // Likely UTF-16LE (with or without BOM).
        let u16s: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let s = String::from_utf16_lossy(&u16s);
        if s.chars().any(|c| c == '\n' || c.is_alphanumeric()) {
            return s;
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::{default_profile, list_profiles, profile_for_id, ShellKind, ShellProfile};

    #[test]
    fn quote_powershell_literal_escapes_single_quotes() {
        let s = "a b'&;$x";
        assert_eq!(
            ShellKind::quote_powershell_literal(s),
            "'a b''&;$x'"
        );
    }

    #[test]
    fn wsl_ids_resolve_before_discovery_and_unknown_ids_fall_back() {
        let builtins = list_profiles();
        assert_eq!(profile_for_id(&builtins, "cmd").id, "cmd");
        let ubuntu = profile_for_id(&builtins, "wsl:Ubuntu");
        assert_eq!(ubuntu.args, vec!["-d".to_string(), "Ubuntu".to_string()]);
        assert_eq!(profile_for_id(&builtins, "wsl").id, "wsl");
        assert_eq!(profile_for_id(&builtins, "wslx").id, default_profile().id);
        assert_eq!(profile_for_id(&builtins, "nope").id, default_profile().id);
    }

    #[test]
    fn quote_cmd_literal_escapes_double_quotes() {
        let s = r#"a b"&;$x"#;
        assert_eq!(ShellKind::quote_cmd_literal(s), r#""a b""&;$x""#);
    }

    #[test]
    fn quote_cmd_literal_caret_escapes_percent_outside_quotes() {
        assert_eq!(ShellKind::quote_cmd_literal("a%b"), r#""a"^%"b""#);
        assert_eq!(ShellKind::quote_cmd_literal("%PATH%"), r#"^%"PATH"^%"#);
        assert_eq!(ShellKind::quote_cmd_literal("%%"), r#"^%^%"#);
        let nasty = "a b&|;^%\"$;";
        let quoted = ShellKind::quote_cmd_literal(nasty);
        assert!(cmd_quoted_has_no_bare_meta(&quoted), "{quoted}");
    }

    /// `& | ; %` and raw newlines must not sit outside quotes, and `%` must not sit inside them.
    fn cmd_quoted_has_no_bare_meta(quoted: &str) -> bool {
        let mut in_quote = false;
        let mut chars = quoted.chars().peekable();
        let mut opened = false;
        while let Some(c) = chars.next() {
            if c == '"' {
                if in_quote && chars.peek() == Some(&'"') {
                    chars.next();
                    continue;
                }
                in_quote = !in_quote;
                opened |= in_quote;
                continue;
            }
            if in_quote {
                if c == '%' || c == '\r' || c == '\n' {
                    return false;
                }
            } else if c == '^' {
                if !matches!(chars.next(), Some('%')) {
                    return false;
                }
            } else if matches!(c, '&' | '|' | ';' | '%' | '<' | '>' | '\r' | '\n') {
                return false;
            }
        }
        !in_quote && (opened || !quoted.contains('"'))
    }

    #[test]
    fn wsl_distro_is_its_own_argument() {
        let nasty = r#"Ubuntu &|;"^% ;"#;
        let profile = ShellProfile::wsl(Some(nasty.into()));
        assert_eq!(profile.program, "wsl.exe");
        assert_eq!(profile.args, vec!["-d".to_string(), nasty.to_string()]);
    }

    #[test]
    fn wsl_prompt_command_keeps_pwd_and_does_not_touch_distro_args() {
        let hook = super::wsl_prompt_command(None);
        assert!(hook.contains(r"'\033]9;9;%s\007'"), "{hook}");
        assert!(hook.contains(r#""$PWD""#), "{hook}");
        assert!(!hook.contains('^'));
        assert_eq!(super::wsl_prompt_command(Some("date")), format!("{hook}; date"));
        assert_eq!(super::wsl_prompt_command(Some(&hook)), hook);
        assert_eq!(super::wslenv_with_prompt(None), "PROMPT_COMMAND");
        assert_eq!(super::wslenv_with_prompt(Some("USERPROFILE/up")), "USERPROFILE/up:PROMPT_COMMAND");
        assert_eq!(super::wslenv_with_prompt(Some("PROMPT_COMMAND/u")), "PROMPT_COMMAND/u");
    }

    #[test]
    fn powershell_cwd_hook_keeps_dollar_and_osc_bytes() {
        let args = ShellProfile::powershell().args;
        assert_eq!(&args[..3], ["-NoLogo", "-NoExit", "-Command"]);
        let script = &args[3];
        // No `"` and no `\`: Rust's Windows argv quoter only adds one pair of quotes,
        // and PowerShell 5.1 strips that pair. `$` is not escaped.
        assert!(!script.contains(['"', '\\']), "{script}");
        assert!(!script.contains('\n'), "{script}");
        assert!(script.contains("$p"), "{script}");
        assert!(script.contains("]9;9;"), "{script}");
        assert!(script.contains("]7;"), "{script}");
        assert!(!script.starts_with('\''), "single-quoting the -Command text would not run it");
        let quoted = format!("\"{script}\"");
        assert!(quoted.contains("$p") && quoted.contains("]9;9;") && quoted.contains("]7;"));
        assert_eq!(&quoted[1..quoted.len() - 1], script);
        assert_ne!(script, &ShellKind::quote_powershell_literal(script));
    }

    #[test]
    fn cmd_prompt_emits_osc_without_cmd_quoting() {
        let prompt = super::cmd_prompt(None);
        assert_eq!(prompt, "$E]9;9;$P$E\\$E]0;$P$E\\$P$G");
        assert!(!prompt.contains('"') && !prompt.contains('^'));
        assert_eq!(super::cmd_prompt(Some("$P]_")), "$E]9;9;$P$E\\$E]0;$P$E\\$P]_");
        assert_eq!(super::cmd_prompt(Some(&prompt)), prompt);
        assert_ne!(prompt, ShellKind::quote_cmd_literal(&prompt));
    }

    #[test]
    fn quote_bash_literal_escapes_single_quotes() {
        let s = "a b'&;$x";
        assert_eq!(ShellKind::quote_bash_literal(s), r"'a b'\''&;$x'");
    }

    use super::win_path_to_wsl;

    #[test]
    fn win_path_to_wsl_normal_and_root() {
        assert_eq!(
            win_path_to_wsl(r"C:\foo\bar"),
            Some("/mnt/c/foo/bar".into())
        );
        assert_eq!(win_path_to_wsl("C:/foo/bar"), Some("/mnt/c/foo/bar".into()));
        assert_eq!(win_path_to_wsl(r"C:\"), Some("/mnt/c/".into()));
    }

    #[test]
    fn win_path_to_wsl_spaces_and_lowercase_drive() {
        assert_eq!(
            win_path_to_wsl(r"C:\Program Files\x"),
            Some("/mnt/c/Program Files/x".into())
        );
        assert_eq!(
            win_path_to_wsl(r"c:\Users\me"),
            Some("/mnt/c/Users/me".into())
        );
    }

    #[test]
    fn win_path_to_wsl_rejects_unc() {
        assert_eq!(win_path_to_wsl(r"\\server\share\dir"), None);
    }
}
