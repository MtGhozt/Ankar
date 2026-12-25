//! Confirmation gate and dialog for closing running panes/tabs, archiving, or quitting Ankar.

use crate::config::Config;
use crate::i18n::{fill, t, Key, Language};
use crate::layout::{collect_leaves, SessionStatus, Tab, Workspace};
use crate::logos::{self, LogoAtlas};
use crate::procs::{self, ProcEntry};
use crate::shell;
use crate::status::AGENT_STALE;
use crate::terminal::{AgentState, Progress};
use crate::ui_theme;
use egui::{pos2, Align2, Color32, Context, FontFamily, FontId, Rect, RichText, Vec2};

/// Stored by stable tab/pane id so reordering tabs while the dialog is open still targets the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseTarget {
    Pane { tab_id: u64, pane_id: u64 },
    Tab(u64),
    Archive(u64),
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunningWhat {
    AgentWorking(String),
    AgentNeedsYou(String),
    AgentUnknown(String),
    Process(String),
    WslBusy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningPane {
    pub tab_id: u64,
    pub pane_id: u64,
    pub tab_name: String,
    pub what: RunningWhat,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingClose {
    pub target: CloseTarget,
    pub tab_name: String,
    pub items: Vec<RunningPane>,
    /// Cancel has initial focus so Enter and Esc both cancel.
    pub focus_cancel: bool,
    /// Dev screenshot preview (never auto-dropped when no real process is running).
    pub demo: bool,
}

impl PendingClose {
    pub fn quit(items: Vec<RunningPane>) -> Self {
        Self {
            target: CloseTarget::Quit,
            tab_name: String::new(),
            items,
            focus_cancel: true,
            demo: false,
        }
    }

    pub fn sample() -> Self {
        Self {
            target: CloseTarget::Tab(1),
            tab_name: "OpenCode".into(),
            items: vec![RunningPane {
                tab_id: 1,
                pane_id: 1,
                tab_name: "OpenCode".into(),
                what: RunningWhat::AgentWorking("OpenCode".into()),
            }],
            focus_cancel: true,
            demo: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseDialogChoice {
    Open,
    Cancel,
    Confirm,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseGate {
    Ignore,
    CloseNow(CloseTarget),
    Ask(PendingClose),
}

#[derive(Clone, Copy, Debug)]
pub struct QuitCheckInput {
    pub warn_quit_running: bool,
    pub allow_close: bool,
    pub is_screenshot: bool,
    pub demo_hold: bool,
    pub update_quit: bool,
    pub has_running: bool,
}

pub fn should_confirm_quit(input: QuitCheckInput) -> bool {
    input.warn_quit_running
        && !input.allow_close
        && !input.is_screenshot
        && !input.demo_hold
        && !input.update_quit
        && input.has_running
}

fn open_flag_id() -> egui::Id {
    egui::Id::unique("ankar_close_confirm_open")
}

pub fn set_open(ctx: &Context, open: bool) {
    ctx.data_mut(|d| {
        if open {
            d.insert_temp(open_flag_id(), true);
        } else {
            d.remove::<bool>(open_flag_id());
        }
    });
}

pub fn is_open(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(open_flag_id()).unwrap_or(false))
}

#[derive(Clone, Debug)]
pub struct PaneProbe {
    pub exited: bool,
    pub is_wsl: bool,
    pub shell_pid: Option<u32>,
    pub tab_status: SessionStatus,
    pub tab_agent: Option<String>,
    pub tab_detected: Option<String>,
    pub agent_state: Option<AgentState>,
    pub agent_updated_recent: bool,
    pub agent_saw_working: bool,
    pub agent_pid: Option<u32>,
    pub agent_progress: Option<Progress>,
}

fn display_agent_name(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "opencode" => "OpenCode".into(),
        "copilot" => "Copilot".into(),
        "junie" => "Junie".into(),
        "claude" => "Claude".into(),
        "codex" => "Codex".into(),
        "gemini" => "Gemini".into(),
        "grok" => "Grok".into(),
        "antigravity" | "agy" => "Antigravity".into(),
        "cursor-agent" | "cursor" => "cursor-agent".into(),
        other => other.to_string(),
    }
}

fn classify_agent(name: String, probe: &PaneProbe) -> Option<RunningWhat> {
    if probe.agent_state == Some(AgentState::Blocked) || probe.agent_progress == Some(Progress::Paused) {
        return Some(RunningWhat::AgentNeedsYou(name));
    }
    if (probe.agent_state == Some(AgentState::Working) && probe.agent_updated_recent)
        || probe.agent_progress == Some(Progress::Busy)
        || probe.tab_status == SessionStatus::Active
    {
        return Some(RunningWhat::AgentWorking(name));
    }
    if probe.agent_state == Some(AgentState::Idle)
        || (probe.agent_state == Some(AgentState::Clear) && probe.agent_saw_working)
    {
        return None;
    }
    Some(RunningWhat::AgentUnknown(name))
}

pub fn detect_running_pane(probe: &PaneProbe, procs: &[ProcEntry]) -> Option<RunningWhat> {
    if probe.exited {
        return None;
    }
    if probe.is_wsl {
        if let Some(raw) = probe
            .tab_agent
            .as_deref()
            .or(probe.tab_detected.as_deref())
            .filter(|s| !s.is_empty())
        {
            return classify_agent(display_agent_name(raw), probe);
        }
        let working = (probe.agent_state == Some(AgentState::Working) && probe.agent_updated_recent)
            || probe.agent_state == Some(AgentState::Blocked)
            || matches!(probe.agent_progress, Some(Progress::Busy | Progress::Paused))
            || probe.tab_status == SessionStatus::Active;
        return working.then_some(RunningWhat::WslBusy);
    }
    let pid = probe.shell_pid?;
    if !procs::has_foreground_child(pid, procs) {
        return None;
    }
    let live_agent = procs::agent_pid_under(pid, procs);
    if let Some((raw, live_pid)) = live_agent {
        let name = display_agent_name(raw);
        if probe.agent_pid.is_some() && probe.agent_pid != Some(live_pid) {
            return Some(RunningWhat::AgentUnknown(name));
        }
        return classify_agent(name, probe);
    }
    if let Some(raw) = probe
        .tab_agent
        .as_deref()
        .or(probe.tab_detected.as_deref())
        .filter(|s| !s.is_empty())
    {
        let name = display_agent_name(raw);
        if probe.agent_pid.is_some() {
            return Some(RunningWhat::AgentUnknown(name));
        }
        return classify_agent(name, probe);
    }
    procs::foreground_child_exe(pid, procs).map(RunningWhat::Process)
}

fn probe_session(tab: &Tab, pane_id: u64) -> Option<PaneProbe> {
    let session = tab.sessions.get(&pane_id)?;
    let agent = session.agent();
    let is_wsl = tab.profile_id == "wsl"
        || tab.profile_id.starts_with("wsl:")
        || shell::is_wsl_program(session.program());
    Some(PaneProbe {
        exited: session.is_exited(),
        is_wsl,
        shell_pid: session.shell_pid(),
        tab_status: tab.status,
        tab_agent: tab.agent.clone(),
        tab_detected: tab.detected.clone(),
        agent_state: agent.state,
        agent_updated_recent: agent.updated.is_some_and(|t| t.elapsed() < AGENT_STALE),
        agent_saw_working: agent.saw_working,
        agent_pid: agent.agent_pid,
        agent_progress: agent.progress,
    })
}

/// True when every listed item is an agent pane that has now reported itself idle (or exited).
pub fn all_agents_known_idle(workspace: &Workspace, pending: &PendingClose) -> bool {
    if pending.demo || pending.items.is_empty() {
        return false;
    }
    pending.items.iter().all(|item| {
        let Some(agent_name) = agent_name_of(&item.what) else {
            return false;
        };
        let Some(tab) = workspace.tabs.iter().find(|t| t.id == item.tab_id) else {
            return true;
        };
        let Some(probe) = probe_session(tab, item.pane_id) else {
            return true;
        };
        if probe.exited {
            return true;
        }
        classify_agent(agent_name.to_string(), &probe).is_none()
    })
}

fn agent_name_of(what: &RunningWhat) -> Option<&str> {
    match what {
        RunningWhat::AgentWorking(n)
        | RunningWhat::AgentNeedsYou(n)
        | RunningWhat::AgentUnknown(n) => Some(n.as_str()),
        RunningWhat::Process(_) | RunningWhat::WslBusy => None,
    }
}

fn push_tab_panes<F>(
    out: &mut Vec<RunningPane>,
    tab: &Tab,
    only_pane: Option<u64>,
    procs: &[ProcEntry],
    probe_fn: &F,
) where
    F: Fn(&Tab, u64) -> Option<PaneProbe>,
{
    let leaves = collect_leaves(&tab.layout);
    for pane_id in leaves {
        if only_pane.is_some_and(|p| p != pane_id) {
            continue;
        }
        let Some(probe) = probe_fn(tab, pane_id) else {
            continue;
        };
        if let Some(what) = detect_running_pane(&probe, procs) {
            out.push(RunningPane {
                tab_id: tab.id,
                pane_id,
                tab_name: tab.shown_name().to_string(),
                what,
            });
        }
    }
}

pub fn running_for_target(
    workspace: &Workspace,
    target: &CloseTarget,
    procs: &[ProcEntry],
) -> Vec<RunningPane> {
    running_for_target_with(workspace, target, procs, &probe_session)
}

pub fn running_for_target_with<F>(
    workspace: &Workspace,
    target: &CloseTarget,
    procs: &[ProcEntry],
    probe_fn: &F,
) -> Vec<RunningPane>
where
    F: Fn(&Tab, u64) -> Option<PaneProbe>,
{
    let mut out = Vec::new();
    match *target {
        CloseTarget::Pane { tab_id, pane_id } => {
            if let Some(tab) = workspace.tabs.iter().find(|t| t.id == tab_id) {
                push_tab_panes(&mut out, tab, Some(pane_id), procs, probe_fn);
            }
        }
        CloseTarget::Tab(tab_id) => {
            if let Some(tab) = workspace.tabs.iter().find(|t| t.id == tab_id && !t.pinned) {
                push_tab_panes(&mut out, tab, None, procs, probe_fn);
            }
        }
        CloseTarget::Archive(tab_id) => {
            if let Some(tab) = workspace.tabs.iter().find(|t| t.id == tab_id) {
                push_tab_panes(&mut out, tab, None, procs, probe_fn);
            }
        }
        CloseTarget::Quit => {
            for tab in &workspace.tabs {
                push_tab_panes(&mut out, tab, None, procs, probe_fn);
            }
        }
    }
    out
}

pub fn evaluate_close_request(
    workspace: &Workspace,
    target: CloseTarget,
    confirm_close_running: bool,
    procs: &[ProcEntry],
) -> CloseGate {
    evaluate_close_with(workspace, target, confirm_close_running, procs, &probe_session)
}

pub fn evaluate_close_with<F>(
    workspace: &Workspace,
    target: CloseTarget,
    confirm_close_running: bool,
    procs: &[ProcEntry],
    probe_fn: &F,
) -> CloseGate
where
    F: Fn(&Tab, u64) -> Option<PaneProbe>,
{
    let tab_name = match target {
        CloseTarget::Tab(tab_id) => {
            let Some(tab) = workspace.tabs.iter().find(|t| t.id == tab_id) else {
                return CloseGate::Ignore;
            };
            if tab.pinned {
                return CloseGate::Ignore;
            }
            tab.shown_name().to_string()
        }
        CloseTarget::Pane { tab_id, .. } => {
            let Some(tab) = workspace.tabs.iter().find(|t| t.id == tab_id) else {
                return CloseGate::Ignore;
            };
            if tab.pinned && collect_leaves(&tab.layout).len() <= 1 {
                return CloseGate::Ignore;
            }
            tab.shown_name().to_string()
        }
        CloseTarget::Archive(tab_id) => {
            let Some(tab) = workspace.tabs.iter().find(|t| t.id == tab_id) else {
                return CloseGate::Ignore;
            };
            tab.shown_name().to_string()
        }
        CloseTarget::Quit => String::new(),
    };
    if !confirm_close_running {
        return CloseGate::CloseNow(target);
    }
    let items = running_for_target_with(workspace, &target, procs, probe_fn);
    if items.is_empty() {
        CloseGate::CloseNow(target)
    } else {
        CloseGate::Ask(PendingClose {
            target,
            tab_name,
            items,
            focus_cancel: true,
            demo: false,
        })
    }
}

pub fn target_still_running(
    workspace: &Workspace,
    pending: &PendingClose,
    procs: &[ProcEntry],
) -> bool {
    if pending.demo {
        return true;
    }
    !running_for_target(workspace, &pending.target, procs).is_empty()
}

/// Fast O(1) check before taking a fresh `procs::snapshot()` on each frame while a dialog is open.
pub fn target_exists_with_alive_pane(workspace: &Workspace, pending: &PendingClose) -> bool {
    if pending.demo {
        return true;
    }
    match pending.target {
        CloseTarget::Pane { tab_id, pane_id } => workspace
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| t.sessions.get(&pane_id))
            .is_some_and(|s| !s.is_exited()),
        CloseTarget::Tab(tab_id) | CloseTarget::Archive(tab_id) => workspace
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(|t| t.sessions.values().any(|s| !s.is_exited())),
        CloseTarget::Quit => workspace
            .tabs
            .iter()
            .any(|t| t.sessions.values().any(|s| !s.is_exited())),
    }
}

pub fn title_key(target: CloseTarget) -> Key {
    match target {
        CloseTarget::Tab(_) => Key::CloseTabTitle,
        CloseTarget::Pane { .. } => Key::ClosePaneTitle,
        CloseTarget::Archive(_) => Key::ArchiveTabTitle,
        CloseTarget::Quit => Key::QuitAnkarTitle,
    }
}

pub fn confirm_key(target: CloseTarget) -> Key {
    match target {
        CloseTarget::Tab(_) | CloseTarget::Pane { .. } => Key::Close,
        CloseTarget::Archive(_) => Key::Archive,
        CloseTarget::Quit => Key::Quit,
    }
}

pub fn format_what(what: &RunningWhat, lang: Language) -> String {
    match what {
        RunningWhat::AgentWorking(name) => fill(lang, Key::AgentIsWorking, "{name}", name),
        RunningWhat::AgentNeedsYou(name) => fill(lang, Key::AgentIsWaitingForYou, "{name}", name),
        RunningWhat::AgentUnknown(name) => fill(lang, Key::AgentMayStillBeWorking, "{name}", name),
        RunningWhat::Process(name) => fill(lang, Key::ProcessIsRunning, "{name}", name),
        RunningWhat::WslBusy => t(lang, Key::CommandIsRunning).to_string(),
    }
}

#[cfg(test)]
pub fn format_body(pending: &PendingClose, lang: Language) -> String {
    if pending.target == CloseTarget::Quit {
        let mut seen = Vec::new();
        let mut names = Vec::new();
        for item in &pending.items {
            if !seen.contains(&item.tab_id) {
                seen.push(item.tab_id);
                names.push(item.tab_name.clone());
            }
        }
        let shown: String = if names.len() > 3 {
            let rem = names.len() - 3;
            format!("{} +{rem}", names[..3].join(", "))
        } else {
            names.join(", ")
        };
        return fill(lang, Key::QuitStillRunning, "{tabs}", &shown);
    }
    let Some(first) = pending.items.first() else {
        return pending.tab_name.clone();
    };
    let mut detail = format_what(&first.what, lang);
    if pending.items.len() > 1 {
        let extra = (pending.items.len() - 1).to_string();
        detail.push(' ');
        detail.push('(');
        detail.push_str(&fill(lang, Key::AndMoreCount, "{n}", &extra));
        detail.push(')');
    }
    format!("{}\n{detail}", pending.tab_name)
}

pub fn show_dialog(
    ctx: &Context,
    lang: Language,
    pending: &mut PendingClose,
    config: &Config,
    logos: &mut LogoAtlas,
) -> CloseDialogChoice {
    let mut choice = CloseDialogChoice::Open;
    let esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let toggle_focus = ctx.input_mut(|i| {
        i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)
            || i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab)
            || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)
            || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)
    });
    if toggle_focus {
        pending.focus_cancel = !pending.focus_cancel;
    }
    let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));

    let heading = t(lang, title_key(pending.target));
    let cancel_label = t(lang, Key::Cancel);
    let action_label = t(lang, confirm_key(pending.target));
    let first_agent = pending
        .items
        .first()
        .and_then(|it| agent_name_of(&it.what))
        .map(str::to_string);

    egui::Window::new(heading)
        .id(egui::Id::unique("ankar_close_confirm_dialog"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .order(egui::Order::Foreground)
        .frame(ui_theme::confirm_dialog_frame())
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.horizontal(|ui| {
                if let Some(agent_name) = &first_agent {
                    let (icon, icon_color, key) = logos::agent_visual_named(agent_name, config);
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                    match key.and_then(|k| logos.get(ui.ctx(), k, 16.0)) {
                        Some(tex) => {
                            ui.painter().image(
                                tex.id(),
                                logo_rect,
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                        None => {
                            let c = if icon_color == ui_theme::NEEDS {
                                ui_theme::TEXT
                            } else {
                                icon_color
                            };
                            ui.painter().text(
                                logo_rect.center(),
                                Align2::CENTER_CENTER,
                                icon.codepoint().to_string(),
                                FontId::new(15.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                                c,
                            );
                        }
                    }
                    ui.add_space(6.0);
                }
                ui.label(ui_theme::text_title(heading));
            });
            ui.add_space(8.0);
            if pending.items.len() == 1 {
                let item = &pending.items[0];
                ui.label(
                    RichText::new(&item.tab_name)
                        .size(ui_theme::SIZE_UI)
                        .color(ui_theme::TEXT),
                );
                ui.add_space(2.0);
                ui.label(ui_theme::text_sub(format_what(&item.what, lang)));
            } else {
                for item in pending.items.iter().take(4) {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&item.tab_name)
                                .size(ui_theme::SIZE_UI)
                                .color(ui_theme::TEXT),
                        );
                        ui.label(ui_theme::text_sub(format!("· {}", format_what(&item.what, lang))));
                    });
                }
                if pending.items.len() > 4 {
                    let rem = (pending.items.len() - 4).to_string();
                    ui.label(ui_theme::text_sub(fill(lang, Key::AndMoreCount, "{n}", &rem)));
                }
            }
            ui.add_space(14.0);
            ui.allocate_ui_with_layout(
                Vec2::new(380.0, 28.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    let confirm_btn = ui_theme::dialog_pill_btn(ui, action_label);
                    if !pending.focus_cancel {
                        ui_theme::paint_focus_ring(ui.painter(), confirm_btn.rect);
                    }
                    ui.add_space(6.0);
                    let cancel_btn = ui_theme::dialog_pill_btn(ui, cancel_label);
                    if pending.focus_cancel {
                        ui_theme::paint_focus_ring(ui.painter(), cancel_btn.rect);
                    }
                    if cancel_btn.clicked() {
                        choice = CloseDialogChoice::Cancel;
                    } else if confirm_btn.clicked() {
                        choice = CloseDialogChoice::Confirm;
                    }
                },
            );
        });

    if esc {
        choice = CloseDialogChoice::Cancel;
    } else if enter && choice == CloseDialogChoice::Open {
        choice = if pending.focus_cancel {
            CloseDialogChoice::Cancel
        } else {
            CloseDialogChoice::Confirm
        };
    }
    choice
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, ppid: u32, exe: &str) -> ProcEntry {
        ProcEntry {
            pid,
            ppid,
            exe: exe.into(),
        }
    }

    fn base_probe() -> PaneProbe {
        PaneProbe {
            exited: false,
            is_wsl: false,
            shell_pid: Some(10),
            tab_status: SessionStatus::Idle,
            tab_agent: None,
            tab_detected: None,
            agent_state: None,
            agent_updated_recent: false,
            agent_saw_working: false,
            agent_pid: None,
            agent_progress: None,
        }
    }

    #[test]
    fn windows_pane_detection_covers_idle_exited_process_and_agent() {
        let idle = [p(10, 1, "pwsh.exe"), p(11, 10, "OpenConsole.exe")];
        assert_eq!(detect_running_pane(&base_probe(), &idle), None);

        let cargo = [p(10, 1, "pwsh.exe"), p(12, 10, "cargo.exe")];
        assert_eq!(
            detect_running_pane(&base_probe(), &cargo),
            Some(RunningWhat::Process("cargo.exe".into()))
        );

        let mut exited = base_probe();
        exited.exited = true;
        assert_eq!(detect_running_pane(&exited, &cargo), None);

        let oc = [p(10, 1, "pwsh.exe"), p(12, 10, "opencode.exe")];
        assert_eq!(
            detect_running_pane(&base_probe(), &oc),
            Some(RunningWhat::AgentUnknown("OpenCode".into()))
        );

        let mut working = base_probe();
        working.tab_status = SessionStatus::Active;
        assert_eq!(
            detect_running_pane(&working, &oc),
            Some(RunningWhat::AgentWorking("OpenCode".into()))
        );

        let mut blocked = base_probe();
        blocked.agent_state = Some(AgentState::Blocked);
        assert_eq!(
            detect_running_pane(&blocked, &oc),
            Some(RunningWhat::AgentNeedsYou("OpenCode".into()))
        );

        let mut paused = base_probe();
        paused.agent_progress = Some(Progress::Paused);
        assert_eq!(
            detect_running_pane(&paused, &oc),
            Some(RunningWhat::AgentNeedsYou("OpenCode".into()))
        );

        let mut reported_idle = base_probe();
        reported_idle.agent_state = Some(AgentState::Idle);
        assert_eq!(detect_running_pane(&reported_idle, &oc), None);

        let mut cleared_after_working = base_probe();
        cleared_after_working.agent_state = Some(AgentState::Clear);
        cleared_after_working.agent_saw_working = true;
        assert_eq!(detect_running_pane(&cleared_after_working, &oc), None);

        // Copilot sends only blocked then clear (saw_working == false): unknown, not idle.
        let mut copilot_clear = base_probe();
        copilot_clear.agent_state = Some(AgentState::Clear);
        copilot_clear.agent_saw_working = false;
        assert_eq!(
            detect_running_pane(&copilot_clear, &oc),
            Some(RunningWhat::AgentUnknown("OpenCode".into()))
        );

        // Stale Working is unknown.
        let mut stale = base_probe();
        stale.agent_state = Some(AgentState::Working);
        stale.agent_updated_recent = false;
        assert_eq!(
            detect_running_pane(&stale, &oc),
            Some(RunningWhat::AgentUnknown("OpenCode".into()))
        );

        // Idle A (pid 12) still running stays idle (None).
        let mut same_pid_idle = base_probe();
        same_pid_idle.agent_state = Some(AgentState::Idle);
        same_pid_idle.agent_pid = Some(12);
        assert_eq!(detect_running_pane(&same_pid_idle, &oc), None);

        // Idle A (pid 99) replaced by B (pid 12) is unknown, not idle.
        let mut swapped_pid = same_pid_idle;
        swapped_pid.agent_pid = Some(99);
        assert_eq!(
            detect_running_pane(&swapped_pid, &oc),
            Some(RunningWhat::AgentUnknown("OpenCode".into()))
        );
    }

    #[test]
    fn wsl_pane_ignores_windows_children_and_uses_ankar_state() {
        let wsl_helpers = [p(10, 1, "wsl.exe"), p(11, 10, "wslrelay.exe")];
        let mut probe = base_probe();
        probe.is_wsl = true;
        assert_eq!(detect_running_pane(&probe, &wsl_helpers), None);

        probe.tab_status = SessionStatus::Active;
        assert_eq!(
            detect_running_pane(&probe, &wsl_helpers),
            Some(RunningWhat::WslBusy)
        );

        probe.tab_status = SessionStatus::Idle;
        probe.agent_state = Some(AgentState::Working);
        probe.agent_updated_recent = true;
        probe.tab_detected = Some("opencode".into());
        assert_eq!(
            detect_running_pane(&probe, &wsl_helpers),
            Some(RunningWhat::AgentWorking("OpenCode".into()))
        );

        probe.agent_state = Some(AgentState::Idle);
        assert_eq!(detect_running_pane(&probe, &wsl_helpers), None);

        probe.agent_state = None;
        assert_eq!(
            detect_running_pane(&probe, &wsl_helpers),
            Some(RunningWhat::AgentUnknown("OpenCode".into()))
        );
    }

    #[test]
    fn evaluate_gate_handles_pin_archive_split_reorder_and_setting_off() {
        let mut ws = crate::layout::tests::bare(&[("pin", true), ("tab", false), ("other", false)]);
        let pin_id = ws.tabs[0].id;
        let tab_id = ws.tabs[1].id;
        // Put a split in `tab`: pane 10 is idle, pane 20 runs cargo.exe.
        ws.tabs[1].layout = crate::layout::LayoutNode::Split {
            direction: crate::layout::SplitDir::Horizontal,
            ratio: 0.5,
            first: Box::new(crate::layout::LayoutNode::Leaf(10)),
            second: Box::new(crate::layout::LayoutNode::Leaf(20)),
        };
        ws.tabs[1].focused_pane = 10;
        let procs = [
            p(10, 1, "pwsh.exe"),
            p(20, 1, "pwsh.exe"),
            p(21, 20, "cargo.exe"),
            p(30, 1, "pwsh.exe"),
            p(31, 30, "cargo.exe"),
        ];
        let probe_fn = |tab: &Tab, pane_id: u64| {
            let shell_pid = if tab.id == pin_id {
                30
            } else if pane_id == 20 {
                20
            } else {
                10
            };
            Some(PaneProbe {
                shell_pid: Some(shell_pid),
                ..base_probe()
            })
        };

        // Pinned tab Close is ignored even when busy.
        assert_eq!(
            evaluate_close_with(&ws, CloseTarget::Tab(pin_id), true, &procs, &probe_fn),
            CloseGate::Ignore
        );
        // Archive on a running pinned tab asks.
        assert!(matches!(
            evaluate_close_with(&ws, CloseTarget::Archive(pin_id), true, &procs, &probe_fn),
            CloseGate::Ask(_)
        ));
        // Setting off closes directly even when busy.
        assert_eq!(
            evaluate_close_with(&ws, CloseTarget::Tab(tab_id), false, &procs, &probe_fn),
            CloseGate::CloseNow(CloseTarget::Tab(tab_id))
        );
        // Split checks only the target pane: idle pane 10 closes directly, busy pane 20 asks.
        assert_eq!(
            evaluate_close_with(
                &ws,
                CloseTarget::Pane { tab_id, pane_id: 10 },
                true,
                &procs,
                &probe_fn
            ),
            CloseGate::CloseNow(CloseTarget::Pane { tab_id, pane_id: 10 })
        );
        assert!(matches!(
            evaluate_close_with(
                &ws,
                CloseTarget::Pane { tab_id, pane_id: 20 },
                true,
                &procs,
                &probe_fn
            ),
            CloseGate::Ask(_)
        ));
        // Closing the whole tab sees busy pane 20 and asks, keeping the tab open.
        let gate = evaluate_close_with(&ws, CloseTarget::Tab(tab_id), true, &procs, &probe_fn);
        let CloseGate::Ask(pending) = gate else {
            panic!("expected Ask for busy tab");
        };
        assert_eq!(ws.tabs.len(), 3);
        // Confirm closes the right tab even after a reorder.
        ws.reorder_tabs(1, 2);
        assert_eq!(ws.tabs[2].id, tab_id);
        let CloseTarget::Tab(confirm_id) = pending.target else {
            panic!("expected Tab target");
        };
        assert!(ws.close_tab_by_id(confirm_id));
        assert!(ws.tabs.iter().all(|t| t.id != tab_id));
        assert_eq!(ws.tabs.len(), 2);
    }

    #[test]
    fn format_body_handles_single_multiple_and_quit_overflow() {
        let single = PendingClose {
            target: CloseTarget::Tab(1),
            tab_name: "OpenCode".into(),
            items: vec![RunningPane {
                tab_id: 1,
                pane_id: 1,
                tab_name: "OpenCode".into(),
                what: RunningWhat::AgentWorking("OpenCode".into()),
            }],
            focus_cancel: true,
            demo: false,
        };
        assert_eq!(format_body(&single, Language::En), "OpenCode\nOpenCode is working");
        assert_eq!(format_body(&single, Language::Es), "OpenCode\nOpenCode está trabajando");
        assert_eq!(
            format_what(&RunningWhat::AgentNeedsYou("Copilot".into()), Language::En),
            "Copilot is waiting for you"
        );
        assert_eq!(
            format_what(&RunningWhat::AgentNeedsYou("Copilot".into()), Language::Es),
            "Copilot está esperando tu respuesta"
        );
        assert_eq!(
            format_what(&RunningWhat::AgentUnknown("Antigravity".into()), Language::En),
            "Antigravity may still be working"
        );
        assert_eq!(
            format_what(&RunningWhat::AgentUnknown("Antigravity".into()), Language::Es),
            "Antigravity podría seguir trabajando"
        );

        let mut multi = single.clone();
        multi.items.push(RunningPane {
            tab_id: 1,
            pane_id: 2,
            tab_name: "OpenCode".into(),
            what: RunningWhat::Process("cargo.exe".into()),
        });
        assert_eq!(
            format_body(&multi, Language::En),
            "OpenCode\nOpenCode is working (+1 more)"
        );

        let quit_items: Vec<RunningPane> = ["A", "B", "C", "D", "E"]
            .into_iter()
            .enumerate()
            .map(|(i, n)| RunningPane {
                tab_id: i as u64 + 1,
                pane_id: 1,
                tab_name: n.into(),
                what: RunningWhat::Process("pwsh.exe".into()),
            })
            .collect();
        let quit = PendingClose::quit(quit_items);
        assert_eq!(format_body(&quit, Language::En), "Still running: A, B, C +2");
    }

    #[test]
    fn dialog_cancel_has_initial_focus_and_tab_moves_to_confirm() {
        let ctx = Context::default();
        let config = Config::default();
        let mut logos = LogoAtlas::new(&ctx, Vec::new());
        let mut pending = PendingClose::sample();

        let key_event = |key: egui::Key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let run = |events: Vec<egui::Event>, pending: &mut PendingClose, logos: &mut LogoAtlas| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut choice = CloseDialogChoice::Open;
            let mut out = ctx.run_ui(input, |ui| {
                choice = show_dialog(ui.ctx(), Language::En, pending, &config, logos);
            });
            out.textures_delta.clear();
            choice
        };

        assert_eq!(run(vec![key_event(egui::Key::Enter)], &mut pending, &mut logos), CloseDialogChoice::Cancel);
        assert_eq!(run(vec![key_event(egui::Key::Escape)], &mut pending, &mut logos), CloseDialogChoice::Cancel);
        assert_eq!(run(vec![key_event(egui::Key::Tab)], &mut pending, &mut logos), CloseDialogChoice::Open);
        assert!(!pending.focus_cancel);
        assert_eq!(run(vec![key_event(egui::Key::Enter)], &mut pending, &mut logos), CloseDialogChoice::Confirm);
    }

    #[test]
    fn quit_decision_matrix() {
        let base = QuitCheckInput {
            warn_quit_running: true,
            allow_close: false,
            is_screenshot: false,
            demo_hold: false,
            update_quit: false,
            has_running: true,
        };
        assert!(should_confirm_quit(base));
        assert!(!should_confirm_quit(QuitCheckInput { has_running: false, ..base }));
        assert!(!should_confirm_quit(QuitCheckInput { warn_quit_running: false, ..base }));
        assert!(!should_confirm_quit(QuitCheckInput { is_screenshot: true, ..base }));
        assert!(!should_confirm_quit(QuitCheckInput { demo_hold: true, ..base }));
        assert!(!should_confirm_quit(QuitCheckInput { update_quit: true, ..base }));
        assert!(!should_confirm_quit(QuitCheckInput { allow_close: true, ..base }));
    }
}
