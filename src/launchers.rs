use crate::config::Launcher;
use crate::layout::Workspace;
use crate::shell::ShellKind;
use std::path::PathBuf;

pub fn enabled_launchers(config: &crate::config::Config) -> Vec<&Launcher> {
    config.launchers.iter().filter(|l| l.enabled).collect()
}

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
    if let Some(tab) = workspace.active_tab_mut() {
        tab.agent = Some(launcher.name.clone());
    }
    Ok(())
}

/// Resume a saved agent session in a new tab (or focus it if already open).
/// Returns `true` when a new tab was spawned.
pub fn resume_agent_session(
    ctx: &egui::Context,
    workspace: &mut Workspace,
    logos: &mut crate::logos::LogoAtlas,
    config: &crate::config::Config,
    session: &crate::agent_history::AgentSession,
) -> bool {
    if !crate::agent_history::is_valid_session_id(session.agent, &session.id) {
        return false;
    }
    if let Some(idx) = crate::sidebar::find_open_history_tab(workspace, session) {
        workspace.active_tab = idx;
        workspace.showing_home = false;
        return false;
    }
    let Some((cmd, script)) =
        crate::agent_history::resume_powershell_script(session.agent, &session.id, config)
    else {
        return false;
    };
    let ps = crate::shell::ShellProfile::powershell();
    if !(logos.is_installed(&cmd) || logos.recheck(&cmd)) {
        let cmd_quoted = ShellKind::quote_powershell_literal(&cmd);
        let msg = format!(
            "Write-Host '{name} is not installed.' -ForegroundColor Yellow; Write-Host ('Command: ' + {cmd_quoted}) -ForegroundColor Cyan",
            name = session.agent.display_name().replace('\'', "''"),
        );
        let args = vec!["-NoLogo".into(), "-NoExit".into(), "-Command".into(), msg];
        let _ = workspace.open_command_tab(
            ctx,
            &crate::i18n::fill(
                config.language,
                crate::i18n::Key::MissingName,
                "{name}",
                session.agent.display_name(),
            ),
            &ps.program,
            &args,
            Some(session.cwd.clone()),
        );
        return false;
    }
    let args = vec!["-NoLogo".into(), "-Command".into(), script];
    let label = if session.has_title {
        session.title.clone()
    } else {
        session.agent.display_name().to_string()
    };
    if workspace
        .open_command_tab(
            ctx,
            &label,
            &ps.program,
            &args,
            Some(session.cwd.clone()),
        )
        .is_ok()
    {
        if let Some(tab) = workspace.active_tab_mut() {
            tab.agent = Some(session.agent.as_str().to_string());
            tab.resumed_session_id = Some(session.id.clone());
            tab.session_title = session.has_title.then(|| session.title.clone());
            if let Some(sess) = tab.sessions.get(&tab.focused_pane) {
                sess.set_resolved_session_id(Some(session.id.clone()));
            }
        }
        workspace.mark_dirty();
        true
    } else {
        false
    }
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

    #[test]
    fn enabled_launchers_filters_disabled_entries() {
        let mut cfg = crate::config::Config::default();
        assert!(cfg.launchers.len() >= 2);
        let disabled = cfg.launchers[0].name.clone();
        cfg.launchers[0].enabled = false;
        let names: Vec<&str> = super::enabled_launchers(&cfg)
            .into_iter()
            .map(|l| l.name.as_str())
            .collect();
        assert!(!names.contains(&disabled.as_str()));
        assert_eq!(names.len(), cfg.launchers.len() - 1);
    }
}
