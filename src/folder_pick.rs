//! Footer cd helper (the in-app picker lives in `dir_picker`).

use crate::shell::ShellKind;
use std::path::Path;

/// The line typed into the shell for the footer's "cd": quoted for the active shell kind.
pub fn cd_command(kind: ShellKind, path: &Path) -> String {
    // A CR or LF would submit the line before the closing quote and run whatever follows.
    let shown: String = path
        .display()
        .to_string()
        .chars()
        .filter(|c| *c != '\r' && *c != '\n')
        .collect();
    let path_str = match kind {
        ShellKind::Wsl { .. } => crate::shell::win_path_to_wsl(&shown).unwrap_or(shown),
        _ => shown,
    };
    let quoted = match kind {
        ShellKind::PowerShell => ShellKind::quote_powershell_literal(&path_str),
        ShellKind::Cmd => ShellKind::quote_cmd_literal(&path_str),
        ShellKind::GitBash | ShellKind::Wsl { .. } => ShellKind::quote_bash_literal(&path_str),
    };
    format!("cd {quoted}\r")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cd_quotes_the_path_and_presses_enter() {
        assert_eq!(
            cd_command(ShellKind::PowerShell, Path::new(r"C:\Program Files\x")),
            "cd 'C:\\Program Files\\x'\r"
        );
        let ps_path = Path::new(r"C:\Users\o'brien\$HOME");
        assert_eq!(
            cd_command(ShellKind::PowerShell, ps_path),
            "cd 'C:\\Users\\o''brien\\$HOME'\r"
        );
        let cmd_path = Path::new(r#"C:\Users\"quoted\"\x"#);
        assert_eq!(
            cd_command(ShellKind::Cmd, cmd_path),
            concat!(r#"cd "C:\Users\""quoted\""\x""#, "\r"),
        );
        let wsl_path = Path::new(r"C:\Program Files\x");
        assert_eq!(
            cd_command(ShellKind::Wsl { distro: None }, wsl_path),
            "cd '/mnt/c/Program Files/x'\r"
        );
    }

    #[test]
    fn cd_keeps_metacharacters_in_one_typed_command() {
        let nasty = Path::new("C:\\a b&|;^%\"$';\r\ncalc");
        for kind in [
            ShellKind::PowerShell,
            ShellKind::Cmd,
            ShellKind::Wsl { distro: None },
        ] {
            let line = cd_command(kind.clone(), nasty);
            assert!(line.starts_with("cd "), "{kind:?} {line:?}");
            assert!(line.ends_with('\r'), "{kind:?}");
            let body = &line[..line.len() - 1];
            assert!(!body.contains('\r') && !body.contains('\n'), "{kind:?} {line:?}");
            assert!(body.contains("calc"), "{kind:?} {line:?}");
            match kind {
                ShellKind::PowerShell | ShellKind::GitBash | ShellKind::Wsl { .. } => {
                    assert!(body.contains("&|;^%"), "{kind:?} {line:?}");
                }
                ShellKind::Cmd => assert!(body.contains("^%"), "{kind:?} {line:?}"),
            }
        }
    }
}