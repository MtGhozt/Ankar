use crate::shell::ShellProfile;
use crate::terminal::{BlockedKind, TerminalSession};
use egui::Context;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitDir {
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug)]
pub enum LayoutNode {
    Leaf(u64),
    Split {
        direction: SplitDir,
        ratio: f32,
        first: Box<LayoutNode>,
        second: Box<LayoutNode>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionStatus {
    /// Started, has not worked yet.
    Idle,
    /// Working.
    Active,
    /// Worked and finished: waiting on Matias.
    Waiting,
    Finished,
}

pub struct Tab {
    pub id: u64,
    pub title: String,
    /// Set by double-click rename. Wins over session name and shell/OSC titles.
    /// `None` (or empty) keeps automatic naming, which keeps updating.
    pub custom_title: Option<String>,
    pub profile_id: String,
    pub cwd: Option<PathBuf>,
    pub layout: LayoutNode,
    pub sessions: HashMap<u64, TerminalSession>,
    pub focused_pane: u64,
    pub command: Option<String>,
    /// Executable used to spawn a launcher/command tab (for restore without re-wrapping).
    pub program: Option<String>,
    pub args: Vec<String>,
    pub session_name: String,
    pub pinned: bool,
    pub project_key: String,
    pub status: SessionStatus,
    pub needs_you: bool,
    pub blocked_kind: BlockedKind,
    pub unseen: bool,
    pub last_turn: Option<Duration>,
    /// Last non-cwd OSC title (agent activity line).
    pub activity: Option<String>,
    pub exit_code: Option<i32>,
    pub status_changed_at: Instant,
    /// Status before the last change; drives the status-dot and footer morphs.
    pub prev_status: SessionStatus,
    /// Real agent id/name (e.g. `opencode`), kept separate from the tab title.
    pub agent: Option<String>,
    /// Saved session id passed when resuming from sidebar history.
    pub resumed_session_id: Option<String>,
    /// Current agent session's real title (not saved as `custom_title`).
    pub session_title: Option<String>,
    /// Launcher name of the agent a plain terminal is running right now (see `procs`). Not saved.
    pub detected: Option<String>,
    /// A shell in this tab is running a command (child process), from the last `procs` probe.
    pub busy_child: bool,
    /// Pane id filling the tab terminal area while split zoom is active (`None` when normal).
    pub zoomed_pane: Option<u64>,
    /// Panes whose ConPTY spawn is still running or failed off the UI thread.
    pub pending_panes: HashMap<u64, PaneSpawnState>,
    /// Per-pane launch info when a pane differs from its tab (splits of agent tabs, restored leaves).
    pub pane_launch: HashMap<u64, PaneLaunch>,
}

/// How one pane was launched when it differs from its tab.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaneLaunch {
    pub profile_id: String,
    pub cwd: Option<PathBuf>,
    pub command: Option<String>,
    pub program: Option<String>,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneSpawnState {
    Starting,
    Failed(String),
}

pub enum SpawnOutcome {
    Ready(Box<TerminalSession>),
    Failed(String),
}

pub struct SpawnResult {
    pub tab_id: u64,
    pub pane_id: u64,
    pub launch_label: Option<String>,
    pub outcome: SpawnOutcome,
}

/// Startup forces a pin when the session name is still in config. It never clears one.
pub fn apply_config_pins(tabs: &mut [Tab], pinned_sessions: &[String]) {
    for tab in tabs {
        if pinned_sessions.iter().any(|name| name == &tab.session_name) {
            tab.pinned = true;
        }
    }
}

/// Terminal tab index for the file viewer while Home is focused (`None` → open a new tab).
pub fn home_file_viewer_tab_index(tab_count: usize, active_tab: usize) -> Option<usize> {
    if tab_count == 0 {
        None
    } else {
        Some(active_tab.min(tab_count - 1))
    }
}

pub fn new_session_cwd(active: Option<&std::path::Path>) -> PathBuf {
    active
        .filter(|p| p.is_dir())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\"))
}

/// A tab's last status change, for short transition animations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatusChange {
    pub from: SessionStatus,
    pub to: SessionStatus,
    pub secs: f32,
}

impl Tab {
    pub fn needs_you_now(&self) -> bool {
        self.status == SessionStatus::Waiting && self.needs_you
    }

    /// Records `prev_status` and the change time only when the status really changes.
    pub fn set_status(&mut self, status: SessionStatus) {
        if self.status != status {
            self.prev_status = self.status;
            self.status = status;
            self.status_changed_at = Instant::now();
        }
    }

    pub fn status_change(&self, now: Instant) -> StatusChange {
        StatusChange {
            from: self.prev_status,
            to: self.status,
            secs: now.saturating_duration_since(self.status_changed_at).as_secs_f32(),
        }
    }

    /// Name for the tab and the sidebar row: hand-typed title, current session title,
    /// detected agent, session name, profile, then Terminal.
    pub fn shown_name(&self) -> &str {
        if let Some(custom) = self.custom_title.as_deref().filter(|s| !s.is_empty()) {
            return custom;
        }
        if let Some(st) = self.session_title.as_deref().filter(|s| !s.is_empty()) {
            return st;
        }
        if let Some(d) = self.detected.as_deref().filter(|s| !s.is_empty()) {
            return d;
        }
        if !self.session_name.is_empty() {
            return &self.session_name;
        }
        if !self.title.is_empty() {
            return &self.title;
        }
        "Terminal"
    }

    /// Tab-bar label. A custom title wins; otherwise the automatic name.
    pub fn bar_title(&self) -> &str {
        self.shown_name()
    }

    /// Apply a confirmed session id (and optional real title) to this tab.
    /// Returns `true` when the tab switched from a previous session id to a different one.
    pub fn apply_session_update(
        &mut self,
        agent: crate::agent_history::HistoryAgent,
        new_id: String,
        new_title: Option<String>,
    ) -> bool {
        let switched = self
            .resumed_session_id
            .as_deref()
            .is_some_and(|old| old != new_id);
        self.resumed_session_id = Some(new_id);
        let clean_title = new_title.and_then(|t| {
            let trimmed = t.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        });
        if switched || clean_title.is_some() {
            self.session_title = clean_title;
        }
        if self.custom_title.as_deref().filter(|s| !s.is_empty()).is_none() {
            let label = self
                .session_title
                .clone()
                .unwrap_or_else(|| agent.display_name().to_string());
            self.session_name = label.clone();
            self.title = label;
        }
        if switched {
            self.unseen = false;
            self.last_turn = None;
            self.needs_you = false;
            self.blocked_kind = BlockedKind::Other;
            self.activity = None;
            self.status_changed_at = Instant::now();
            if self.status == SessionStatus::Waiting {
                self.status = SessionStatus::Idle;
                self.prev_status = SessionStatus::Idle;
            }
        }
        switched
    }

    /// Clear a stale `custom_title` created by pre-prompt-95 resumed tabs when it still
    /// equals the old session's title. Genuine hand-typed renames are left untouched.
    pub fn clear_stale_resumed_custom_title(&mut self, old_session_title: Option<&str>) -> bool {
        if self.resumed_session_id.is_none() {
            return false;
        }
        let Some(ct) = self.custom_title.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            return false;
        };
        let Some(ot) = old_session_title.map(str::trim).filter(|s| !s.is_empty()) else {
            return false;
        };
        if ct != ot {
            return false;
        }
        let kept = ct.to_string();
        if self.session_title.as_deref().filter(|s| !s.is_empty()).is_none() {
            self.session_title = Some(kept);
        }
        self.custom_title = None;
        true
    }

    /// Keep a command-launched agent tab's saved launch args in sync with its tracked session id
    /// so restarting Ankar resumes the current conversation instead of opening a blank one.
    pub fn sync_resume_launch(
        &mut self,
        agent: crate::agent_history::HistoryAgent,
        pane_id: u64,
        session_id: &str,
        config: &crate::config::Config,
    ) -> bool {
        if self.profile_id != "command" {
            return false;
        }
        let Some(prog) = self.program.as_deref().filter(|p| !p.is_empty()) else {
            return false;
        };
        if self
            .agent
            .as_deref()
            .and_then(crate::agent_history::HistoryAgent::from_name)
            != Some(agent)
        {
            return false;
        }
        if self.args.iter().any(|a| a.eq_ignore_ascii_case("-NoExit")) {
            return false;
        }
        let Some((_cmd, script)) =
            crate::agent_history::resume_powershell_script(agent, session_id, config)
        else {
            return false;
        };
        let new_args = vec!["-NoLogo".into(), "-Command".into(), script];
        let mut changed = false;
        if self.args != new_args {
            self.args = new_args.clone();
            self.command = Some(format!("{prog} {}", new_args.join(" ")));
            changed = true;
        }
        if let Some(launch) = self.pane_launch.get_mut(&pane_id) {
            if launch.profile_id == "command"
                && !launch.args.iter().any(|a| a.eq_ignore_ascii_case("-NoExit"))
                && launch.args != new_args
            {
                if let Some(lp) = launch.program.as_deref().filter(|p| !p.is_empty()) {
                    launch.args = new_args.clone();
                    launch.command = Some(format!("{lp} {}", new_args.join(" ")));
                    changed = true;
                }
            }
        }
        changed
    }

    /// Immediately clear the tracked conversation when the user submits `/new` or `/clear`,
    /// resetting the tab title to the agent's display name (unless hand-renamed) and reverting
    /// command-launched agent args back to the plain launcher until the new session id is known.
    pub fn reset_agent_session(
        &mut self,
        agent: crate::agent_history::HistoryAgent,
        pane_id: u64,
        old_session_title: Option<&str>,
        config: &crate::config::Config,
    ) {
        self.clear_stale_resumed_custom_title(old_session_title);
        self.resumed_session_id = None;
        self.session_title = None;
        if self.custom_title.as_deref().filter(|s| !s.is_empty()).is_none() {
            let label = agent.display_name().to_string();
            self.session_name = label.clone();
            self.title = label;
        }
        self.unseen = false;
        self.last_turn = None;
        self.needs_you = false;
        self.blocked_kind = BlockedKind::Other;
        self.activity = None;
        self.status_changed_at = Instant::now();
        if self.status == SessionStatus::Waiting {
            self.status = SessionStatus::Idle;
            self.prev_status = SessionStatus::Idle;
        }
        if self.profile_id == "command"
            && self
                .agent
                .as_deref()
                .and_then(crate::agent_history::HistoryAgent::from_name)
                == Some(agent)
            && !self.args.iter().any(|a| a.eq_ignore_ascii_case("-NoExit"))
        {
            if let Some(prog) = self.program.as_deref().filter(|p| !p.is_empty()) {
                let cmd = crate::agent_history::resolve_resume_command(agent, config);
                let script = crate::launchers::launcher_powershell_script(&cmd, &[]);
                let plain_args = vec!["-NoLogo".into(), "-Command".into(), script];
                self.args = plain_args.clone();
                self.command = Some(format!("{prog} {}", plain_args.join(" ")));
                if let Some(launch) = self.pane_launch.get_mut(&pane_id) {
                    if launch.profile_id == "command"
                        && !launch.args.iter().any(|a| a.eq_ignore_ascii_case("-NoExit"))
                    {
                        if let Some(lp) = launch.program.as_deref().filter(|p| !p.is_empty()) {
                            launch.args = plain_args.clone();
                            launch.command = Some(format!("{lp} {}", plain_args.join(" ")));
                        }
                    }
                }
            }
        }
    }

    pub fn toggle_pane_zoom(&mut self) {
        let pane_count = collect_leaves(&self.layout).len();
        self.zoomed_pane = pane_zoom_toggle(self.zoomed_pane, self.focused_pane, pane_count);
    }
}

pub fn pane_zoom_toggle(current: Option<u64>, focused: u64, pane_count: usize) -> Option<u64> {
    if pane_count <= 1 {
        return None;
    }
    if current == Some(focused) {
        None
    } else {
        Some(focused)
    }
}

pub fn pane_zoom_after_focus_change(
    zoomed: Option<u64>,
    old_focus: u64,
    new_focus: u64,
) -> Option<u64> {
    if zoomed.is_some() && old_focus != new_focus {
        None
    } else {
        zoomed
    }
}

pub fn pane_zoom_after_close(zoomed: Option<u64>, closed_pane: u64) -> Option<u64> {
    if zoomed == Some(closed_pane) {
        None
    } else {
        zoomed
    }
}

pub fn pane_zoom_after_split(_zoomed: Option<u64>) -> Option<u64> {
    None
}

/// Where a drag from `from` lands. `pinned` is left-to-right; pinned tabs are a prefix.
/// The result stays inside that tab's group, so the pinned block stays on the left.
pub fn reorder_tab(pinned: &[bool], from: usize, to: usize) -> usize {
    let n = pinned.len();
    if n == 0 || from >= n {
        return from;
    }
    let to = to.min(n - 1);
    let pinned_count = pinned.iter().take_while(|p| **p).count();
    if pinned[from] {
        to.min(pinned_count.saturating_sub(1))
    } else {
        to.max(pinned_count)
    }
}

fn spawn_wsl_discovery(ctx: &Context) -> std::sync::mpsc::Receiver<Vec<ShellProfile>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("wsl-profiles".into()).spawn(move || {
        if tx.send(crate::shell::wsl_profiles()).is_ok() {
            ctx.request_repaint();
        }
    });
    if let Err(e) = spawned {
        log::warn!("WSL discovery thread failed to start: {e}");
    }
    rx
}

pub struct Workspace {
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
    /// Home sits beside the tabs. It is not a `Tab`, so save, pin, archive, and spawn skip it.
    pub showing_home: bool,
    pub next_id: u64,
    pub profiles: Vec<ShellProfile>,
    /// WSL distro discovery running off the UI thread; merged by `poll_profiles`.
    pub pending_profiles: Option<std::sync::mpsc::Receiver<Vec<ShellProfile>>>,
    pub term_spawn: crate::config::TermSpawnOpts,
    /// Structural changes since last successful persist.
    pub dirty: bool,
    /// Sessions file was corrupt — do not overwrite until the user changes something.
    pub skip_save_until_dirty: bool,
    pub last_autosave: std::time::Instant,
    pub new_tab_placement: crate::config::NewTabPlacement,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) spawn_tx: std::sync::mpsc::Sender<SpawnResult>,
    pub(crate) spawn_rx: std::sync::mpsc::Receiver<SpawnResult>,
}

impl Workspace {
    /// `initial_cwd` is the first shell's directory when nothing was restored.
    /// The bool is true when saved tabs were loaded (pinned tabs included).
    /// The final `Vec<String>` is expanded project group keys from `sessions.json`.
    #[allow(clippy::type_complexity)]
    pub fn new(
        ctx: &Context,
        config: &crate::config::Config,
        term_spawn: crate::config::TermSpawnOpts,
        default_shell: &str,
        initial_cwd: Option<PathBuf>,
        restore_sessions: bool,
        new_tab_placement: crate::config::NewTabPlacement,
    ) -> anyhow::Result<(
        Self,
        Vec<crate::persist::ArchivedSession>,
        Vec<crate::persist::DeferredSpawn>,
        bool,
        Vec<String>,
    )> {
        let profiles = crate::shell::list_profiles();
        let (tabs, active_tab, archived, next_id, corrupt, deferred, expanded_projects) =
            crate::persist::load_workspace(ctx, &profiles, config, &term_spawn, restore_sessions)
                .unwrap_or_else(|e| {
                    log::warn!("session restore failed: {e}");
                    (Vec::new(), 0, Vec::new(), 1, false, Vec::new(), Vec::new())
                });
        let had_saved_tabs = !tabs.is_empty();
        let (spawn_tx, spawn_rx) = std::sync::mpsc::channel();
        let mut ws = Self {
            tabs,
            active_tab,
            showing_home: false,
            next_id,
            profiles,
            pending_profiles: Some(spawn_wsl_discovery(ctx)),
            term_spawn,
            dirty: false,
            skip_save_until_dirty: corrupt,
            last_autosave: std::time::Instant::now(),
            new_tab_placement,
            spawn_tx,
            spawn_rx,
        };
        let mut hidden_deferred = Vec::new();
        for item in deferred {
            if item.immediate {
                ws.enqueue_spawn(
                    ctx,
                    item.tab_id,
                    item.pane_id,
                    item.program,
                    item.args,
                    item.cwd,
                    None,
                );
            } else {
                hidden_deferred.push(item);
            }
        }
        if ws.tabs.is_empty() {
            let profile = crate::shell::resolve_runnable_profile(
                &ws.profiles,
                default_shell,
                crate::shell::program_exists,
            );
            ws.open_tab(ctx, &profile, initial_cwd)?;
            if !corrupt {
                ws.dirty = false;
            }
        }
        Ok((ws, archived, hidden_deferred, had_saved_tabs, expanded_projects))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn enqueue_spawn(
        &mut self,
        ctx: &Context,
        tab_id: u64,
        pane_id: u64,
        program: String,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        launch_label: Option<String>,
    ) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.pending_panes.insert(pane_id, PaneSpawnState::Starting);
        }
        let tx = self.spawn_tx.clone();
        let ctx_worker = ctx.clone();
        let opts = self.term_spawn.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("ankar-spawn-{pane_id}"))
            .spawn(move || {
                let outcome = match TerminalSession::spawn(
                    pane_id,
                    ctx_worker.clone(),
                    &program,
                    &args,
                    cwd,
                    opts.scrollback_lines,
                    opts.cursor_shape,
                    opts.cursor_blink,
                    &opts.accent,
                    opts.shell_integration,
                ) {
                    Ok(session) => SpawnOutcome::Ready(Box::new(session)),
                    Err(e) => SpawnOutcome::Failed(e.to_string()),
                };
                let _ = tx.send(SpawnResult {
                    tab_id,
                    pane_id,
                    launch_label,
                    outcome,
                });
                ctx_worker.request_repaint();
            });
        if let Err(e) = spawned {
            self.attach_spawn_failed(tab_id, pane_id, e.to_string());
        }
    }

    /// Applies one completed background spawn. If the tab or pane closed before arrival,
    /// drops `Ready(session)` immediately so the child process is torn down with zero leaks.
    pub fn apply_spawn_result(&mut self, res: SpawnResult) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == res.tab_id) else {
            return false;
        };
        if !collect_leaves(&tab.layout).contains(&res.pane_id) {
            tab.pending_panes.remove(&res.pane_id);
            return false;
        }
        match res.outcome {
            SpawnOutcome::Ready(mut session) => {
                tab.pending_panes.remove(&res.pane_id);
                if !tab.sessions.contains_key(&res.pane_id) {
                    if let Some(label) = res.launch_label {
                        session.mark_launch(&label);
                    }
                    if let Some(id) = tab.resumed_session_id.clone() {
                        session.set_resolved_session_id(Some(id));
                    }
                    tab.sessions.insert(res.pane_id, *session);
                }
            }
            SpawnOutcome::Failed(msg) => {
                tab.pending_panes
                    .insert(res.pane_id, PaneSpawnState::Failed(msg));
            }
        }
        true
    }

    pub fn poll_spawns(&mut self) -> bool {
        let mut any = false;
        while let Ok(res) = self.spawn_rx.try_recv() {
            any |= self.apply_spawn_result(res);
        }
        any
    }

    pub fn attach_spawn_failed(&mut self, tab_id: u64, pane_id: u64, err: String) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        if !collect_leaves(&tab.layout).contains(&pane_id) {
            return;
        }
        tab.pending_panes.insert(pane_id, PaneSpawnState::Failed(err));
    }

    /// A console that finished spawning off the UI thread. A tab or pane the user already
    /// closed drops the session (its Drop tears the PTY down). Arrival is not a user edit.
    pub fn attach_restored(&mut self, tab_id: u64, pane_id: u64, session: TerminalSession) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        tab.pending_panes.remove(&pane_id);
        if !collect_leaves(&tab.layout).contains(&pane_id) || tab.sessions.contains_key(&pane_id) {
            return;
        }
        if let Some(id) = tab.resumed_session_id.clone() {
            session.set_resolved_session_id(Some(id));
        }
        tab.sessions.insert(pane_id, session);
    }

    /// Moves any exited pane flagged for restart off the UI thread with the current `term_spawn`.
    pub fn restart_requested_panes(&mut self, ctx: &Context) {
        let mut jobs = Vec::new();
        for tab in &mut self.tabs {
            let ids: Vec<u64> = tab
                .sessions
                .iter_mut()
                .filter_map(|(&pane_id, s)| s.take_restart_request().then_some(pane_id))
                .collect();
            for pane_id in ids {
                if let Some(old) = tab.sessions.remove(&pane_id) {
                    let cwd = old
                        .cwd()
                        .filter(|p| p.is_dir())
                        .or_else(|| Some(old.launch_cwd().to_path_buf()));
                    jobs.push((
                        tab.id,
                        pane_id,
                        old.program().to_string(),
                        old.args().to_vec(),
                        cwd,
                    ));
                }
            }
        }
        for (tab_id, pane_id, program, args, cwd) in jobs {
            self.enqueue_spawn(ctx, tab_id, pane_id, program, args, cwd, None);
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn next_waiting_agent(&self) -> Option<usize> {
        let count = self.tabs.len();
        if count == 0 {
            return None;
        }
        let active = self.active_tab % count;
        let steps = if self.showing_home { count } else { count - 1 };
        let mut candidates = (1..=steps).map(|step| (active + step) % count);
        candidates
            .clone()
            .find(|&i| self.tabs[i].needs_you_now())
            .or_else(|| candidates.find(|&i| self.tabs[i].status == SessionStatus::Waiting && self.tabs[i].unseen))
    }

    pub fn should_persist(&self) -> bool {
        !self.skip_save_until_dirty || self.dirty
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Index for a new tab: after the active one or at the end, never left of a pinned tab.
    fn new_tab_index(&self) -> usize {
        let pinned = self.tabs.iter().filter(|t| t.pinned).count();
        match self.new_tab_placement {
            crate::config::NewTabPlacement::AfterCurrent => {
                (self.active_tab + 1).min(self.tabs.len()).max(pinned)
            }
            crate::config::NewTabPlacement::AtEnd => self.tabs.len(),
        }
    }

    /// Profile `id`, falling back to PowerShell or cmd when its program is missing.
    pub fn runnable_profile(&self, id: &str) -> ShellProfile {
        crate::shell::resolve_runnable_profile(&self.profiles, id, crate::shell::program_exists)
    }

    /// Folder for a new tab per Settings → New tab directory.
    pub fn new_tab_cwd(&self, config: &crate::config::Config) -> PathBuf {
        let home = dirs::home_dir();
        let active = self.active_tab().and_then(|t| t.cwd.as_deref());
        crate::settings_logic::resolve_new_tab_cwd(
            config.new_tab_directory,
            active,
            home.as_deref(),
            &config.new_tab_custom_path,
        )
    }

    pub fn open_tab(
        &mut self,
        ctx: &Context,
        profile: &ShellProfile,
        cwd: Option<PathBuf>,
    ) -> anyhow::Result<u64> {
        let cwd = cwd.or_else(dirs::home_dir);
        let pane_id = self.alloc_id();
        let tab_id = self.alloc_id();
        let mut pending_panes = HashMap::new();
        pending_panes.insert(pane_id, PaneSpawnState::Starting);
        let project_key = crate::persist::project_key_for(cwd.as_ref());
        let session_name = crate::persist::project_name(cwd.as_ref());
        let tab = Tab {
            id: tab_id,
            title: profile.name.clone(),
            custom_title: None,
            profile_id: profile.id.clone(),
            cwd: cwd.clone(),
            layout: LayoutNode::Leaf(pane_id),
            sessions: HashMap::new(),
            focused_pane: pane_id,
            command: None,
            program: None,
            args: Vec::new(),
            session_name,
            pinned: false,
            project_key,
            status: SessionStatus::Idle,
            needs_you: false,
            blocked_kind: BlockedKind::Other,
            unseen: false,
            last_turn: None,
            activity: None,
            exit_code: None,
            status_changed_at: Instant::now(),
            prev_status: SessionStatus::Idle,
            agent: None,
            resumed_session_id: None,
            session_title: None,
            detected: None,
            busy_child: false,
            zoomed_pane: None,
            pending_panes,
            pane_launch: HashMap::new(),
        };
        let insert_at = self.new_tab_index();
        self.tabs.insert(insert_at, tab);
        self.active_tab = insert_at;
        self.showing_home = false;
        self.mark_dirty();
        self.enqueue_spawn(
            ctx,
            tab_id,
            pane_id,
            profile.program.clone(),
            profile.args.clone(),
            cwd,
            None,
        );
        Ok(tab_id)
    }

    /// The "New session" action (sidebar button and Ctrl+Shift+T): configured shell, in the
    /// active tab's folder.
    pub fn new_session(&mut self, ctx: &Context, profile: &ShellProfile, config: &crate::config::Config) {
        let cwd = self.new_tab_cwd(config);
        self.new_session_in(ctx, cwd, profile);
    }

    pub fn new_session_in(&mut self, ctx: &Context, cwd: PathBuf, profile: &ShellProfile) {
        if let Err(e) = self.open_tab(ctx, profile, Some(cwd)) {
            log::warn!("new session failed: {e}");
        }
    }

    pub fn open_command_tab(
        &mut self,
        ctx: &Context,
        name: &str,
        program: &str,
        args: &[String],
        cwd: Option<PathBuf>,
    ) -> anyhow::Result<u64> {
        let pane_id = self.alloc_id();
        let tab_id = self.alloc_id();
        let mut pending_panes = HashMap::new();
        pending_panes.insert(pane_id, PaneSpawnState::Starting);
        let project_key = crate::persist::project_key_for(cwd.as_ref());
        let cmd_display = std::iter::once(program.to_string())
            .chain(args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ");
        let insert_at = self.new_tab_index();
        self.tabs.insert(insert_at, Tab {
            id: tab_id,
            title: name.to_string(),
            custom_title: None,
            profile_id: "command".into(),
            cwd: cwd.clone(),
            layout: LayoutNode::Leaf(pane_id),
            sessions: HashMap::new(),
            focused_pane: pane_id,
            command: Some(cmd_display),
            program: Some(program.to_string()),
            args: args.to_vec(),
            session_name: name.to_string(),
            pinned: false,
            project_key,
            status: SessionStatus::Idle,
            needs_you: false,
            blocked_kind: BlockedKind::Other,
            unseen: false,
            last_turn: None,
            activity: None,
            exit_code: None,
            status_changed_at: Instant::now(),
            prev_status: SessionStatus::Idle,
            agent: None,
            resumed_session_id: None,
            session_title: None,
            detected: None,
            busy_child: false,
            zoomed_pane: None,
            pending_panes,
            pane_launch: HashMap::new(),
        });
        self.active_tab = insert_at;
        self.showing_home = false;
        self.mark_dirty();
        self.enqueue_spawn(
            ctx,
            tab_id,
            pane_id,
            program.to_string(),
            args.to_vec(),
            cwd,
            Some(name.to_string()),
        );
        Ok(tab_id)
    }

    pub fn toggle_pane_zoom_active(&mut self) {
        if self.showing_home {
            return;
        }
        if let Some(tab) = self.active_tab_mut() {
            tab.toggle_pane_zoom();
        }
    }

    /// Flips pin, keeps `pinned_sessions` in step with the flag, and parks the tab
    /// in the left pinned group (or just after it, when unpinned).
    pub fn toggle_pin(&mut self, index: usize, pinned_sessions: &mut Vec<String>) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let pinned = !tab.pinned;
        let name = tab.session_name.clone();
        let dest = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, t)| *i != index && t.pinned)
            .count();
        self.tabs[index].pinned = pinned;
        if pinned {
            if !pinned_sessions.iter().any(|s| s == &name) {
                pinned_sessions.push(name);
            }
        } else {
            pinned_sessions.retain(|s| s != &name);
        }
        self.move_tab(index, dest);
        self.mark_dirty();
    }

    pub fn toggle_pin_active(&mut self, pinned_sessions: &mut Vec<String>) {
        self.toggle_pin(self.active_tab, pinned_sessions);
    }

    /// Moves a tab to index `to` in the list after `from` is removed.
    /// A move that would put an unpinned tab left of a pinned one is left unchanged.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() {
            return;
        }
        let active_id = self.tabs.get(self.active_tab).map(|t| t.id);
        let tab = self.tabs.remove(from);
        let pinned_left = self.tabs.iter().filter(|t| t.pinned).count();
        let to = to.min(self.tabs.len());
        let legal = if tab.pinned {
            to <= pinned_left
        } else {
            to >= pinned_left
        };
        let dest = if legal { to } else { from.min(self.tabs.len()) };
        self.tabs.insert(dest, tab);
        if let Some(id) = active_id {
            if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                self.active_tab = i;
            }
        }
        if legal && dest != from {
            self.mark_dirty();
        }
    }

    /// Closes one tab. A pinned tab stays until it is unpinned.
    pub fn close_tab(&mut self, index: usize) -> bool {
        let Some(tab) = self.tabs.get(index) else {
            return false;
        };
        if tab.pinned {
            return false;
        }
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.focus_home_if_no_tabs();
        } else if index < self.active_tab {
            self.active_tab -= 1;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        self.mark_dirty();
        true
    }

    /// Closes one tab by stable tab id. Returns true if it was removed.
    pub fn close_tab_by_id(&mut self, tab_id: u64) -> bool {
        let Some(index) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return false;
        };
        self.close_tab(index)
    }

    /// Closes one pane by stable `(tab_id, pane_id)`. If it is the last pane in the tab,
    /// closes the tab (respecting `pinned`).
    pub fn close_pane_by_id(&mut self, tab_id: u64, pane_id: u64) -> bool {
        let Some(index) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return false;
        };
        if collect_leaves(&self.tabs[index].layout).len() <= 1 {
            return self.close_tab(index);
        }
        let changed = {
            let tab = &mut self.tabs[index];
            let Some((new_layout, sibling)) = collapse_leaf(&tab.layout, pane_id) else {
                return false;
            };
            tab.layout = new_layout;
            tab.sessions.remove(&pane_id);
            tab.pending_panes.remove(&pane_id);
            tab.pane_launch.remove(&pane_id);
            if tab.focused_pane == pane_id {
                tab.focused_pane = sibling;
            }
            tab.zoomed_pane = pane_zoom_after_close(tab.zoomed_pane, pane_id);
            true
        };
        if changed {
            self.mark_dirty();
        }
        changed
    }

    #[allow(dead_code)]
    pub fn close_active_tab(&mut self) {
        self.close_tab(self.active_tab);
    }

    /// Last PTY tab closed: show Home. Does not spawn a shell.
    pub fn focus_home_if_no_tabs(&mut self) {
        if self.tabs.is_empty() {
            self.showing_home = true;
            self.active_tab = 0;
        }
    }

    /// Ctrl+Shift+W. Ignored while Home is focused, so Home cannot be closed.
    #[allow(dead_code)]
    pub fn close_shortcut(&mut self) {
        if self.showing_home {
            return;
        }
        if self.close_focused_pane() {
            self.close_active_tab();
        }
    }

    /// Drops unpinned tabs other than the active one. Pinned tabs stay.
    /// No control calls this yet; the tests lock the rule.
    #[allow(dead_code)]
    pub fn close_other_tabs(&mut self) {
        let Some(active_id) = self.tabs.get(self.active_tab).map(|t| t.id) else {
            return;
        };
        let before = self.tabs.len();
        self.tabs.retain(|t| t.pinned || t.id == active_id);
        if self.tabs.len() == before {
            return;
        }
        self.active_tab = self
            .tabs
            .iter()
            .position(|t| t.id == active_id)
            .unwrap_or(0);
        self.mark_dirty();
    }

    /// Stable: pinned tabs first, previous order kept inside each group.
    pub fn group_pinned_left(&mut self) {
        let active_id = self.tabs.get(self.active_tab).map(|t| t.id);
        let before: Vec<u64> = self.tabs.iter().map(|t| t.id).collect();
        self.tabs.sort_by_key(|t| !t.pinned);
        if let Some(id) = active_id {
            if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                self.active_tab = i;
            }
        }
        if self.tabs.iter().map(|t| t.id).ne(before.iter().copied()) {
            self.mark_dirty();
        }
    }

    /// Live drag reorder. Pins stay in the left group. Marks dirty when the order changes.
    pub fn reorder_tabs(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() {
            return;
        }
        let pins: Vec<bool> = self.tabs.iter().map(|t| t.pinned).collect();
        let dest = reorder_tab(&pins, from, to);
        if dest == from {
            return;
        }
        let active_id = self.tabs.get(self.active_tab).map(|t| t.id);
        let tab = self.tabs.remove(from);
        self.tabs.insert(dest, tab);
        if let Some(id) = active_id {
            if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                self.active_tab = i;
            }
        }
        self.mark_dirty();
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active_tab)
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active_tab)
    }

    pub fn profile_by_id(&self, id: &str) -> ShellProfile {
        crate::shell::profile_for_id(&self.profiles, id)
    }

    /// Appends WSL profiles once discovery finishes. Cheap when nothing is pending.
    pub fn poll_profiles(&mut self) {
        let Some(rx) = &self.pending_profiles else {
            return;
        };
        match rx.try_recv() {
            Ok(found) => {
                self.profiles.extend(found);
                self.pending_profiles = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.pending_profiles = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    pub fn split_focused(
        &mut self,
        ctx: &Context,
        direction: SplitDir,
        default_shell: &str,
    ) -> anyhow::Result<()> {
        let (tab_id, profile_id, cwd, focused, is_command) = {
            let tab = self
                .active_tab_mut()
                .ok_or_else(|| anyhow::anyhow!("no tab"))?;
            (
                tab.id,
                tab.profile_id.clone(),
                tab.cwd.clone(),
                tab.focused_pane,
                tab.program.is_some() || tab.command.is_some(),
            )
        };
        let profile = if is_command {
            self.runnable_profile(default_shell)
        } else {
            self.runnable_profile(&profile_id)
        };
        let new_id = self.alloc_id();

        let tab = self
            .active_tab_mut()
            .ok_or_else(|| anyhow::anyhow!("no tab"))?;
        if !split_leaf(&mut tab.layout, focused, new_id, direction) {
            anyhow::bail!("focused pane not found");
        }
        tab.pending_panes.insert(new_id, PaneSpawnState::Starting);
        tab.pane_launch.insert(
            new_id,
            PaneLaunch {
                profile_id: profile.id.clone(),
                cwd: cwd.clone(),
                ..Default::default()
            },
        );
        tab.focused_pane = new_id;
        tab.zoomed_pane = pane_zoom_after_split(tab.zoomed_pane);
        self.mark_dirty();
        self.enqueue_spawn(
            ctx,
            tab_id,
            new_id,
            profile.program,
            profile.args,
            cwd,
            None,
        );
        Ok(())
    }

    pub fn focus_next_pane(&mut self) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let ids = collect_leaves(&tab.layout);
        if ids.is_empty() {
            return;
        }
        let old = tab.focused_pane;
        let pos = ids
            .iter()
            .position(|id| *id == tab.focused_pane)
            .unwrap_or(0);
        tab.focused_pane = ids[(pos + 1) % ids.len()];
        tab.zoomed_pane = pane_zoom_after_focus_change(tab.zoomed_pane, old, tab.focused_pane);
    }

    pub fn focus_prev_pane(&mut self) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let ids = collect_leaves(&tab.layout);
        if ids.is_empty() {
            return;
        }
        let old = tab.focused_pane;
        let pos = ids
            .iter()
            .position(|id| *id == tab.focused_pane)
            .unwrap_or(0);
        tab.focused_pane = ids[(pos + ids.len() - 1) % ids.len()];
        tab.zoomed_pane = pane_zoom_after_focus_change(tab.zoomed_pane, old, tab.focused_pane);
    }

    /// Returns true if the whole tab should be closed (only one pane left).
    #[allow(dead_code)]
    pub fn close_focused_pane(&mut self) -> bool {
        {
            let Some(tab) = self.active_tab_mut() else {
                return false;
            };
            if matches!(tab.layout, LayoutNode::Leaf(_)) {
                return true;
            }
            let focused = tab.focused_pane;
            let zoomed = tab.zoomed_pane;
            if let Some((new_layout, sibling)) = collapse_leaf(&tab.layout, focused) {
                tab.layout = new_layout;
                tab.sessions.remove(&focused);
                tab.pending_panes.remove(&focused);
                tab.pane_launch.remove(&focused);
                tab.focused_pane = sibling;
                tab.zoomed_pane = pane_zoom_after_close(zoomed, focused);
            } else {
                return false;
            }
        }
        self.mark_dirty();
        false
    }
}

pub fn collect_leaves(node: &LayoutNode) -> Vec<u64> {
    match node {
        LayoutNode::Leaf(id) => vec![*id],
        LayoutNode::Split { first, second, .. } => {
            let mut v = collect_leaves(first);
            v.extend(collect_leaves(second));
            v
        }
    }
}

/// Splits leaf `target` in half: it stays first, `new_id` becomes the second pane.
fn split_leaf(node: &mut LayoutNode, target: u64, new_id: u64, direction: SplitDir) -> bool {
    replace_leaf(
        node,
        target,
        LayoutNode::Split {
            direction,
            ratio: 0.5,
            first: Box::new(LayoutNode::Leaf(target)),
            second: Box::new(LayoutNode::Leaf(new_id)),
        },
    )
}

fn replace_leaf(node: &mut LayoutNode, target: u64, replacement: LayoutNode) -> bool {
    match node {
        LayoutNode::Leaf(id) if *id == target => {
            *node = replacement;
            true
        }
        LayoutNode::Split { first, second, .. } => {
            replace_leaf(first, target, replacement.clone())
                || replace_leaf(second, target, replacement)
        }
        _ => false,
    }
}

/// If `target` is a direct leaf under a split, return the promoted sibling layout
/// and the surviving leaf id to focus.
fn collapse_leaf(node: &LayoutNode, target: u64) -> Option<(LayoutNode, u64)> {
    match node {
        LayoutNode::Split { first, second, .. } => {
            match (first.as_ref(), second.as_ref()) {
                (LayoutNode::Leaf(a), other) if *a == target => {
                    let focus = first_leaf_id(other)?;
                    Some((other.clone(), focus))
                }
                (other, LayoutNode::Leaf(b)) if *b == target => {
                    let focus = first_leaf_id(other)?;
                    Some((other.clone(), focus))
                }
                _ => {
                    if let Some((new_first, focus)) = collapse_leaf(first, target) {
                        Some((
                            LayoutNode::Split {
                                direction: split_dir(node),
                                ratio: split_ratio(node),
                                first: Box::new(new_first),
                                second: second.clone(),
                            },
                            focus,
                        ))
                    } else if let Some((new_second, focus)) = collapse_leaf(second, target) {
                        Some((
                            LayoutNode::Split {
                                direction: split_dir(node),
                                ratio: split_ratio(node),
                                first: first.clone(),
                                second: Box::new(new_second),
                            },
                            focus,
                        ))
                    } else {
                        None
                    }
                }
            }
        }
        _ => None,
    }
}

fn first_leaf_id(node: &LayoutNode) -> Option<u64> {
    collect_leaves(node).into_iter().next()
}

fn split_dir(node: &LayoutNode) -> SplitDir {
    match node {
        LayoutNode::Split { direction, .. } => *direction,
        _ => SplitDir::Horizontal,
    }
}

fn split_ratio(node: &LayoutNode) -> f32 {
    match node {
        LayoutNode::Split { ratio, .. } => *ratio,
        _ => 0.5,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn shape(node: &LayoutNode) -> String {
        match node {
            LayoutNode::Leaf(id) => id.to_string(),
            LayoutNode::Split { direction, first, second, .. } => {
                let d = if *direction == SplitDir::Horizontal { 'H' } else { 'V' };
                format!("{d}({},{})", shape(first), shape(second))
            }
        }
    }

    /// One tab whose pane 1 was split right (2), then pane 2 split down (3), then pane 1 down (4):
    /// H(V(1,4),V(2,3)).
    fn asymmetric() -> Workspace {
        let mut ws = bare(&[("a", false)]);
        let tab = &mut ws.tabs[0];
        tab.layout = LayoutNode::Leaf(1);
        assert!(split_leaf(&mut tab.layout, 1, 2, SplitDir::Horizontal));
        assert!(split_leaf(&mut tab.layout, 2, 3, SplitDir::Vertical));
        assert!(split_leaf(&mut tab.layout, 1, 4, SplitDir::Vertical));
        assert!(!split_leaf(&mut tab.layout, 99, 5, SplitDir::Vertical), "missing pane");
        tab.focused_pane = 4;
        ws
    }

    #[test]
    fn splits_nest_the_focused_pane_first_and_the_new_pane_second() {
        let ws = asymmetric();
        assert_eq!(shape(&ws.tabs[0].layout), "H(V(1,4),V(2,3))");
        assert_eq!(collect_leaves(&ws.tabs[0].layout), vec![1, 4, 2, 3]);
    }

    #[test]
    fn closing_a_nested_pane_promotes_its_sibling_and_focuses_it() {
        let mut ws = asymmetric();
        ws.tabs[0].focused_pane = 2;
        assert!(!ws.close_focused_pane());
        assert_eq!(shape(&ws.tabs[0].layout), "H(V(1,4),3)");
        assert_eq!(ws.tabs[0].focused_pane, 3, "the promoted sibling takes focus");

        ws.tabs[0].focused_pane = 1;
        assert!(!ws.close_focused_pane());
        assert_eq!(shape(&ws.tabs[0].layout), "H(4,3)");
        assert_eq!(ws.tabs[0].focused_pane, 4);

        assert!(!ws.close_focused_pane());
        assert_eq!(shape(&ws.tabs[0].layout), "3");
        assert!(ws.close_focused_pane(), "last pane closes the whole tab");
    }

    #[test]
    fn alt_arrows_walk_panes_in_tree_order_and_wrap() {
        let mut ws = asymmetric();
        ws.tabs[0].focused_pane = 1;
        let mut seen = Vec::new();
        for _ in 0..4 {
            ws.focus_next_pane();
            seen.push(ws.tabs[0].focused_pane);
        }
        assert_eq!(seen, [4, 2, 3, 1], "Alt+Right / Alt+Down");
        seen.clear();
        for _ in 0..4 {
            ws.focus_prev_pane();
            seen.push(ws.tabs[0].focused_pane);
        }
        assert_eq!(seen, [3, 2, 4, 1], "Alt+Left / Alt+Up");
        ws.tabs[0].zoomed_pane = Some(1);
        ws.focus_next_pane();
        assert_eq!(ws.tabs[0].zoomed_pane, None, "moving focus drops pane zoom");
    }

    #[test]
    fn pane_zoom_state_transitions() {
        assert_eq!(pane_zoom_toggle(None, 5, 1), None, "single pane: no-op");
        assert_eq!(pane_zoom_toggle(Some(5), 5, 1), None);
        let z = pane_zoom_toggle(None, 5, 2);
        assert_eq!(z, Some(5), "toggle on");
        assert_eq!(pane_zoom_after_focus_change(z, 5, 5), z, "same pane keeps zoom");
        assert_eq!(pane_zoom_after_close(z, 6), z, "closing another pane keeps zoom");
        assert_eq!(pane_zoom_toggle(z, 5, 2), None, "toggle off");
        assert_eq!(pane_zoom_after_focus_change(z, 5, 6), None, "focus moves away");
        assert_eq!(pane_zoom_after_focus_change(None, 5, 6), None);
        assert_eq!(pane_zoom_after_close(z, 5), None, "zoomed pane closed");
        assert_eq!(pane_zoom_after_split(z), None, "new split");
        assert_eq!(pane_zoom_after_split(None), None);
    }

    #[test]
    fn a_new_session_starts_in_the_active_folder_else_c() {
        let here = std::env::temp_dir();
        assert_eq!(new_session_cwd(Some(&here)), here);
        assert_eq!(new_session_cwd(None), PathBuf::from(r"C:\"));
        let gone = here.join("ankar-no-such-dir-4242");
        assert_eq!(new_session_cwd(Some(&gone)), PathBuf::from(r"C:\"), "a deleted folder falls back");
    }

    #[test]
    fn set_status_keeps_prev_status_only_on_a_real_change() {
        let mut ws = bare(&[("a", false)]);
        let tab = &mut ws.tabs[0];
        let t0 = tab.status_changed_at;
        tab.set_status(SessionStatus::Idle);
        assert_eq!(tab.status_changed_at, t0, "same status: no restart");
        tab.set_status(SessionStatus::Active);
        tab.set_status(SessionStatus::Waiting);
        let c = tab.status_change(Instant::now());
        assert_eq!((c.from, c.to), (SessionStatus::Active, SessionStatus::Waiting));
        assert!(c.secs < 1.0);
    }

    #[test]
    fn needs_you_is_scoped_to_waiting_tabs() {
        let mut ws = bare(&[("a", false)]);
        let tab = &mut ws.tabs[0];
        tab.needs_you = true;
        assert!(!tab.needs_you_now());
        tab.set_status(SessionStatus::Waiting);
        assert!(tab.needs_you_now());
        tab.set_status(SessionStatus::Active);
        assert!(!tab.needs_you_now());
    }

    #[test]
    fn next_waiting_agent_prefers_needs_you_over_an_earlier_unseen_done_tab() {
        let mut ws = bare(&[("active", false), ("done", false), ("blocked", false)]);
        ws.tabs[1].status = SessionStatus::Waiting;
        ws.tabs[1].unseen = true;
        ws.tabs[2].status = SessionStatus::Waiting;
        ws.tabs[2].needs_you = true;
        assert_eq!(ws.next_waiting_agent(), Some(2));
    }

    #[test]
    fn next_waiting_agent_falls_back_to_unseen_done_and_wraps() {
        let mut ws = bare(&[("active", false), ("seen", false), ("unseen", false)]);
        ws.tabs[1].status = SessionStatus::Waiting;
        ws.tabs[2].status = SessionStatus::Waiting;
        ws.tabs[2].unseen = true;
        assert_eq!(ws.next_waiting_agent(), Some(2));

        ws.active_tab = 2;
        ws.tabs[0].status = SessionStatus::Waiting;
        ws.tabs[0].needs_you = true;
        assert_eq!(ws.next_waiting_agent(), Some(0));
    }

    #[test]
    fn next_waiting_agent_skips_active_tab_unless_home_is_showing() {
        let mut ws = bare(&[("active", false)]);
        ws.tabs[0].status = SessionStatus::Waiting;
        ws.tabs[0].needs_you = true;
        assert_eq!(ws.next_waiting_agent(), None);
        ws.showing_home = true;
        assert_eq!(ws.next_waiting_agent(), Some(0));

        ws.showing_home = false;
        ws.tabs[0].status = SessionStatus::Idle;
        assert_eq!(ws.next_waiting_agent(), None);
    }

    pub(crate) fn bare(specs: &[(&str, bool)]) -> Workspace {
        let tabs = specs
            .iter()
            .enumerate()
            .map(|(i, (name, pinned))| Tab {
                id: (i as u64) + 1,
                title: (*name).into(),
                custom_title: None,
                profile_id: "pwsh".into(),
                cwd: None,
                layout: LayoutNode::Leaf(1000 + i as u64),
                sessions: HashMap::new(),
                focused_pane: 1000 + i as u64,
                command: None,
                program: None,
                args: Vec::new(),
                session_name: (*name).into(),
                pinned: *pinned,
                project_key: (*name).into(),
                status: SessionStatus::Idle,
                needs_you: false,
                blocked_kind: BlockedKind::Other,
                unseen: false,
                last_turn: None,
                activity: None,
                exit_code: None,
                status_changed_at: Instant::now(),
                prev_status: SessionStatus::Idle,
                agent: None,
                resumed_session_id: None,
                session_title: None,
                detected: None,
                busy_child: false,
                zoomed_pane: None,
                pending_panes: HashMap::new(),
                pane_launch: HashMap::new(),
            })
            .collect();
        let (spawn_tx, spawn_rx) = std::sync::mpsc::channel();
        Workspace {
            tabs,
            active_tab: 0,
            showing_home: false,
            next_id: 50,
            profiles: Vec::new(),
            pending_profiles: None,
            term_spawn: crate::config::TermSpawnOpts::from(&crate::config::Config::default()),
            dirty: false,
            skip_save_until_dirty: false,
            last_autosave: Instant::now(),
            new_tab_placement: crate::config::NewTabPlacement::AfterCurrent,
            spawn_tx,
            spawn_rx,
        }
    }

    #[test]
    fn wsl_menu_profile_opens_a_tab_with_a_windows_cwd() {
        let mut ws = bare(&[]);
        ws.profiles = crate::shell::list_profiles();
        ws.profiles.push(crate::shell::ShellProfile::wsl(Some("Ubuntu".into())));
        let mut profile = ws.profile_by_id("wsl:Ubuntu");
        assert_eq!(profile.program, "wsl.exe");
        assert_eq!(profile.args, ["-d", "Ubuntu"]);
        // ConPTY takes the Windows cwd as is; a `/mnt/c/...` path made CreateProcess fail.
        profile.program = r"C:\Windows\System32\cmd.exe".into();
        profile.args = vec!["/c".into(), "exit".into()];
        let cwd = std::env::temp_dir();
        let opened = ws.open_tab(&egui::Context::default(), &profile, Some(cwd.clone()));
        assert!(opened.is_ok(), "{opened:?}");
        assert_eq!(ws.tabs[0].profile_id, "wsl:Ubuntu");
        assert_eq!(ws.tabs[0].cwd, Some(cwd));
    }

    #[test]
    fn async_spawn_state_transitions_and_closed_pane_cleanup() {
        let mut ws = bare(&[("a", false)]);
        let tab_id = ws.tabs[0].id;
        let pane_id = ws.tabs[0].focused_pane;
        ws.tabs[0].pending_panes.insert(pane_id, PaneSpawnState::Starting);

        // Starting -> Failed records a calm error message.
        assert!(ws.apply_spawn_result(SpawnResult {
            tab_id,
            pane_id,
            launch_label: None,
            outcome: SpawnOutcome::Failed("missing binary".into()),
        }));
        assert_eq!(
            ws.tabs[0].pending_panes.get(&pane_id),
            Some(&PaneSpawnState::Failed("missing binary".into()))
        );

        // Closed while starting: result is rejected and dropped without panicking.
        assert!(ws.close_tab(0));
        assert!(!ws.apply_spawn_result(SpawnResult {
            tab_id,
            pane_id,
            launch_label: None,
            outcome: SpawnOutcome::Failed("late error".into()),
        }));
        assert!(ws.tabs.is_empty());

        // Real background spawn attaches cleanly when polled.
        let mut profile = crate::shell::ShellProfile::cmd();
        profile.args = vec!["/c".into(), "exit".into()];
        let opened_id = ws.open_tab(&egui::Context::default(), &profile, None).unwrap();
        let new_pane = ws.tabs[0].focused_pane;
        assert_eq!(ws.tabs[0].pending_panes.get(&new_pane), Some(&PaneSpawnState::Starting));
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            ws.poll_spawns();
            if ws.tabs[0].sessions.contains_key(&new_pane) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(ws.tabs[0].id, opened_id);
        assert!(ws.tabs[0].sessions.contains_key(&new_pane));
        assert!(!ws.tabs[0].pending_panes.contains_key(&new_pane));
    }

    fn names(ws: &Workspace) -> Vec<&str> {
        ws.tabs.iter().map(|t| t.session_name.as_str()).collect()
    }

    fn pins_are_a_left_prefix(ws: &Workspace) {
        let mut saw_unpinned = false;
        for tab in &ws.tabs {
            if tab.pinned {
                assert!(!saw_unpinned, "{} sits right of an unpinned tab", tab.session_name);
            } else {
                saw_unpinned = true;
            }
        }
    }

    #[test]
    fn pinning_moves_the_tab_left_of_unpinned_and_records_the_name() {
        let mut ws = bare(&[("p", true), ("u", false), ("b", false)]);
        let mut sessions = vec!["p".to_string()];
        ws.toggle_pin(2, &mut sessions);
        assert_eq!(names(&ws), ["p", "b", "u"]);
        assert!(ws.tabs[1].pinned);
        assert!(sessions.iter().any(|s| s == "b"));
        pins_are_a_left_prefix(&ws);
    }

    #[test]
    fn unpinning_drops_the_name_so_startup_cannot_pin_it_again() {
        let mut ws = bare(&[("p", true), ("q", true), ("u", false)]);
        let mut sessions = vec!["p".into(), "q".into()];
        ws.toggle_pin(0, &mut sessions);
        assert_eq!(names(&ws), ["q", "p", "u"]);
        assert!(!ws.tabs[1].pinned);
        assert!(!sessions.iter().any(|s| s == "p"));
        apply_config_pins(&mut ws.tabs, &sessions);
        assert!(!ws.tabs.iter().any(|t| t.session_name == "p" && t.pinned));
        pins_are_a_left_prefix(&ws);
    }

    #[test]
    fn move_tab_cannot_place_an_unpinned_tab_left_of_a_pinned_one() {
        let mut ws = bare(&[("p", true), ("q", true), ("u", false), ("v", false)]);
        ws.active_tab = 3;
        ws.move_tab(3, 0);
        pins_are_a_left_prefix(&ws);
        assert_eq!(ws.tabs[ws.active_tab].session_name, "v");
        ws.move_tab(0, 1);
        assert_eq!(names(&ws), ["q", "p", "u", "v"]);
        pins_are_a_left_prefix(&ws);
    }

    #[test]
    fn a_pinned_tab_stays_until_it_is_unpinned() {
        let mut ws = bare(&[("p", true), ("u", false), ("v", false)]);
        ws.active_tab = 0;
        assert!(!ws.close_tab(0));
        ws.close_active_tab();
        assert_eq!(names(&ws), ["p", "u", "v"]);
        ws.active_tab = 1;
        ws.close_other_tabs();
        assert_eq!(names(&ws), ["p", "u"]);
        assert!(ws.tabs[0].pinned);
        let mut sessions = vec!["p".into()];
        ws.toggle_pin(0, &mut sessions);
        assert!(ws.close_tab(ws.tabs.iter().position(|t| t.session_name == "p").unwrap()));
        assert!(ws.tabs.iter().all(|t| t.session_name != "p"));
    }

    #[test]
    fn saved_pins_group_on_the_left_without_losing_the_flag() {
        let mut ws = bare(&[("u", false), ("p", true), ("v", false), ("q", true)]);
        ws.active_tab = 1;
        apply_config_pins(&mut ws.tabs, &["p".into(), "q".into()]);
        ws.group_pinned_left();
        assert_eq!(names(&ws), ["p", "q", "u", "v"]);
        assert!(ws.tabs[0].pinned && ws.tabs[1].pinned);
        assert_eq!(ws.tabs[ws.active_tab].session_name, "p");
    }

    #[test]
    fn reorder_tab_clamps_across_the_pin_boundary() {
        let pins = [true, true, false, false];
        assert_eq!(reorder_tab(&pins, 0, 3), 1, "pinned stays out of the unpinned range");
        assert_eq!(reorder_tab(&pins, 3, 0), 2, "unpinned stays out of the pinned range");
        assert_eq!(reorder_tab(&pins, 0, 1), 1, "pinned tabs reorder inside the block");
        assert_eq!(reorder_tab(&pins, 2, 3), 3, "unpinned tabs reorder inside the block");
        assert_eq!(reorder_tab(&[true, true], 0, 1), 1);
        assert_eq!(reorder_tab(&[false, false], 1, 0), 0);

        let mut row = vec![true, true, false, false];
        for (from, to) in [(0, 3), (0, 1), (3, 0), (2, 3)] {
            let dest = reorder_tab(&row, from, to);
            let bit = row.remove(from);
            row.insert(dest, bit);
            let split = row.iter().position(|p| !p).unwrap_or(row.len());
            assert!(row[..split].iter().all(|p| *p) && row[split..].iter().all(|p| !*p));
        }
    }

    #[test]
    fn home_file_viewer_uses_last_terminal_tab_or_needs_a_new_one() {
        use super::home_file_viewer_tab_index;
        assert_eq!(home_file_viewer_tab_index(0, 0), None);
        assert_eq!(home_file_viewer_tab_index(3, 1), Some(1));
        assert_eq!(home_file_viewer_tab_index(2, 9), Some(1));
    }

    #[test]
    fn home_is_not_a_tab_so_close_and_reorder_cannot_remove_it() {
        let mut ws = bare(&[("only", false)]);
        let next = ws.next_id;
        ws.showing_home = true;
        // Ctrl+Shift+W. Middle-click and the X only close a tab index; Home has none.
        ws.close_shortcut();
        assert_eq!(names(&ws), ["only"]);
        assert!(ws.showing_home);
        assert!(ws.tabs.iter().all(|t| t.session_name != "Home"));

        ws.showing_home = false;
        assert!(ws.close_tab(0));
        assert!(ws.tabs.is_empty());
        assert!(ws.showing_home);
        assert_eq!(ws.next_id, next, "closing the last tab does not spawn a session");

        let mut ws = bare(&[("a", false), ("b", false)]);
        ws.reorder_tabs(0, 1);
        assert_eq!(names(&ws), ["b", "a"]);
        assert!(ws.tabs.iter().all(|t| t.session_name != "Home"));
    }

    #[test]
    fn close_tab_and_pane_by_id_follow_reordering() {
        let mut ws = bare(&[("a", false), ("b", false), ("c", false)]);
        let id_b = ws.tabs[1].id;
        ws.reorder_tabs(0, 2);
        assert_eq!(names(&ws), ["b", "c", "a"]);
        assert!(ws.close_tab_by_id(id_b));
        assert_eq!(names(&ws), ["c", "a"]);

        let tab_c = ws.tabs[0].id;
        ws.tabs[0].layout = LayoutNode::Leaf(10);
        assert!(split_leaf(&mut ws.tabs[0].layout, 10, 20, SplitDir::Horizontal));
        ws.tabs[0].focused_pane = 20;
        assert!(ws.close_pane_by_id(tab_c, 10));
        assert_eq!(collect_leaves(&ws.tabs[0].layout), vec![20]);
        assert_eq!(ws.tabs[0].focused_pane, 20);
        assert!(ws.close_pane_by_id(tab_c, 20));
        assert_eq!(names(&ws), ["a"]);
    }

    #[test]
    fn shown_name_falls_back_to_profile_then_terminal() {
        let mut tab = bare(&[("proj", false)]).tabs.remove(0);
        assert_eq!(tab.shown_name(), "proj");
        tab.detected = Some("OpenCode".into());
        assert_eq!(tab.shown_name(), "OpenCode");
        tab.detected = Some(String::new());
        tab.session_name.clear();
        tab.title = "PowerShell".into();
        assert_eq!(tab.shown_name(), "PowerShell");
        tab.title.clear();
        assert_eq!(tab.shown_name(), "Terminal");
    }

    #[test]
    fn apply_session_update_switches_title_keeps_custom_and_resets_turn_markers() {
        let mut ws = bare(&[("Old work", false)]);
        let tab = &mut ws.tabs[0];
        tab.agent = Some("antigravity".into());
        tab.resumed_session_id = Some("id-a".into());
        tab.session_title = Some("Old work".into());
        tab.status = SessionStatus::Waiting;
        tab.unseen = true;
        tab.needs_you = true;
        tab.last_turn = Some(std::time::Duration::from_secs(42));
        tab.activity = Some("thinking".into());

        // Switch to unnamed session B: shows agent name, not old title, and resets status/turn markers.
        assert!(tab.apply_session_update(
            crate::agent_history::HistoryAgent::Antigravity,
            "id-b".into(),
            None,
        ));
        assert_eq!(tab.resumed_session_id.as_deref(), Some("id-b"));
        assert_eq!(tab.shown_name(), "Antigravity");
        assert_eq!(tab.bar_title(), "Antigravity");
        assert_eq!(tab.status, SessionStatus::Idle);
        assert!(!tab.unseen);
        assert!(!tab.needs_you);
        assert!(tab.last_turn.is_none());
        assert!(tab.activity.is_none());

        // Same session acquires a real title -> both shown_name and bar_title update.
        assert!(!tab.apply_session_update(
            crate::agent_history::HistoryAgent::Antigravity,
            "id-b".into(),
            Some("New work".into()),
        ));
        assert_eq!(tab.shown_name(), "New work");
        assert_eq!(tab.bar_title(), "New work");

        // Hand-typed custom_title always stays across session switches.
        tab.custom_title = Some("My Tab".into());
        assert!(tab.apply_session_update(
            crate::agent_history::HistoryAgent::Antigravity,
            "id-c".into(),
            Some("Ignored title".into()),
        ));
        assert_eq!(tab.shown_name(), "My Tab");
        assert_eq!(tab.bar_title(), "My Tab");
    }

    #[test]
    fn clear_stale_resumed_custom_title_handles_old_bug_and_keeps_hand_rename() {
        let mut ws = bare(&[("Old session", false)]);
        let tab = &mut ws.tabs[0];
        tab.resumed_session_id = Some("id-a".into());
        tab.custom_title = Some("Old session".into());

        // Different old title (hand-typed rename): keep it.
        assert!(!tab.clear_stale_resumed_custom_title(Some("Something else")));
        assert_eq!(tab.custom_title.as_deref(), Some("Old session"));

        // Matching old title (pre-prompt-95 resume bug): clear so /new can rename live.
        assert!(tab.clear_stale_resumed_custom_title(Some("Old session")));
        assert!(tab.custom_title.is_none());
        assert_eq!(tab.session_title.as_deref(), Some("Old session"));
        assert!(tab.apply_session_update(
            crate::agent_history::HistoryAgent::Antigravity,
            "id-b".into(),
            Some("New session".into()),
        ));
        assert_eq!(tab.shown_name(), "New session");
        assert_eq!(tab.bar_title(), "New session");
    }

    #[test]
    fn new_tab_index_keeps_pinned_prefix_for_after_current_and_command_tabs() {
        let mut ws = bare(&[("p1", true), ("p2", true), ("u", false)]);
        ws.active_tab = 0;
        ws.new_tab_placement = crate::config::NewTabPlacement::AfterCurrent;
        assert_eq!(ws.new_tab_index(), 2);
        ws.active_tab = 2;
        assert_eq!(ws.new_tab_index(), 3);
        ws.new_tab_placement = crate::config::NewTabPlacement::AtEnd;
        ws.active_tab = 0;
        assert_eq!(ws.new_tab_index(), 3);

        ws.new_tab_placement = crate::config::NewTabPlacement::AfterCurrent;
        ws.active_tab = 0;
        let _ = ws
            .open_command_tab(
                &egui::Context::default(),
                "x",
                "cmd.exe",
                &["/c".into(), "exit".into()],
                None,
            )
            .unwrap();
        pins_are_a_left_prefix(&ws);
        assert_eq!(ws.active_tab, 2);
        assert_eq!(ws.tabs[2].title, "x");
    }

    #[test]
    fn new_tab_cwd_honors_all_modes() {
        let mut ws = bare(&[("a", false)]);
        let base = std::env::temp_dir().join(format!("ankar-newtab-cwd-{}", std::process::id()));
        let active_dir = base.join("active");
        let custom_dir = base.join("custom");
        std::fs::create_dir_all(&active_dir).unwrap();
        std::fs::create_dir_all(&custom_dir).unwrap();
        ws.tabs[0].cwd = Some(active_dir.clone());

        let mut cfg = crate::config::Config {
            new_tab_directory: crate::config::NewTabDirectory::SameAsCurrent,
            ..Default::default()
        };
        assert_eq!(ws.new_tab_cwd(&cfg), active_dir);

        cfg.new_tab_directory = crate::config::NewTabDirectory::Home;
        assert_eq!(ws.new_tab_cwd(&cfg), dirs::home_dir().unwrap());

        cfg.new_tab_directory = crate::config::NewTabDirectory::Custom;
        cfg.new_tab_custom_path = custom_dir.to_string_lossy().into_owned();
        assert_eq!(ws.new_tab_cwd(&cfg), custom_dir);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn attach_restored_propagates_resumed_session_id() {
        let mut ws = bare(&[("a", false)]);
        let tab_id = ws.tabs[0].id;
        let pane_id = ws.tabs[0].focused_pane;
        ws.tabs[0].resumed_session_id = Some("ses_deferred_123".into());
        ws.tabs[0]
            .pending_panes
            .insert(pane_id, PaneSpawnState::Starting);
        let opts = &ws.term_spawn;
        let session = TerminalSession::spawn(
            pane_id,
            egui::Context::default(),
            "cmd.exe",
            &["/c".into(), "exit".into()],
            None,
            opts.scrollback_lines,
            opts.cursor_shape,
            opts.cursor_blink,
            &opts.accent,
            opts.shell_integration,
        )
        .unwrap();
        ws.attach_restored(tab_id, pane_id, session);
        assert_eq!(
            ws.tabs[0].sessions[&pane_id]
                .agent()
                .resolved_session_id
                .as_deref(),
            Some("ses_deferred_123")
        );
    }

    #[test]
    fn split_focused_on_command_tab_uses_default_shell() {
        let mut ws = bare(&[("agent", false)]);
        ws.tabs[0].program = Some("agy.cmd".into());
        ws.tabs[0].command = Some("agy.cmd".into());
        let mut custom = crate::shell::ShellProfile::cmd();
        custom.id = "testsh".into();
        custom.args = vec!["/c".into(), "exit".into()];
        ws.profiles.push(custom);
        ws.split_focused(&egui::Context::default(), SplitDir::Vertical, "testsh")
            .unwrap();
        let new_pane = ws.tabs[0].focused_pane;
        assert_eq!(ws.tabs[0].pane_launch[&new_pane].profile_id, "testsh");
    }

    #[test]
    fn exited_pane_restarts_async_with_live_cursor_shape() {
        let mut ws = bare(&[]);
        let mut profile = crate::shell::ShellProfile::cmd();
        profile.args = vec!["/c".into(), "exit".into()];
        let ctx = egui::Context::default();
        ws.open_tab(&ctx, &profile, None).unwrap();
        let pane_id = ws.tabs[0].focused_pane;

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            ws.poll_spawns();
            if ws.tabs[0].sessions.get(&pane_id).is_some_and(|s| s.is_exited()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(ws.tabs[0].sessions[&pane_id].is_exited());

        ws.term_spawn.cursor_shape = crate::config::CursorShapePref::Bar;
        ws.tabs[0].sessions.get_mut(&pane_id).unwrap().request_restart();
        ws.restart_requested_panes(&ctx);
        assert_eq!(
            ws.tabs[0].pending_panes.get(&pane_id),
            Some(&PaneSpawnState::Starting)
        );
        assert!(!ws.tabs[0].sessions.contains_key(&pane_id));

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            ws.poll_spawns();
            if ws.tabs[0].sessions.contains_key(&pane_id) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            ws.tabs[0].sessions[&pane_id].spawn_cursor_shape(),
            crate::config::CursorShapePref::Bar
        );
    }

    #[test]
    fn e2e_starting_pane_split_zoom_resize_close_and_late_ready_arrival() {
        let ctx = egui::Context::default();
        let mut ws = bare(&[("a", false)]);
        let tab_id = ws.tabs[0].id;
        let p1 = ws.tabs[0].focused_pane;
        ws.tabs[0].pending_panes.insert(p1, PaneSpawnState::Starting);

        let mut profile = crate::shell::ShellProfile::cmd();
        profile.id = "testsh".into();
        profile.args = vec!["/c".into(), "exit".into()];
        ws.profiles.push(profile);
        ws.tabs[0].profile_id = "testsh".into();

        ws.split_focused(&ctx, SplitDir::Vertical, "testsh").unwrap();
        let p2 = ws.tabs[0].focused_pane;
        assert_ne!(p1, p2);
        assert_eq!(ws.tabs[0].pending_panes.get(&p1), Some(&PaneSpawnState::Starting));
        assert_eq!(ws.tabs[0].pending_panes.get(&p2), Some(&PaneSpawnState::Starting));

        ws.toggle_pane_zoom_active();
        assert_eq!(ws.tabs[0].zoomed_pane, Some(p2));
        ws.toggle_pane_zoom_active();
        assert_eq!(ws.tabs[0].zoomed_pane, None);

        assert!(ws.close_pane_by_id(tab_id, p2));
        assert!(!ws.tabs[0].pending_panes.contains_key(&p2));
        assert!(!ws.tabs[0].pane_launch.contains_key(&p2));
        assert_eq!(ws.tabs[0].focused_pane, p1);

        let late = TerminalSession::spawn_test_harness();
        assert!(!ws.apply_spawn_result(SpawnResult {
            tab_id,
            pane_id: p2,
            launch_label: None,
            outcome: SpawnOutcome::Ready(Box::new(late)),
        }));
        assert!(!ws.tabs[0].sessions.contains_key(&p2));

        let ready = TerminalSession::spawn_test_harness();
        assert!(ws.apply_spawn_result(SpawnResult {
            tab_id,
            pane_id: p1,
            launch_label: None,
            outcome: SpawnOutcome::Ready(Box::new(ready)),
        }));
        assert!(!ws.tabs[0].pending_panes.contains_key(&p1));
        ws.tabs[0]
            .sessions
            .get_mut(&p1)
            .unwrap()
            .resize(
                640.0,
                320.0,
                crate::terminal::CellMetrics {
                    width: 8.0,
                    height: 16.0,
                },
            );
    }

    #[test]
    fn sync_resume_launch_updates_agent_command_tab_and_leaves_plain_shells_alone() {
        let cfg = crate::config::Config::default();
        let uuid1 = "11111111-2222-3333-4444-555555555555";
        let uuid2 = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
        let mut ws = bare(&[("Antigravity", true), ("PowerShell", false)]);

        let agy_tab = &mut ws.tabs[0];
        let p1 = agy_tab.focused_pane;
        let p2 = p1 + 100;
        agy_tab.profile_id = "command".into();
        agy_tab.program = Some("pwsh.exe".into());
        agy_tab.args = vec!["-NoLogo".into(), "-Command".into(), "& 'agy'".into()];
        agy_tab.command = Some("pwsh.exe -NoLogo -Command & 'agy'".into());
        agy_tab.agent = Some("Antigravity".into());
        agy_tab.pane_launch.insert(
            p1,
            PaneLaunch {
                profile_id: "command".into(),
                cwd: None,
                command: Some("pwsh.exe -NoLogo -Command & 'agy'".into()),
                program: Some("pwsh.exe".into()),
                args: vec!["-NoLogo".into(), "-Command".into(), "& 'agy'".into()],
            },
        );
        agy_tab.pane_launch.insert(
            p2,
            PaneLaunch {
                profile_id: "powershell".into(),
                cwd: None,
                command: None,
                program: None,
                args: vec![],
            },
        );

        assert!(agy_tab.sync_resume_launch(
            crate::agent_history::HistoryAgent::Antigravity,
            p1,
            uuid1,
            &cfg,
        ));
        let want1 = vec![
            "-NoLogo".to_string(),
            "-Command".to_string(),
            format!("& 'agy' '--conversation' '{uuid1}'"),
        ];
        assert_eq!(agy_tab.args, want1);
        assert_eq!(agy_tab.pane_launch[&p1].args, want1);
        assert!(agy_tab.pane_launch[&p2].args.is_empty());

        // Switching to a second conversation updates args again.
        assert!(agy_tab.sync_resume_launch(
            crate::agent_history::HistoryAgent::Antigravity,
            p1,
            uuid2,
            &cfg,
        ));
        let want2 = vec![
            "-NoLogo".to_string(),
            "-Command".to_string(),
            format!("& 'agy' '--conversation' '{uuid2}'"),
        ];
        assert_eq!(agy_tab.args, want2);
        assert_eq!(agy_tab.pane_launch[&p1].args, want2);
        // Idempotent when already up to date.
        assert!(!agy_tab.sync_resume_launch(
            crate::agent_history::HistoryAgent::Antigravity,
            p1,
            uuid2,
            &cfg,
        ));
        // Invalid session IDs are rejected.
        assert!(!agy_tab.sync_resume_launch(
            crate::agent_history::HistoryAgent::Antigravity,
            p1,
            "not-a-uuid",
            &cfg,
        ));

        // -NoExit missing-tool tabs are untouched.
        agy_tab.args = vec!["-NoLogo".into(), "-NoExit".into(), "-Command".into(), "Write-Host".into()];
        assert!(!agy_tab.sync_resume_launch(
            crate::agent_history::HistoryAgent::Antigravity,
            p1,
            uuid1,
            &cfg,
        ));

        // Plain shell tabs are never rewritten.
        let sh_tab = &mut ws.tabs[1];
        sh_tab.agent = Some("Antigravity".into());
        assert!(!sh_tab.sync_resume_launch(
            crate::agent_history::HistoryAgent::Antigravity,
            sh_tab.focused_pane,
            uuid1,
            &cfg,
        ));
    }

    #[test]
    fn reset_agent_session_clears_title_id_and_reverts_launcher_args() {
        let cfg = crate::config::Config::default();
        let uuid = "11111111-2222-3333-4444-555555555555";
        let mut ws = bare(&[("Auditar GameVault", true)]);
        let tab = &mut ws.tabs[0];
        let p1 = tab.focused_pane;
        tab.profile_id = "command".into();
        tab.program = Some("pwsh.exe".into());
        tab.agent = Some("Antigravity".into());
        tab.resumed_session_id = Some(uuid.into());
        tab.session_title = Some("Auditar GameVault".into());
        tab.args = vec![
            "-NoLogo".into(),
            "-Command".into(),
            format!("& 'agy' '--conversation' '{uuid}'"),
        ];

        tab.reset_agent_session(
            crate::agent_history::HistoryAgent::Antigravity,
            p1,
            Some("Auditar GameVault"),
            &cfg,
        );
        assert!(tab.resumed_session_id.is_none());
        assert!(tab.session_title.is_none());
        assert_eq!(tab.shown_name(), "Antigravity");
        assert_eq!(tab.args, vec!["-NoLogo", "-Command", "& 'agy'"]);

        // Hand-typed custom_title is preserved across reset.
        tab.custom_title = Some("Mi Tab".into());
        tab.resumed_session_id = Some(uuid.into());
        tab.reset_agent_session(
            crate::agent_history::HistoryAgent::Antigravity,
            p1,
            Some("Other"),
            &cfg,
        );
        assert_eq!(tab.shown_name(), "Mi Tab");
    }
}
