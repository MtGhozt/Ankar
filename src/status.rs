use crate::config::Config;
use crate::settings_logic::clamp_long_job_threshold;
use crate::i18n::{self, Key, Language};
use crate::inbox::{Inbox, Kind};
use crate::layout::{SessionStatus, Workspace};
use crate::notify;
use crate::terminal::{AgentState, BlockedKind, Progress};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// No OSC 7501 for this long while "working" means the agent is gone.
pub(crate) const AGENT_STALE: Duration = Duration::from_secs(5 * 60);

/// Shorter "work" is an empty Enter redrawing the prompt; it posts nothing.
const MIN_TURN: Duration = Duration::from_secs(1);

pub(crate) fn format_turn_duration(duration: Duration) -> Option<String> {
    let seconds = duration.as_secs();
    if seconds == 0 {
        return None;
    }
    if seconds >= 3600 {
        Some(format!("{}h {:02}m", seconds / 3600, (seconds / 60) % 60))
    } else if seconds >= 60 {
        let minutes = seconds / 60;
        let remainder = seconds % 60;
        Some(if remainder == 0 {
            format!("{minutes}m")
        } else {
            format!("{minutes}m {remainder}s")
        })
    } else {
        Some(format!("{seconds}s"))
    }
}

fn record_turn_end(
    tab: &mut crate::layout::Tab,
    worked: Duration,
    window_focused: bool,
    tab_active: bool,
    showing_home: bool,
) {
    if worked >= MIN_TURN {
        if tab.status != SessionStatus::Waiting {
            tab.last_turn = Some(worked);
        }
        tab.unseen = !(window_focused && tab_active && !showing_home);
    }
}

fn clear_turn_markers(tab: &mut crate::layout::Tab, status: SessionStatus) {
    if status != SessionStatus::Waiting {
        tab.unseen = false;
    }
    if status == SessionStatus::Idle {
        tab.last_turn = None;
    }
}

fn clear_active_unseen(workspace: &mut Workspace, window_focused: bool) {
    if window_focused && !workspace.showing_home {
        if let Some(tab) = workspace.tabs.get_mut(workspace.active_tab) {
            tab.unseen = false;
        }
    }
}

/// A session without OSC 7501 reports looks busy only while its shell runs a child that is still
/// printing; a shell at its prompt is idle however recently it redrew.
fn guess_busy(has_child: bool, bell: bool, idle: Duration, timeout: Duration) -> bool {
    has_child && !bell && idle < timeout
}

/// What a tab's sessions are doing this frame.
#[derive(Clone, Copy, Default)]
struct Signals {
    exited: bool,
    /// OSC 7501: `Some(true)` while the agent says it works. It beats the guesswork.
    reported: Option<bool>,
    /// Child running and printing (`guess_busy`).
    looks_busy: bool,
    /// The user pressed Enter since the status last changed.
    submitted: bool,
}

/// Idle until the first piece of work, Working while busy, Waiting once that work stops.
/// Without OSC 7501 only a submitted command starts work: startup output and idle redraws of a
/// TUI never turn Idle or Waiting into Working.
fn next_status(prev: SessionStatus, s: Signals) -> SessionStatus {
    if s.exited {
        return SessionStatus::Finished;
    }
    let busy = match s.reported {
        Some(working) => working,
        None => s.looks_busy && (prev == SessionStatus::Active || s.submitted),
    };
    match (busy, prev) {
        (true, _) => SessionStatus::Active,
        (false, SessionStatus::Active | SessionStatus::Waiting) => SessionStatus::Waiting,
        (false, SessionStatus::Idle | SessionStatus::Finished) => SessionStatus::Idle,
    }
}

/// An agent tab is working: it says so (OSC 7501 / 9;4), or it sends neither and the guess says
/// busy (Junie). Plain shell commands never count, so they never post "finished working".
fn agent_working(reported: Option<bool>, named: bool, status: SessionStatus) -> bool {
    match reported {
        Some(working) => working,
        None => named && status == SessionStatus::Active,
    }
}

fn blocked_kind(
    state: Option<AgentState>,
    kind: Option<BlockedKind>,
    progress: Option<Progress>,
    named: bool,
) -> Option<BlockedKind> {
    match state {
        Some(AgentState::Blocked) => Some(kind.unwrap_or_default()),
        None if named && progress == Some(Progress::Paused) => Some(BlockedKind::Other),
        _ => None,
    }
}

fn waiting_event(
    previous: SessionStatus,
    current: SessionStatus,
    needs_you: bool,
    blocked: Option<BlockedKind>,
) -> Option<(Kind, Option<BlockedKind>)> {
    if current != SessionStatus::Waiting {
        return None;
    }
    if previous == SessionStatus::Active {
        return Some(match blocked {
            Some(kind) => (Kind::NeedsYou, Some(kind)),
            None => (Kind::Done, None),
        });
    }
    if previous == SessionStatus::Waiting && !needs_you {
        return blocked.map(|kind| (Kind::NeedsYou, Some(kind)));
    }
    None
}

/// Track when agent work started, so only long jobs toast.
pub struct StatusTracker {
    /// When each tab's current or just-finished agent run began (kept through Waiting for upgrades).
    working_since: HashMap<u64, Instant>,
    /// Tabs whose shell has had a foreground child this run. Cleared when that child exits.
    seen_child: HashMap<u64, bool>,
    /// Ignore toasts while the window is still settling (focus flashes, PATH probes).
    started: Instant,
    /// The taskbar button is flashing for an unfocused toast.
    flashing: bool,
}

impl Default for StatusTracker {
    fn default() -> Self {
        Self {
            working_since: HashMap::new(),
            seen_child: HashMap::new(),
            started: Instant::now(),
            flashing: false,
        }
    }
}

/// Inputs for a waiting-edge or delayed needs-you notification decision.
#[derive(Clone, Copy)]
pub(crate) struct FinishNotify {
    pub waiting: bool,
    pub notify_ok: bool,
    /// Worked at least `MIN_TURN`: not an empty Enter that only redrew the prompt.
    pub real_turn: bool,
    pub long_enough: bool,
    pub notify_agent_waiting: bool,
    pub notify_long_job_finished: bool,
    pub notifications: bool,
    pub window_focused: bool,
    pub tab_active: bool,
    pub notify_only_unfocused: bool,
}

/// Whether a waiting edge or needs-you upgrade should record an inbox row and/or a Windows toast.
/// Either toggle is enough: "agent waiting" for every real turn, "long job" for long ones.
pub(crate) fn agent_finish_notify(n: FinishNotify) -> (bool, bool) {
    let wanted = n.notify_agent_waiting || (n.notify_long_job_finished && n.long_enough);
    if !(n.notify_ok && n.waiting && n.real_turn && wanted) {
        return (false, false);
    }
    let toast = n.notifications && toast_should_fire(n.notify_only_unfocused, n.window_focused, n.tab_active);
    (true, toast)
}

fn toast_should_fire(notify_only_unfocused: bool, window_focused: bool, tab_active: bool) -> bool {
    if !notify_only_unfocused {
        return true;
    }
    // Unfocused window, or another tab is active in a focused window.
    !window_focused || !tab_active
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InAppToast {
    pub needs_you: bool,
    pub text: String,
}

pub(crate) fn should_show_in_app_toast(in_app_toasts: bool, push_inbox: bool) -> bool {
    in_app_toasts && push_inbox
}

#[derive(Default, Debug)]
pub struct TurnEvents {
    pub started: Vec<crate::agent_history::HistoryAgent>,
    pub ended: Vec<crate::agent_history::HistoryAgent>,
    /// Earliest quiet-timeout remaining for an active guess-busy tab (`None` when idle).
    pub next_timeout_in: Option<Duration>,
    /// Latest in-app toast emitted this tick when `in_app_toasts` is enabled.
    pub in_app_toast: Option<InAppToast>,
}

impl StatusTracker {
    /// Reset turn-duration tracking for `tab_id` when its agent starts a new session.
    pub fn reset_tab_turn(&mut self, tab_id: u64) {
        self.working_since.remove(&tab_id);
    }

    pub fn tick(
        &mut self,
        workspace: &mut Workspace,
        config: &Config,
        window_focused: bool,
        lang: Language,
        inbox: &mut Inbox,
    ) -> TurnEvents {
        let timeout = Duration::from_secs(config.waiting_timeout_secs.max(1));
        let long_job = Duration::from_secs(clamp_long_job_threshold(config.long_job_threshold_secs).max(1));
        let notify_ok = self.started.elapsed() >= Duration::from_secs(3);
        let active_id = workspace.tabs.get(workspace.active_tab).map(|t| t.id);
        let mut toasted = false;
        let mut events = TurnEvents::default();
        for tab in &mut workspace.tabs {
            let shell_alive = tab.sessions.values().any(|s| !s.is_exited());
            let named = tab.detected.is_some() || tab.command.is_some();
            let had_child = self.seen_child.contains_key(&tab.id);
            let agent_left = agent_child_left(had_child, tab.busy_child, shell_alive, named);
            if tab.busy_child && shell_alive {
                self.seen_child.insert(tab.id, true);
            } else if agent_left {
                self.seen_child.remove(&tab.id);
            }
            let mut s = Signals { exited: !tab.sessions.is_empty(), ..Signals::default() };
            let mut exit_code = None;
            let mut activity = None;
            let mut quiet = Duration::MAX;
            let mut blocked = None;

            for session in tab.sessions.values() {
                if let Some(a) = session.activity() {
                    activity = Some(a);
                }
                if let Some(body) = session.take_notice() {
                    inbox.push(Kind::Done, tab.id, &tab.session_name, body);
                }
                if session.is_exited() {
                    if exit_code.is_none() {
                        exit_code = session.exit_code();
                    }
                    continue;
                }
                s.exited = false;
                quiet = quiet.min(session.idle_for());
                s.submitted |= session.last_submit().is_some_and(|t| t > tab.status_changed_at);
                let agent = session.agent();
                if blocked.is_none() {
                    blocked = blocked_kind(agent.state, agent.blocked, agent.progress, named);
                }
                match agent.state {
                    // ...but a Working that went silent for 5 min is stale (agent crashed or quit).
                    Some(state) => {
                        let working = state == AgentState::Working
                            && agent.updated.is_some_and(|t| t.elapsed() < AGENT_STALE);
                        s.reported = Some(s.reported.unwrap_or(false) || working);
                    }
                    // Copilot clears 9;4 late (or never); its bell or a quiet pane ends the turn.
                    None => match agent.progress.filter(|_| named) {
                        Some(Progress::Busy) => {
                            let still = guess_busy(true, session.saw_bell(), session.idle_for(), timeout);
                            if !still {
                                session.clear_progress();
                            }
                            s.reported = Some(s.reported.unwrap_or(false) || still);
                        }
                        Some(Progress::Stopped) => s.reported = Some(false),
                        Some(Progress::Paused) => s.reported = Some(false),
                        None => {
                            let bell = session.saw_bell();
                            s.looks_busy |= guess_busy(tab.busy_child, bell, session.idle_for(), timeout);
                        }
                    },
                }
                if let Some(title) = agent.title {
                    activity = Some(title);
                }
            }

            if let Some(a) = activity {
                tab.activity = Some(a);
            }
            if let Some(code) = exit_code {
                tab.exit_code = Some(code);
            }

            let new_status = next_status(tab.status, s);
            if new_status == SessionStatus::Active && s.reported != Some(true) {
                let left = timeout.saturating_sub(quiet);
                events.next_timeout_in = Some(
                    events
                        .next_timeout_in
                        .map_or(left, |prev| prev.min(left)),
                );
            }
            let working = agent_working(s.reported, named, new_status);
            if working {
                if tab.status != SessionStatus::Active {
                    self.working_since.insert(tab.id, Instant::now());
                    tab.last_turn = None;
                    if let Some(agent) = crate::usage_limits::history_agent_for_tab(tab) {
                        if !events.started.contains(&agent) {
                            events.started.push(agent);
                        }
                    }
                } else {
                    self.working_since.entry(tab.id).or_insert_with(Instant::now);
                }
            } else if new_status != SessionStatus::Waiting {
                self.working_since.remove(&tab.id);
            }

            if let Some((kind, needs)) = waiting_event(tab.status, new_status, tab.needs_you, blocked) {
                if let Some(agent) = crate::usage_limits::history_agent_for_tab(tab) {
                    if !events.ended.contains(&agent) {
                        events.ended.push(agent);
                    }
                }
                tab.needs_you = needs.is_some();
                tab.blocked_kind = needs.unwrap_or_default();
                let since = self.working_since.get(&tab.id).copied().unwrap_or_else(Instant::now);
                // A guessed turn ends only after `timeout` of silence; that silence is not work.
                let worked = since.elapsed().saturating_sub(quiet);
                let tab_active = active_id == Some(tab.id);
                record_turn_end(
                    tab,
                    worked,
                    window_focused,
                    tab_active,
                    workspace.showing_home,
                );
                let (push_inbox, push_toast) = agent_finish_notify(FinishNotify {
                    waiting: true,
                    notify_ok,
                    real_turn: worked >= MIN_TURN,
                    long_enough: worked >= long_job,
                    notify_agent_waiting: config.notify_agent_waiting,
                    notify_long_job_finished: config.notify_long_job_finished,
                    notifications: config.notifications,
                    window_focused,
                    tab_active,
                    notify_only_unfocused: config.notify_only_unfocused,
                });
                if push_inbox {
                    let msg = if let Some(blocked_kind) = needs {
                        let (_, body) = notify::toast_text(
                            &tab.session_name,
                            SessionStatus::Waiting,
                            Some(blocked_kind),
                            lang,
                        )
                        .expect("needs-you waiting state has localized text");
                        body
                    } else {
                        i18n::fill(lang, Key::FinishedWorking, "{name}", &tab.session_name)
                    };
                    inbox.push_turn(kind, tab.id, &tab.session_name, msg.clone(), tab.last_turn);
                    if should_show_in_app_toast(config.in_app_toasts, push_inbox) {
                        events.in_app_toast = Some(InAppToast {
                            needs_you: needs.is_some(),
                            text: msg,
                        });
                    }
                }
                if push_toast {
                    toasted = true;
                    notify::session_status_changed(&tab.session_name, new_status, needs, lang);
                }
            }
            clear_turn_markers(tab, new_status);
            if new_status != SessionStatus::Waiting {
                tab.needs_you = false;
                tab.blocked_kind = BlockedKind::Other;
            }
            if notify_ok && new_status == SessionStatus::Finished && tab.status != SessionStatus::Finished {
                if let Some(code) = tab.exit_code.filter(|&c| c != 0) {
                    let msg = format!("{} exited with code {code}", tab.session_name);
                    inbox.push(Kind::Error, tab.id, &tab.session_name, msg.clone());
                    if should_show_in_app_toast(config.in_app_toasts, true) {
                        events.in_app_toast = Some(InAppToast {
                            needs_you: false,
                            text: msg,
                        });
                    }
                }
            }
            if agent_left {
                revert_tab_to_shell(tab);
            } else {
                tab.set_status(new_status);
            }
        }
        clear_active_unseen(workspace, window_focused);
        if let Some(flash) = notify::flash_decision(self.flashing, window_focused, toasted) {
            self.flashing = flash == notify::Flash::Start;
            notify::flash_taskbar(flash);
        }
        events
    }
}

/// The agent process left the pane and the shell is still there.
pub(crate) fn agent_child_left(
    had_child: bool,
    child_now: bool,
    shell_alive: bool,
    agent_named: bool,
) -> bool {
    had_child && !child_now && shell_alive && agent_named
}

fn shell_label(program: Option<&str>) -> &'static str {
    let p = program.unwrap_or("").to_ascii_lowercase();
    if p.contains("cmd.exe") || p.contains("\\cmd") {
        "Command Prompt"
    } else if p.contains("bash.exe") || p.contains("\\git\\") {
        "Git Bash"
    } else if p.contains("wsl") {
        "WSL"
    } else {
        "PowerShell"
    }
}

fn revert_tab_to_shell(tab: &mut crate::layout::Tab) {
    let launcher = tab.command.is_some();
    tab.detected = None;
    tab.activity = None;
    tab.resumed_session_id = None;
    tab.session_title = None;
    for session in tab.sessions.values() {
        session.set_resolved_session_id(None);
    }
    tab.needs_you = false;
    tab.blocked_kind = BlockedKind::Other;
    tab.unseen = false;
    tab.last_turn = None;
    if launcher {
        let label = shell_label(tab.program.as_deref());
        tab.command = None;
        tab.session_name = label.to_string();
        tab.title = label.to_string();
        tab.profile_id = if label == "Command Prompt" {
            "cmd".into()
        } else if label == "Git Bash" {
            "git-bash".into()
        } else if tab.profile_id.starts_with("wsl") {
            tab.profile_id.clone()
        } else {
            "powershell".into()
        };
        tab.program = None;
        tab.args.clear();
    }
    tab.set_status(SessionStatus::Idle);
    tab.status_changed_at = Instant::now();
}

#[cfg(test)]
mod tests {
    use super::*;
    use SessionStatus::*;

    fn finish(long_enough: bool, window_focused: bool, tab_active: bool) -> FinishNotify {
        FinishNotify {
            waiting: true,
            notify_ok: true,
            real_turn: true,
            long_enough,
            notify_agent_waiting: true,
            notify_long_job_finished: true,
            notifications: true,
            window_focused,
            tab_active,
            notify_only_unfocused: true,
        }
    }

    #[test]
    fn agent_finish_always_records_inbox_even_when_short() {
        let (inbox, toast) = agent_finish_notify(finish(false, true, true));
        assert!(inbox, "popup gets an entry on working→waiting");
        assert!(!toast, "active tab in a focused window: no Windows toast");
    }

    #[test]
    fn a_short_junie_reply_in_a_background_tab_toasts_but_an_empty_enter_does_not() {
        assert_eq!(agent_finish_notify(finish(false, true, false)), (true, true), "short reply, other tab active");
        assert_eq!(agent_finish_notify(finish(false, false, true)), (true, true), "short reply, window unfocused");
        let empty_enter = FinishNotify { real_turn: false, ..finish(false, false, false) };
        assert_eq!(agent_finish_notify(empty_enter), (false, false));
        let waiting_off = FinishNotify { notify_agent_waiting: false, ..finish(false, false, false) };
        assert_eq!(agent_finish_notify(waiting_off), (false, false), "only the long-job toggle, short job");
        assert_eq!(
            agent_finish_notify(FinishNotify { long_enough: true, ..waiting_off }),
            (true, true),
            "long-job toggle alone still covers long jobs"
        );
    }

    #[test]
    fn a_copilot_turn_left_busy_by_progress_ends_on_its_bell_or_silence() {
        let (s, t) = (Duration::from_secs, Duration::from_secs(30));
        assert!(guess_busy(true, false, s(1), t), "9;4;3 while it streams");
        assert!(!guess_busy(true, true, s(0), t), "session.idle bell, 9;4;0 not sent yet");
        assert!(!guess_busy(true, false, s(30), t), "9;4;0 never came: normal idle timeout");
    }

    #[test]
    fn agent_finish_toast_when_tab_inactive_even_if_window_focused() {
        let (inbox, toast) = agent_finish_notify(finish(true, true, false));
        assert!(inbox);
        assert!(toast, "inactive tab may toast while the window is focused");
    }

    #[test]
    fn agent_finish_skips_toast_on_active_focused_tab() {
        let (_, toast) = agent_finish_notify(finish(true, true, true));
        assert!(!toast);
    }

    #[test]
    fn an_idle_shell_waits_and_only_a_running_child_works() {
        let (s, t) = (Duration::from_secs, Duration::from_secs(10));
        assert!(!guess_busy(false, false, s(0), t), "prompt just redrawn: still idle");
        assert!(guess_busy(true, false, s(1), t), "cargo build printing");
        assert!(!guess_busy(true, false, s(10), t), "child quiet past the timeout waits");
        assert!(!guess_busy(true, true, s(0), t), "a bell asks for attention");
    }

    #[test]
    fn a_fresh_agent_is_idle_even_while_it_draws_its_first_screen() {
        let printing = Signals { looks_busy: true, ..Signals::default() };
        assert_eq!(next_status(Idle, printing), Idle, "Junie/Copilot startup output is not work");
        assert_eq!(next_status(Idle, Signals::default()), Idle);
        let reported_idle = Signals { reported: Some(false), ..Signals::default() };
        assert_eq!(next_status(Idle, reported_idle), Idle, "OpenCode says idle at start");
    }

    #[test]
    fn idle_to_working_to_waiting_and_back_after_input() {
        let submitted_busy = Signals { looks_busy: true, submitted: true, ..Signals::default() };
        let quiet = Signals::default();
        assert_eq!(next_status(Idle, submitted_busy), Active, "Idle -> Working");
        assert_eq!(next_status(Active, Signals { looks_busy: true, ..quiet }), Active, "still printing");
        assert_eq!(next_status(Active, quiet), Waiting, "Working -> Waiting when it stops");
        assert_eq!(
            next_status(Waiting, Signals { looks_busy: true, ..quiet }),
            Waiting,
            "a redraw without input stays Waiting"
        );
        assert_eq!(next_status(Waiting, submitted_busy), Active, "Waiting -> Working after input");
    }

    #[test]
    fn an_agent_child_that_exits_reverts_only_when_the_shell_stays() {
        assert!(agent_child_left(true, false, true, true));
        assert!(!agent_child_left(false, false, true, true), "not seen running yet");
        assert!(!agent_child_left(true, true, true, true), "still running");
        assert!(!agent_child_left(true, false, false, true), "shell exited too");
        assert!(!agent_child_left(true, false, true, false), "plain shell command");
    }

    #[test]
    fn reset_tab_turn_clears_working_since() {
        let mut tracker = StatusTracker::default();
        tracker.working_since.insert(7, Instant::now());
        tracker.reset_tab_turn(7);
        assert!(!tracker.working_since.contains_key(&7));
    }

    #[test]
    fn agent_reports_drive_the_status_and_exits_finish() {
        let working = Signals { reported: Some(true), ..Signals::default() };
        let idle = Signals { reported: Some(false), ..Signals::default() };
        assert_eq!(next_status(Idle, working), Active);
        assert_eq!(next_status(Active, idle), Waiting);
        assert_eq!(next_status(Waiting, working), Active);
        assert_eq!(next_status(Active, Signals { exited: true, ..working }), Finished);
    }

    #[test]
    fn blocked_and_finished_waiting_edges_emit_distinct_events_and_allow_one_upgrade() {
        let blocked_waiting = Signals { reported: Some(false), ..Signals::default() };
        assert_eq!(next_status(Active, blocked_waiting), Waiting);
        assert_eq!(
            waiting_event(Active, Waiting, false, Some(BlockedKind::Permission)),
            Some((Kind::NeedsYou, Some(BlockedKind::Permission)))
        );
        assert_eq!(
            waiting_event(Active, Waiting, false, None),
            Some((Kind::Done, None))
        );
        assert_eq!(
            waiting_event(Waiting, Waiting, false, Some(BlockedKind::Question)),
            Some((Kind::NeedsYou, Some(BlockedKind::Question))),
            "a delayed blocked report upgrades an already-waiting tab"
        );
        assert_eq!(
            waiting_event(Waiting, Waiting, true, Some(BlockedKind::Question)),
            None,
            "the same waiting period posts needs-you once"
        );
        assert_eq!(waiting_event(Waiting, Active, true, None), None);
    }

    #[test]
    fn paused_progress_needs_an_agent_tab_and_7501_kind_wins() {
        assert_eq!(blocked_kind(None, None, Some(Progress::Paused), true), Some(BlockedKind::Other));
        assert_eq!(blocked_kind(None, None, Some(Progress::Paused), false), None);
        assert_eq!(blocked_kind(None, None, Some(Progress::Stopped), true), None);
        assert_eq!(
            blocked_kind(
                Some(AgentState::Blocked),
                Some(BlockedKind::Question),
                Some(Progress::Busy),
                true,
            ),
            Some(BlockedKind::Question)
        );
    }

    #[test]
    fn agents_without_reports_notify_but_plain_commands_do_not() {
        assert!(agent_working(None, true, Active), "Junie busy by the guess");
        assert!(!agent_working(None, true, Waiting));
        assert!(!agent_working(None, false, Active), "cargo build in a plain shell");
        assert!(agent_working(Some(true), true, Idle), "OpenCode / Copilot report wins");
        assert!(!agent_working(Some(false), true, Active));
    }

    fn tab() -> crate::layout::Tab {
        crate::layout::tests::bare(&[("agent", false)]).tabs.remove(0)
    }

    #[test]
    fn turn_end_marks_unseen_only_when_not_visible() {
        let worked = Duration::from_secs(12);
        let mut inactive = tab();
        record_turn_end(&mut inactive, worked, true, false, false);
        assert!(inactive.unseen);
        assert_eq!(inactive.last_turn, Some(worked));

        let mut unfocused = tab();
        record_turn_end(&mut unfocused, worked, false, true, false);
        assert!(unfocused.unseen, "active tab is unseen while the window is unfocused");

        let mut visible = tab();
        record_turn_end(&mut visible, worked, true, true, false);
        assert!(!visible.unseen, "focused active tab is already seen");
    }

    #[test]
    fn unseen_clears_when_the_active_tab_is_visible() {
        let mut workspace = crate::layout::tests::bare(&[("agent", false)]);
        workspace.tabs[0].unseen = true;
        clear_active_unseen(&mut workspace, true);
        assert!(!workspace.tabs[0].unseen);
    }

    #[test]
    fn leaving_waiting_clears_unseen_and_idle_clears_last_turn() {
        let mut tab = tab();
        tab.set_status(Waiting);
        tab.unseen = true;
        tab.last_turn = Some(Duration::from_secs(12));
        clear_turn_markers(&mut tab, Active);
        assert!(!tab.unseen);
        assert_eq!(tab.last_turn, Some(Duration::from_secs(12)));
        clear_turn_markers(&mut tab, Idle);
        assert_eq!(tab.last_turn, None);
    }

    #[test]
    fn short_turn_does_not_set_unseen_or_duration() {
        let mut tab = tab();
        record_turn_end(&mut tab, MIN_TURN - Duration::from_nanos(1), true, false, false);
        assert!(!tab.unseen);
        assert_eq!(tab.last_turn, None);
    }

    #[test]
    fn late_needs_you_upgrade_preserves_the_waiting_turn_duration() {
        let mut tab = tab();
        tab.set_status(Waiting);
        tab.last_turn = Some(Duration::from_secs(12));
        record_turn_end(&mut tab, Duration::from_secs(13), false, true, false);
        assert_eq!(tab.last_turn, Some(Duration::from_secs(12)));
        assert!(tab.unseen);
    }

    #[test]
    fn formats_turn_durations_for_sidebar_and_inbox() {
        assert_eq!(format_turn_duration(Duration::ZERO), None);
        assert_eq!(format_turn_duration(Duration::from_millis(999)), None);
        assert_eq!(format_turn_duration(Duration::from_secs(12)).as_deref(), Some("12s"));
        assert_eq!(format_turn_duration(Duration::from_secs(240)).as_deref(), Some("4m"));
        assert_eq!(format_turn_duration(Duration::from_secs(252)).as_deref(), Some("4m 12s"));
        assert_eq!(format_turn_duration(Duration::from_secs(3900)).as_deref(), Some("1h 05m"));
    }

    #[test]
    fn active_guess_busy_timeout_is_some_only_while_active() {
        let mut tracker = StatusTracker::default();
        let mut t = tab();
        t.detected = Some("antigravity".into());
        t.set_status(Active);
        let mut ws = crate::layout::tests::bare(&[("Antigravity", false)]);
        ws.tabs[0] = t;
        let cfg = Config::default();
        let mut inbox = Inbox::default();
        let ev = tracker.tick(&mut ws, &cfg, true, Language::En, &mut inbox);
        assert_eq!(ev.next_timeout_in, None);
    }

    #[test]
    fn antigravity_osc_working_to_idle_emits_turn_events() {
        let started = next_status(
            Idle,
            Signals {
                reported: Some(true),
                ..Signals::default()
            },
        );
        assert_eq!(started, Active);
        let ended = next_status(
            Active,
            Signals {
                reported: Some(false),
                ..Signals::default()
            },
        );
        assert_eq!(ended, Waiting);
        assert!(waiting_event(Active, Waiting, false, None).is_some());
    }

    #[test]
    fn in_app_toasts_setting_controls_overlay_independently_of_os_notifications() {
        assert!(!should_show_in_app_toast(false, true));
        assert!(!should_show_in_app_toast(true, false));
        assert!(should_show_in_app_toast(true, true));
        let (inbox, os_toast) = agent_finish_notify(FinishNotify {
            waiting: true,
            notify_ok: true,
            real_turn: true,
            long_enough: true,
            notify_agent_waiting: true,
            notify_long_job_finished: true,
            notifications: true,
            window_focused: false,
            tab_active: true,
            notify_only_unfocused: true,
        });
        assert!(inbox);
        assert!(os_toast, "OS toast stays governed by notification settings");
    }
}
