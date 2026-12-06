use crate::config::Launcher;
use crate::layout::Workspace;
use crate::shell::ShellKind;
use std::path::PathBuf;

/// PowerShell `-Command` script: call operator plus quoted command and args.
pub fn launcher_powershell_script(command: &str, args: &[String]) -> String {
    let cmd = ShellKind::quote_powershell_literal(command);
    if args.is_empty() {
        return format!("& {cmd}");
    }
    let arg_tokens: Vec<String> = args
        .iter()
        .map(|a| ShellKind::quote_powershell_literal(a))
        .collect();
    format!("& {cmd} {}", arg_tokens.join(" "))
}

pub fn run_launcher(
    ctx: &egui::Context,
    workspace: &mut Workspace,
    launcher: &Launcher,
    cwd: Option<PathBuf>,
) -> anyhow::Result<()> {
    // Run via PowerShell so PATH-resolved tools work.
    let ps = crate::shell::ShellProfile::powershell();
    let script = launcher_powershell_script(&launcher.command, &launcher.args);
    let args = vec!["-NoLogo".into(), "-Command".into(), script];
    workspace.open_command_tab(ctx, &launcher.name, &ps.program, &args, cwd)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::launcher_powershell_script;

    #[test]
    fn launcher_script_quotes_command_and_args() {
        let script = launcher_powershell_script(
            r"C:\Program Files\opencode.exe",
            &[String::from("a&b;$x")],
        );
        assert_eq!(
            script,
            "& 'C:\\Program Files\\opencode.exe' 'a&b;$x'"
        );
        assert!(no_bare_ampersand_outside_ps_single_quotes(&script), "{script}");
        let nasty = launcher_powershell_script(
            r#"C:\a b&|;^%"'$.exe"#,
            &[r#"x&|;^%"' ;"#.into()],
        );
        assert!(no_bare_ampersand_outside_ps_single_quotes(&nasty), "{nasty}");
    }

    /// After the leading call operator, every `&` `|` `;` must sit inside a PowerShell single-quoted token.
    fn no_bare_ampersand_outside_ps_single_quotes(script: &str) -> bool {
        let rest = match script.strip_prefix("& ") {
            Some(r) => r,
            None => return false,
        };
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\'' {
                while let Some(c2) = chars.next() {
                    if c2 == '\'' {
                        if chars.peek() == Some(&'\'') {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                }
            } else if c == '&' || c == '|' || c == ';' {
                return false;
            }
        }
        true
    }
}
