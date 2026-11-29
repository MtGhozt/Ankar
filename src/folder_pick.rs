//! Footer cd helper (the in-app picker lives in `dir_picker`).

use crate::shell::ShellKind;
use std::path::Path;

/// The line typed into the shell for the footer's "cd": quoted for the active shell kind.
pub fn cd_command(kind: ShellKind, path: &Path) -> String {
    let path_str = path.display().to_string();
    let quoted = match kind {
        ShellKind::PowerShell => ShellKind::quote_powershell_literal(&path_str),
        ShellKind::Cmd => ShellKind::quote_cmd_literal(&path_str),
        ShellKind::Wsl { .. } => ShellKind::quote_bash_literal(&path_str),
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
    }
}