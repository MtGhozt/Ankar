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
    #[allow(dead_code)]
    pub kind: ShellKind,
    pub program: String,
    pub args: Vec<String>,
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
            args: vec!["-NoLogo".into()],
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

pub fn list_profiles() -> Vec<ShellProfile> {
    let mut profiles = vec![ShellProfile::powershell(), ShellProfile::cmd()];
    if which_exists("wsl.exe") {
        let distros = list_wsl_distros();
        if distros.is_empty() {
            profiles.push(ShellProfile::wsl(None));
        } else {
            for d in distros {
                profiles.push(ShellProfile::wsl(Some(d)));
            }
        }
    }
    profiles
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

fn which_exists(name: &str) -> bool {
    if name.eq_ignore_ascii_case("wsl.exe") {
        return PathBuf::from(r"C:\Windows\System32\wsl.exe").exists();
    }
    #[cfg(windows)]
    {
        Command::new("where.exe")
            .arg(name)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        Command::new("which")
            .arg(name)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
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
    use super::{ShellKind, ShellProfile};

    #[test]
    fn quote_powershell_literal_escapes_single_quotes() {
        let s = "a b'&;$x";
        assert_eq!(
            ShellKind::quote_powershell_literal(s),
            "'a b''&;$x'"
        );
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
