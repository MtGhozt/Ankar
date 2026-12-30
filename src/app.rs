use crate::changes::{ChangesAction, ChangesPane, GitWatch};
use crate::color_check;
use crate::config::Config;
use crate::files::{self, FileViewer};
use crate::folder_pick;
use crate::footer::{self, FooterAction, ShellFooter};
use crate::i18n::{t, Key as Msg};
use crate::inbox::Inbox;
use crate::window_watch::WindowWatch;
use crate::launchers;
use crate::layout::{home_file_viewer_tab_index, new_session_cwd, SplitDir, Workspace};
use crate::logos::LogoAtlas;
use crate::palette::{CommandPalette, PaletteAction};
use crate::settings::{SettingsAction, SettingsModal};
use crate::shortcuts::{self, consume_chord, Action};
use crate::persist;
use crate::sidebar::{self, SidebarState, SidebarView};
use crate::stats::{AnkarStatsStore, StatsPanel};
use crate::status::StatusTracker;
use crate::terminal::{hints, HintState, TermSearch, TerminalView};
use crate::tab_bar::{
    drag_resize_edge, draw_tab_bar, paint_window_outline, window_edge_resize, BarRight,
    HOME_PANE_TAB, TAB_BAR_H,
};
use crate::ui_theme;
use egui::{
    Context, CornerRadius, FontId, Frame, Key, Modifiers, Stroke, Vec2,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use crate::pane_tree::render_layout;

pub struct AnkarApp {
    workspace: Workspace,
    config: Config,
    /// When true, `on_exit` must not overwrite the user's broken config.toml.
    config_load_failed: bool,
    sidebar: SidebarState,
    show_profile_menu: bool,
    /// Sidebar visibility last frame. A change starts the width slide; the PTY resizes when it ends.
    last_sidebar_show: bool,
    /// Width on screen. `None` until the first frame, which settles without animating.
    sidebar_px: Option<f32>,
    /// `(from, to, started)` while the sidebar is sliding.
    sidebar_slide: Option<(f32, f32, std::time::Instant)>,
    status: StatusTracker,
    palette: CommandPalette,
    settings: SettingsModal,
    files: FileViewer,
    logos: LogoAtlas,
    stats: StatsPanel,
    ankar_stats: Arc<Mutex<AnkarStatsStore>>,
    footer: ShellFooter,
    usage: crate::usage_limits::UsageLimits,
    /// Git facts for the active tab's repo (footer chips, "± +N -N" button, changes pane).
    git: GitWatch,
    changes: ChangesPane,
    inbox: Inbox,
    /// Logs window focus/occlusion/DPI/size changes and spots frames with no real layout.
    window: WindowWatch,
    /// Normal (unmaximized) geometry. `maximized` is the live flag; the pixels are the restored size.
    window_geom: Option<persist::SavedWindow>,
    /// Last `window_opacity` / `window_backdrop` pushed to the HWND.
    #[cfg(windows)]
    win_fx_stamp: Option<(f32, crate::config::WindowBackdrop)>,
    /// Font size and when it was set, for the "12 px" toast.
    zoom_toast: Option<(f32, std::time::Instant)>,
    /// Debounced write of `font_size` to config.toml after zoom/wheel.
    font_save_due: Option<std::time::Instant>,
    /// Parse error for config.toml, shown once at startup. The file is left as the user wrote it.
    config_toast: Option<(String, std::time::Instant)>,
    /// In-app notification toast (needs-you, done, non-zero exit).
    notif_toast: Option<(crate::status::InAppToast, std::time::Instant)>,
    /// Scrollback search for the focused pane (Ctrl+Shift+F).
    term_search: TermSearch,
    /// Keyboard hint mode for the focused pane (Ctrl+Shift+Space). `None` when closed.
    hints: Option<HintState>,
    /// Tab showing the active Changes, Stats, or Settings pane.
    pane_tab: Option<u64>,
    right_pane_ratio: f32,
    /// (pane shown, maximized) last frame: opening/closing it is a discrete layout jump.
    last_pane_layout: (bool, bool),
    /// Footer visibility last frame (shell tab vs agent tab): a discrete layout jump.
    last_footer_shown: bool,
    /// Picker `cd` in flight: tab id, pane id, target, directory from before the cd, when it was typed.
    /// Kept until the shell reports the target or some other directory. Not written into the session cwd.
    pending_cd: Option<(u64, u64, PathBuf, PathBuf, std::time::Instant)>,
    /// Project key per cwd, so cwd changes and the per-frame footer lookup skip the `.git` walk.
    project_keys: std::collections::HashMap<PathBuf, String>,
    /// One-shot deferred session history re-checks after a turn ends or submit (empty when idle).
    session_rechecks: crate::agent_history::SessionRechecks,
    /// Last observed submit epoch ms per `(tab_id, pane_id)` so `/new` triggers a check even without an LLM turn.
    last_seen_submit_ms: std::collections::HashMap<(u64, u64), i64>,
    /// Debug colour check in flight: swatch origin, and the flag the screenshot callback sets.
    color_check: Option<(egui::Pos2, Option<Arc<std::sync::atomic::AtomicBool>>)>,
    /// Hidden tabs' consoles, started on the frame after the window is up.
    deferred_spawns: Vec<persist::DeferredSpawn>,
    restore_rx: Option<std::sync::mpsc::Receiver<RestoredPane>>,
    /// The first frame only paints. The worker starts on the next one.
    saw_first_frame: bool,
    updates: crate::update::UpdateState,
    /// Dev `--screenshot`: paint the page, grab the framebuffer, exit without saving.
    shot: Option<ScreenshotJob>,
    /// `--demo-tabs N` without a screenshot: N fresh shells, and do not write sessions.json.
    demo_hold: bool,
    /// Frames painted before `request_screenshot` (the tool waits two).
    shot_frames: u8,
    /// Set by the screenshot callback once the file is written.
    shot_done: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Tab id before the last change. Ctrl+Tab "most recent" swaps with it.
    tab_prev: Option<u64>,
    tab_seen: Option<u64>,
    /// Last `(showing_home, active_tab_id)` seen while updating; closes full-page Settings on change.
    settings_seen: Option<(bool, Option<u64>)>,
    /// Pending confirmation dialog for closing a running pane/tab, archiving, or quitting.
    pending_close: Option<crate::close_confirm::PendingClose>,
    /// Set right before Ankar itself sends `ViewportCommand::Close`.
    allow_close: bool,
}

/// Dev-only capture requested from the CLI. Not used on a normal launch.
pub struct ScreenshotJob {
    pub path: PathBuf,
    pub page: String,
    pub sidebar: bool,
    pub lang: Option<crate::i18n::Language>,
    pub open_menu: Option<ShotOpenMenu>,
    pub demo_tabs: u8,
    pub sidebar_files: bool,
    /// Settings rows vertical scroll offset (px). 0 = top.
    pub scroll_y: f32,
    /// Dev screenshot: expand all project groups in the Sessions sidebar.
    pub sidebar_projects_expanded: bool,
    /// Dev screenshot: force hover chrome on the first project row.
    pub shot_hover_project_row: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShotOpenMenu {
    SessionContext,
    NewTabProfiles,
    FontPicker,
    Language,
    Stats,
    Inbox,
    TermSearch,
    Viewer,
    CloseConfirm,
    Update,
    History,
    Usage,
    Palette,
}

impl ShotOpenMenu {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "session-context" => Some(Self::SessionContext),
            "new-tab-profiles" => Some(Self::NewTabProfiles),
            "font-picker" => Some(Self::FontPicker),
            "language" => Some(Self::Language),
            "stats" => Some(Self::Stats),
            "inbox" => Some(Self::Inbox),
            "term-search" => Some(Self::TermSearch),
            "viewer" => Some(Self::Viewer),
            "close-confirm" => Some(Self::CloseConfirm),
            "update" => Some(Self::Update),
            "history" => Some(Self::History),
            "usage" => Some(Self::Usage),
            "palette" => Some(Self::Palette),
            _ => None,
        }
    }
}

struct RestoredPane {
    tab_id: u64,
    pane_id: u64,
    outcome: Result<crate::terminal::TerminalSession, String>,
}

impl AnkarApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        launch_dir: Option<PathBuf>,
        restore_window: bool,
        shot: Option<ScreenshotJob>,
        demo_tabs: u8,
    ) -> anyhow::Result<Self> {
        #[cfg(debug_assertions)]
        crate::procs::memlog("gl context");
        ui_theme::apply(&cc.egui_ctx);
        let (mut config, config_error) = Config::load_or_create().unwrap_or_else(|e| {
            log::warn!("config load error: {e}");
            (Config::default(), Some(Config::parse_error_line(&e.to_string())))
        });
        if let Some(lang) = shot.as_ref().and_then(|j| j.lang) {
            config.language = lang;
        }
        let config_load_failed = config_error.is_some();
        let config_toast = config_error.map(|line| {
            (
                crate::i18n::fill(config.language, Msg::ConfigParse, "{line}", &line),
                std::time::Instant::now(),
            )
        });
        // Off the UI thread; the Home tab reads the cache later.
        crate::sysinfo::start(config.default_shell.clone());
        sync_appearance_runtime(&cc.egui_ctx, &config);
        #[cfg(windows)]
        if let Some(window) = cc.winit_window() {
            crate::win_effect::apply(window, &config);
            crate::notify::set_window(window);
        }
        log::info!(
            "fonts: terminal {} px, UI {}/{} px, pixels_per_point {}",
            config.font_size,
            ui_theme::SIZE_UI,
            ui_theme::SIZE_UI_SMALL,
            cc.egui_ctx.pixels_per_point()
        );
        let term_spawn = crate::config::TermSpawnOpts::from(&config);
        let last_used = persist::last_used_cwd();
        let startup_cwd = launch_dir.clone().or_else(|| {
            crate::settings_logic::resolve_startup_cwd(
                config.startup_directory,
                dirs::home_dir().as_deref(),
                last_used.as_deref(),
                &config.startup_custom_path,
            )
        });
        let demo_hold = shot.is_none() && demo_tabs > 0;
        let (mut workspace, archived, deferred_spawns, had_saved_tabs, expanded_projects) = Workspace::new(
            &cc.egui_ctx,
            &config,
            term_spawn,
            &config.default_shell,
            startup_cwd,
            config.restore_sessions_on_start && shot.is_none() && !demo_hold,
            config.new_tab_placement,
        )?;
        if demo_hold {
            let want = demo_tabs as usize;
            let profile = workspace.runnable_profile(&config.default_shell);
            while workspace.tabs.len() < want {
                if let Err(e) = workspace.open_tab(&cc.egui_ctx, &profile, None) {
                    log::warn!("demo tab failed: {e}");
                    break;
                }
            }
            workspace.showing_home = false;
        }
        crate::layout::apply_config_pins(&mut workspace.tabs, &config.pinned_sessions);
        workspace.group_pinned_left();
        // Saved tabs (pinned included) stay. The launch directory is an extra focused tab.
        if had_saved_tabs {
            if let Some(dir) = launch_dir {
                let profile = workspace.runnable_profile(&config.default_shell);
                if let Err(e) = workspace.open_tab(&cc.egui_ctx, &profile, Some(dir)) {
                    log::warn!("launch directory tab failed: {e}");
                }
            }
        }
        let ankar_stats = Arc::new(Mutex::new(AnkarStatsStore::default()));
        let launcher_commands = config.launchers.iter().map(|l| l.command.clone()).collect();
        let logos = LogoAtlas::new(&cc.egui_ctx, launcher_commands);
        let window_geom = if restore_window { place_saved_window(cc) } else { None };
        let tab_seen = workspace.active_tab().map(|t| t.id);
        let show_sidebar = shot.as_ref().map(|job| job.sidebar).unwrap_or(true);
        let mut settings = SettingsModal::default();
        let mut show_profile_menu = false;
        let mut shot_force_session_menu = false;
        let mut shot_open_stats = false;
        let mut shot_open_inbox = false;
        let mut shot_open_viewer = false;
        let mut shot_sidebar_projects_expanded = false;
        let mut shot_hover_project_row = false;
        let mut sidebar_view = match config.sidebar_default_view {
            crate::config::SidebarDefaultView::Files => crate::sidebar::SidebarView::Files,
            crate::config::SidebarDefaultView::Sessions => crate::sidebar::SidebarView::Sessions,
        };
        if let Some(job) = &shot {
            if job.sidebar_files {
                sidebar_view = crate::sidebar::SidebarView::Files;
            }
            workspace.showing_home = job.page != "terminal";
            if let Some(section) = job.page.strip_prefix("settings/") {
                let leaf = section.rsplit('/').next().unwrap_or(section);
                settings.open_section(leaf);
            }
            match job.open_menu {
                Some(ShotOpenMenu::NewTabProfiles) => show_profile_menu = true,
                Some(ShotOpenMenu::FontPicker) => {
                    settings.open_section("appearance");
                    settings.shot_force_select = Some("term_font");
                }
                Some(ShotOpenMenu::Language) => {
                    settings.open_section("appearance");
                    settings.shot_force_select = Some("ui_language");
                }
                Some(ShotOpenMenu::SessionContext) => {
                    workspace.showing_home = false;
                    shot_force_session_menu = true;
                }
                Some(ShotOpenMenu::Stats) => {
                    shot_open_stats = true;
                }
                Some(ShotOpenMenu::Inbox) => {
                    workspace.showing_home = false;
                    shot_open_inbox = true;
                }
                Some(ShotOpenMenu::Viewer) => {
                    workspace.showing_home = false;
                    shot_open_viewer = true;
                }
                Some(ShotOpenMenu::CloseConfirm)
                | Some(ShotOpenMenu::Update)
                | Some(ShotOpenMenu::History)
                | Some(ShotOpenMenu::Usage)
                | Some(ShotOpenMenu::Palette) => {
                    workspace.showing_home = false;
                }
                None | Some(ShotOpenMenu::TermSearch) => {}
            }
            if job.scroll_y > 0.0 {
                settings.shot_scroll_y = job.scroll_y;
                if job.open_menu == Some(ShotOpenMenu::Stats) {
                    shot_open_stats = true;
                }
            }
            shot_sidebar_projects_expanded = job.sidebar_projects_expanded;
            shot_hover_project_row = job.shot_hover_project_row;
            if job.demo_tabs > workspace.tabs.len() as u8 {
                let want = job.demo_tabs as usize;
                let profile = workspace.runnable_profile(&config.default_shell);
                while workspace.tabs.len() < want {
                    if let Err(e) = workspace.open_tab(&cc.egui_ctx, &profile, None) {
                        log::warn!("screenshot demo tab failed: {e}");
                        break;
                    }
                }
            }
            if job.demo_tabs >= 1 && (job.page == "terminal" || job.page.starts_with("settings/")) {
                const DEMO_NAMES: &[&str] = &["Matias", "junie", "opencode", "PowerShell"];
                for (tab, name) in workspace.tabs.iter_mut().zip(DEMO_NAMES) {
                    tab.session_name = (*name).into();
                    tab.title = (*name).into();
                    tab.custom_title = Some((*name).into());
                }
                if job.page == "terminal" {
                    workspace.active_tab = workspace.tabs.len().min(2).saturating_sub(1);
                    workspace.showing_home = false;
                }
            }
        }
        #[cfg(debug_assertions)]
        crate::procs::memlog("app init");
        #[cfg(windows)]
        let win_fx_stamp = Some((config.window_opacity, config.window_backdrop));
        let mut stats = StatsPanel::new(ankar_stats.clone());
        if shot_open_stats {
            stats.load_sample_snapshot();
            if let Some(y) = shot.as_ref().map(|j| j.scroll_y).filter(|&y| y > 0.0) {
                stats.shot_scroll_y = y;
            }
        }
        let mut inbox = Inbox::default();
        if shot_open_inbox {
            let name = workspace
                .tabs
                .get(workspace.active_tab)
                .map(|t| t.session_name.as_str())
                .unwrap_or("OpenCode");
            inbox.push(
                crate::inbox::Kind::Done,
                workspace.tabs.get(workspace.active_tab).map(|t| t.id).unwrap_or(1),
                name,
                format!("{name} finished working"),
            );
            inbox.toggle();
        }
        let mut term_search = TermSearch::default();
        if shot.as_ref().is_some_and(|job| job.open_menu == Some(ShotOpenMenu::TermSearch)) {
            term_search.toggle();
            *term_search.query_mut() = "err".into();
            term_search.toggle_regex();
        }
        let mut sidebar_expanded_projects = expanded_projects;
        if shot_sidebar_projects_expanded {
            let mut keys: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
            for tab in workspace.tabs.iter() {
                let label = sidebar::project_group_key(&tab.project_key);
                keys.entry(sidebar::project_group_id(&label))
                    .or_insert(label);
            }
            sidebar_expanded_projects = keys.into_values().collect();
        }
        let mut files = FileViewer::default();
        if shot_open_viewer {
            let Some(tab) = workspace.active_tab() else {
                anyhow::bail!("viewer screenshot requires an active terminal tab");
            };
            let host = (tab.id, tab.focused_pane);
            files.open_in_pane(
                &cc.egui_ctx,
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
                None,
            );
            files.host = Some(host);
            files.just_opened = false;
        }
        let mut updates = crate::update::UpdateState::load();
        if shot.as_ref().is_some_and(|job| job.open_menu == Some(ShotOpenMenu::Update)) {
            updates.load_sample_offer();
            crate::update::set_open(&cc.egui_ctx, true);
        }
        let pending_close = shot
            .as_ref()
            .filter(|job| job.open_menu == Some(ShotOpenMenu::CloseConfirm))
            .map(|_| crate::close_confirm::PendingClose::sample());
        if pending_close.is_some() {
            crate::close_confirm::set_open(&cc.egui_ctx, true);
        }
        let mut sidebar_state = SidebarState::default();
        sidebar_state.archived = archived;
        sidebar_state.expanded_projects = sidebar_expanded_projects;
        sidebar_state.show = show_sidebar;
        sidebar_state.set_view_silent(sidebar_view);
        sidebar_state.shot_force_session_menu = shot_force_session_menu;
        sidebar_state.shot_hover_project_row = shot_hover_project_row;
        if shot.as_ref().is_some_and(|job| job.open_menu == Some(ShotOpenMenu::History)) {
            if let Some(tab) = workspace.active_tab_mut() {
                tab.agent = Some("opencode".into());
                tab.detected = Some("opencode".into());
                tab.session_name = "OpenCode".into();
                tab.title = "OpenCode".into();
                let gkey = sidebar::project_group_key(&tab.project_key);
                let gid = sidebar::project_group_id(&gkey);
                let cwd = tab.cwd.clone().unwrap_or_else(|| PathBuf::from(r"C:\work"));
                if !sidebar_state
                    .expanded_projects
                    .iter()
                    .any(|g| sidebar::same_project_group(g, &gkey))
                {
                    sidebar_state.expanded_projects.push(gkey.clone());
                }
                sidebar_state.history_open.insert(gid);
                sidebar_state.history_demo = true;
                sidebar_state.history.load_sample(&gkey, cwd);
            }
        }
        let mut palette = CommandPalette::default();
        if shot.as_ref().is_some_and(|job| job.open_menu == Some(ShotOpenMenu::Palette)) {
            palette.open = true;
            palette.focus_search = false;
            palette.selected = 0;
            if sidebar_state.archived.is_empty() {
                sidebar_state.archived.push(crate::persist::ArchivedSession {
                    name: "deploy-notes".into(),
                    profile_id: config.default_shell.clone(),
                    command: None,
                    program: None,
                    args: Vec::new(),
                    cwd: Some(PathBuf::from(r"C:\work\ankar")),
                });
            }
        }
        Ok(Self {
            workspace,
            config,
            config_load_failed,
            sidebar: sidebar_state,
            show_profile_menu,
            last_sidebar_show: show_sidebar,
            sidebar_px: None,
            sidebar_slide: None,
            status: StatusTracker::default(),
            palette,
            settings,
            files,
            logos,
            stats,
            ankar_stats: ankar_stats.clone(),
            footer: ShellFooter::default(),
            usage: {
                let mut u = crate::usage_limits::UsageLimits::new(ankar_stats);
                if shot.as_ref().is_some_and(|job| job.open_menu == Some(ShotOpenMenu::Usage)) {
                    u.load_sample();
                }
                u
            },
            git: GitWatch::default(),
            changes: ChangesPane::default(),
            inbox,
            window: WindowWatch::default(),
            window_geom,
            #[cfg(windows)]
            win_fx_stamp,
            zoom_toast: None,
            font_save_due: None,
            config_toast,
            notif_toast: None,
            term_search,
            hints: None,
            pane_tab: None,
            right_pane_ratio: 0.5,
            last_pane_layout: (false, false),
            last_footer_shown: false,
            pending_cd: None,
            project_keys: Default::default(),
            session_rechecks: Default::default(),
            last_seen_submit_ms: Default::default(),
            color_check: None,
            deferred_spawns,
            restore_rx: None,
            saw_first_frame: false,
            updates,
            shot,
            demo_hold,
            shot_frames: 0,
            shot_done: None,
            tab_prev: None,
            tab_seen,
            settings_seen: None,
            pending_close,
            allow_close: false,
        })
    }

    fn request_close(&mut self, ctx: &Context, target: crate::close_confirm::CloseTarget) {
        let procs = crate::procs::snapshot();
        match crate::close_confirm::evaluate_close_request(
            &self.workspace,
            target,
            self.config.confirm_close_running,
            &procs,
        ) {
            crate::close_confirm::CloseGate::Ignore => {}
            crate::close_confirm::CloseGate::CloseNow(t) => self.execute_close(ctx, t),
            crate::close_confirm::CloseGate::Ask(pending) => {
                self.pending_close = Some(pending);
                crate::close_confirm::set_open(ctx, true);
                ctx.request_repaint();
            }
        }
    }

    fn execute_close(&mut self, ctx: &Context, target: crate::close_confirm::CloseTarget) {
        match target {
            crate::close_confirm::CloseTarget::Pane { tab_id, pane_id } => {
                if self.workspace.close_pane_by_id(tab_id, pane_id) {
                    ctx.request_repaint();
                }
            }
            crate::close_confirm::CloseTarget::Tab(tab_id) => {
                if self.workspace.close_tab_by_id(tab_id) {
                    ctx.request_repaint();
                }
            }
            crate::close_confirm::CloseTarget::Archive(tab_id) => {
                sidebar::archive_tab_by_id(ctx, &mut self.workspace, &mut self.sidebar, tab_id);
            }
            crate::close_confirm::CloseTarget::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Hidden tabs already have names. Their consoles start after this frame, off the UI thread.
    fn pump_deferred_sessions(&mut self, ctx: &Context) {
        if !self.saw_first_frame {
            self.saw_first_frame = true;
            if !self.deferred_spawns.is_empty() {
                ctx.request_repaint();
            }
            return;
        }
        if self.restore_rx.is_none() && !self.deferred_spawns.is_empty() {
            let jobs = std::mem::take(&mut self.deferred_spawns);
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = ctx.clone();
            let term_spawn = self.workspace.term_spawn.clone();
            match std::thread::Builder::new().name("ankar-restore".into()).spawn(move || {
                for job in jobs {
                    let cwd = job
                        .cwd
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "-".into());
                    log::info!(
                        "deferred pane {} spawn start: {} cwd={cwd}",
                        job.pane_id,
                        job.program
                    );
                    match crate::terminal::TerminalSession::spawn(
                        job.pane_id,
                        ctx.clone(),
                        &job.program,
                        &job.args,
                        job.cwd,
                        term_spawn.scrollback_lines,
                        term_spawn.cursor_shape,
                        term_spawn.cursor_blink,
                        &term_spawn.accent,
                        term_spawn.shell_integration,
                    ) {
                        Ok(session) => {
                            let _ = tx.send(RestoredPane {
                                tab_id: job.tab_id,
                                pane_id: job.pane_id,
                                outcome: Ok(session),
                            });
                        }
                        Err(e) => {
                            log::warn!(
                                "deferred pane {} spawn failed: {} cwd={cwd}: {e}",
                                job.pane_id,
                                job.program
                            );
                            let _ = tx.send(RestoredPane {
                                tab_id: job.tab_id,
                                pane_id: job.pane_id,
                                outcome: Err(e.to_string()),
                            });
                        }
                    }
                    ctx.request_repaint();
                }
            }) {
                Ok(_) => self.restore_rx = Some(rx),
                Err(e) => log::warn!("deferred restore thread failed: {e}"),
            }
        }
        let Some(rx) = self.restore_rx.take() else {
            return;
        };
        let mut open = true;
        loop {
            match rx.try_recv() {
                Ok(arrived) => match arrived.outcome {
                    Ok(session) => {
                        self.workspace
                            .attach_restored(arrived.tab_id, arrived.pane_id, session);
                    }
                    Err(err) => {
                        self.workspace
                            .attach_spawn_failed(arrived.tab_id, arrived.pane_id, err);
                    }
                },
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    open = false;
                    break;
                }
            }
        }
        if open {
            self.restore_rx = Some(rx);
        }
    }

    /// The "± +N -N" button / footer chip: closes the changes pane when it shows in this tab,
    /// else opens it here.
    fn toggle_changes(&mut self, shown_here: bool) {
        if shown_here {
            self.changes.close();
            self.pane_tab = None;
            return;
        }
        if self.right_pane() == RightPane::None {
            self.right_pane_ratio = 0.5;
        }
        self.changes.open_here();
    }

    /// File tree click while Home is focused: show the viewer on the last terminal tab.
    fn focus_file_viewer_from_home(&mut self, ctx: &Context) {
        if !std::mem::take(&mut self.files.just_opened) {
            return;
        }
        let tab_count = self.workspace.tabs.len();
        let active = self.workspace.active_tab;
        let tab_id = match home_file_viewer_tab_index(tab_count, active) {
            None => {
                let profile = crate::shell::default_profile();
                let cwd = new_session_cwd(self.workspace.active_tab().and_then(|t| t.cwd.as_deref()));
                match self.workspace.open_tab(ctx, &profile, Some(cwd)) {
                    Ok(id) => id,
                    Err(e) => {
                        log::warn!("file viewer from home failed to open a tab: {e}");
                        return;
                    }
                }
            }
            Some(idx) => {
                self.workspace.active_tab = idx;
                self.workspace.showing_home = false;
                self.workspace.tabs[idx].id
            }
        };
        if let Some(tab) = self.workspace.tabs.iter().find(|tab| tab.id == tab_id) {
            self.files.host = Some((tab_id, tab.focused_pane));
        }
    }

    fn sync_file_viewer_host(&mut self, ctx: &Context) {
        sync_file_viewer_host(&mut self.files, &self.workspace, ctx);
    }

    fn viewer_focused_in_active_pane(&self) -> bool {
        self.files.pane_focused
            && self.workspace.active_tab().is_some_and(|tab| {
                self.files.host == Some((tab.id, tab.focused_pane))
            })
    }

    fn draw_settings_page(&mut self, ui: &mut egui::Ui) {
        if std::mem::take(&mut self.settings.just_opened) {
            self.close_right_panes_except(RightPane::Settings);
            self.pane_tab = None;
        }
        let config_path = Config::config_path().unwrap_or_default();
        let can_save = !self.config_load_failed;
        self.config.collapsed_groups =
            sidebar::collapsed_project_groups(&self.workspace, &self.sidebar.expanded_projects);
        let area = ui.available_rect_before_wrap();
        let esc_ok = !self.popup_blocks_settings_esc();
        let (closed, action) = self.settings.draw_pane(
            ui,
            area,
            &mut self.config,
            &self.workspace.profiles,
            &config_path,
            can_save,
            &mut self.updates,
            esc_ok,
        );
        if let Some(action) = action {
            self.apply_settings_action(ui.ctx(), action);
        }
        if self.settings.take_appearance_refresh() {
            refresh_terminal_accent(&mut self.workspace, &self.config.accent);
        }
        if closed {
            self.pane_tab = None;
        }
    }

    fn apply_settings_action(&mut self, ctx: &Context, action: SettingsAction) {
        let config_path = Config::config_path().unwrap_or_default();
        match action {
            SettingsAction::OpenConfigInExplorer => {
                let _ = crate::procs::explorer().arg(&config_path).spawn();
            }
            SettingsAction::OpenConfigInViewer => {
                if config_path.is_file() {
                    self.files.open_in_pane(ctx, config_path, None);
                }
            }
            SettingsAction::OpenLogsFolder => {
                if let Ok(dir) = Config::config_dir() {
                    let _ = crate::procs::explorer().arg(dir).spawn();
                }
            }
            SettingsAction::ResetAllSettings => {
                self.config = crate::settings_logic::reset_all_settings(std::mem::take(&mut self.config));
                self.workspace.new_tab_placement = self.config.new_tab_placement;
                sync_appearance_runtime(ctx, &self.config);
                refresh_terminal_accent(&mut self.workspace, &self.config.accent);
                if !self.config_load_failed {
                    let _ = self.config.save();
                }
            }
            SettingsAction::Close => {}
        }
    }

    /// Types `cd` with a shell-appropriate quoted path into the active tab (footer picker).
    fn cd_active_shell(&mut self, dir: &std::path::Path) {
        let kind = self
            .workspace
            .active_tab()
            .map(|tab| self.workspace.profile_by_id(&tab.profile_id).kind)
            .unwrap_or_else(|| crate::shell::default_profile().kind);
        if let Some(tab) = self.workspace.active_tab_mut() {
            let pane = tab.focused_pane;
            if let Some(session) = tab.sessions.get_mut(&pane) {
                session.write(folder_pick::cd_command(kind, dir).into_bytes());
            }
        }
    }

    /// Path the footer, picker, and git chips show for the active pane, and whether a new
    /// picker click is accepted. A picker target stays shown, without writing it into the
    /// session cwd, until the shell reports that path or a different one.
    fn shown_cwd(&mut self) -> (Option<PathBuf>, bool) {
        let Some(tab) = self.workspace.active_tab() else {
            self.pending_cd = None;
            return (None, true);
        };
        let (tab_id, pane_id) = (tab.id, tab.focused_pane);
        let reported = tab
            .sessions
            .get(&pane_id)
            .map(|s| footer::footer_cwd(s.cwd().as_deref(), s.launch_cwd()).to_path_buf())
            .or_else(|| tab.cwd.clone());
        let Some(reported) = reported else {
            if self.pending_matches(tab_id, pane_id) {
                self.pending_cd = None;
            }
            return (None, true);
        };
        let held = self.pending_cd.as_ref().and_then(|(tab, pane, target, origin, at)| {
            (*tab == tab_id && *pane == pane_id).then(|| (target.clone(), origin.clone(), at.elapsed()))
        });
        let pending = held.as_ref().map(|(target, origin, elapsed)| (target.as_path(), origin.as_path(), *elapsed));
        let (shown, accept, clear) = crate::dir_picker::cwd_follow(&reported, pending);
        if clear {
            self.pending_cd = None;
        }
        (Some(shown), accept)
    }

    fn pending_matches(&self, tab_id: u64, pane_id: u64) -> bool {
        self.pending_cd.as_ref().is_some_and(|(tab, pane, _, _, _)| *tab == tab_id && *pane == pane_id)
    }

    /// Paints the swatches on top of everything, screenshots that frame, logs what came back.
    fn run_color_check(&mut self, ctx: &Context) {
        let Some((origin, done)) = &mut self.color_check else {
            return;
        };
        let origin = *origin;
        if done.as_ref().is_some_and(|d| d.load(std::sync::atomic::Ordering::SeqCst)) {
            self.color_check = None;
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::unique("color_check")));
        for (rect, color) in color_check::swatch_rects(origin).iter().zip(color_check::SWATCHES) {
            painter.rect_filled(*rect, CornerRadius::ZERO, color);
        }
        if done.is_none() {
            let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
            *done = Some(flag.clone());
            let (ppp, repaint) = (ctx.pixels_per_point(), ctx.clone());
            ctx.request_screenshot(move |image| {
                for (want, got) in color_check::read_back(&image, ppp, origin) {
                    let verdict = if got == Some(want) { "exact" } else { "MISMATCH" };
                    let got = got.map_or_else(|| "off-screen".to_owned(), color_check::hex);
                    log::info!("color check: painted {} read back {got} ({verdict})", color_check::hex(want));
                }
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
                repaint.request_repaint();
            });
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    fn apply_font_zoom(&mut self, ctx: &Context, size: f32) {
        self.config.font_size = size;
        self.hints = None;
        if self.config.in_app_toasts {
            self.zoom_toast = Some((size, std::time::Instant::now()));
        }
        resize_now(&mut self.workspace);
        self.schedule_font_save(ctx);
    }

    fn apply_palette_action(&mut self, ctx: &Context, action: PaletteAction) {
        if let Some((tab_id, pane_id)) = self.palette.take_return_focus() {
            if let Some(tab) = self.workspace.active_tab_mut() {
                if tab.id == tab_id && tab.sessions.contains_key(&pane_id) {
                    tab.focused_pane = pane_id;
                }
            }
        }
        ctx.request_repaint();

        match action {
            PaletteAction::Shortcut(shortcut) => {
                let non_term_pane_focused = self.viewer_focused_in_active_pane() || self.stats.focused;
                let mut hints_opened = false;
                let mut hints_active = self.hints.is_some();
                let mut hint_requested = false;
                let mut close_request = None;
                let mut font_zoom = None;
                let pinned = dispatch_shortcut_action(
                    ctx,
                    shortcut,
                    Key::Space,
                    &mut self.workspace,
                    &mut self.show_profile_menu,
                    &mut self.sidebar,
                    &mut self.palette,
                    &mut self.settings,
                    &mut self.stats,
                    &mut self.term_search,
                    &mut self.hints,
                    &mut hints_active,
                    &mut hint_requested,
                    &mut self.config,
                    &mut self.tab_prev,
                    &mut self.tab_seen,
                    &mut close_request,
                    &mut font_zoom,
                );
                if hint_requested {
                    if let Some(next) = try_open_hints(
                        ctx,
                        &self.workspace,
                        self.palette.open,
                        self.settings.open,
                        non_term_pane_focused,
                        &mut self.term_search,
                    ) {
                        self.hints = Some(next);
                        hints_opened = true;
                    }
                }
                let _ = hints_opened;
                if let Some(size) = font_zoom {
                    self.apply_font_zoom(ctx, size);
                }
                if let Some(target) = close_request {
                    self.request_close(ctx, target);
                }
                if pinned && !self.config_load_failed {
                    let _ = self.config.save();
                }
            }
            PaletteAction::FocusTab(i) => {
                if i < self.workspace.tabs.len() {
                    self.workspace.active_tab = i;
                    self.workspace.showing_home = false;
                }
            }
            PaletteAction::OpenProfile(id) => {
                let profile = self.workspace.runnable_profile(&id);
                let cwd = self.workspace.new_tab_cwd(&self.config);
                let _ = self.workspace.open_tab(ctx, &profile, Some(cwd));
            }
            PaletteAction::RunLauncher(launcher) => {
                let cwd = self.workspace.active_tab().and_then(|t| t.cwd.clone());
                let _ = launchers::run_launcher(ctx, &mut self.workspace, &launcher, cwd);
            }
            PaletteAction::OpenLogFolder => {
                if let Ok(dir) = Config::config_dir() {
                    if let Err(e) = crate::procs::explorer().arg(&dir).spawn() {
                        log::warn!("could not open {}: {e}", dir.display());
                    }
                }
            }
            PaletteAction::ColorCheck => {
                self.color_check = Some((ctx.content_rect().center() - Vec2::new(48.0, 16.0), None));
            }
            PaletteAction::OpenScrollbackViewer => {
                let lang = self.config.language;
                if let Some(tab) = self.workspace.active_tab() {
                    if let Some(session) = tab.sessions.get(&tab.focused_pane) {
                        let title = format!("{} - {}", t(lang, Msg::ScrollbackTitle), tab.bar_title());
                        let text = session.scrollback_text();
                        self.files.open_text_in_pane(ctx, title, text);
                    }
                }
            }
            PaletteAction::RestoreArchived(i) => {
                if i < self.sidebar.archived.len() {
                    let arch = self.sidebar.archived.remove(i);
                    if let (Some(prog), args) = (arch.program.clone(), arch.args.clone()) {
                        let _ = self.workspace.open_command_tab(
                            ctx,
                            &arch.name,
                            &prog,
                            &args,
                            arch.cwd,
                        );
                    } else {
                        let profile = self.workspace.profile_by_id(&arch.profile_id);
                        let _ = self.workspace.open_tab(ctx, &profile, arch.cwd);
                        if let Some(tab) = self.workspace.active_tab_mut() {
                            tab.session_name = arch.name;
                            tab.command = arch.command;
                            tab.program = arch.program;
                            tab.args = arch.args;
                        }
                    }
                    self.workspace.mark_dirty();
                }
            }
        }
    }

    fn apply_hint_target(&mut self, ctx: &Context, target: &hints::HintTarget, open: bool) {
        let Some(tab) = self.workspace.active_tab() else {
            return;
        };
        let Some(session) = tab.sessions.get(&tab.focused_pane) else {
            return;
        };
        let session_id = session.id();
        let cwd = footer::footer_cwd(session.cwd().as_deref(), session.launch_cwd()).to_path_buf();
        match hints::resolve_action(target, open, Some(&cwd)) {
            hints::HintOutcome::Copy(text) => ctx.copy_text(text),
            hints::HintOutcome::OpenUrl(url) => {
                TerminalView::open_external_url(ctx, session_id, &url);
            }
            hints::HintOutcome::OpenFile { path, line } => {
                self.files.open_in_pane(ctx, path, line);
            }
        }
    }

    const FONT_SAVE_DEBOUNCE: Duration = Duration::from_millis(600);

    fn schedule_font_save(&mut self, ctx: &Context) {
        let due = std::time::Instant::now() + Self::FONT_SAVE_DEBOUNCE;
        self.font_save_due = Some(due);
        ctx.request_repaint_after(Self::FONT_SAVE_DEBOUNCE);
    }

    fn flush_font_save_if_due(&mut self, ctx: &Context) {
        let Some(due) = self.font_save_due else {
            return;
        };
        if std::time::Instant::now() < due {
            ctx.request_repaint_after(due.saturating_duration_since(std::time::Instant::now()));
            return;
        }
        self.font_save_due = None;
        if !self.config_load_failed {
            self.config.collapsed_groups =
                sidebar::collapsed_project_groups(&self.workspace, &self.sidebar.expanded_projects);
            let _ = self.config.save();
        }
    }

    /// After two painted frames, write a PNG of this viewport and close. Does not touch config.
    fn capture_shot(&mut self, ctx: &Context) {
        let Some(path) = self.shot.as_ref().map(|s| s.path.clone()) else {
            return;
        };
        if let Some(flag) = &self.shot_done {
            if flag.load(std::sync::atomic::Ordering::SeqCst) {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint();
            }
            return;
        }
        if self.shot_frames < 2 {
            self.shot_frames += 1;
            ctx.request_repaint();
            return;
        }
        let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.shot_done = Some(flag.clone());
        let repaint = ctx.clone();
        ctx.request_screenshot(move |image| {
            match write_shot_png(&path, &image) {
                Ok(()) => {
                    log::info!("screenshot wrote {}", path.display());
                    eprintln!("ankar: wrote {}", path.display());
                }
                Err(err) => {
                    log::error!("screenshot: {err:#}");
                    eprintln!("ankar: screenshot: {err:#}");
                }
            }
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
            repaint.request_repaint();
        });
    }

    fn sync_agent_sessions(&mut self, ctx: &Context, turn_events: &crate::status::TurnEvents) {
        use crate::agent_history::{resolve_pane_session, HistoryAgent, PaneSessionQuery};

        // 0. Instant reset when the user submits `/new` or `/clear` on the prompt line.
        for tab in &mut self.workspace.tabs {
            let focused_id = tab.focused_pane;
            let sole = tab.sessions.len() == 1;
            let primary_id = if tab.sessions.contains_key(&focused_id) {
                Some(focused_id)
            } else if sole {
                tab.sessions.keys().next().copied()
            } else {
                None
            };
            let Some(pane_id) = primary_id else {
                continue;
            };
            let reset_hit = tab
                .sessions
                .get_mut(&pane_id)
                .is_some_and(|s| s.take_session_reset());
            if !reset_hit {
                continue;
            }
            let agent = tab
                .sessions
                .get(&pane_id)
                .and_then(|s| s.agent().agent_name)
                .as_deref()
                .or(tab.agent.as_deref())
                .or(tab.detected.as_deref())
                .and_then(HistoryAgent::from_name)
                .or_else(|| crate::usage_limits::history_agent_for_tab(tab));
            let Some(agent) = agent else {
                continue;
            };
            let old_title = tab.session_title.clone().or_else(|| {
                let old_id = tab.resumed_session_id.as_deref()?;
                self.sidebar
                    .history
                    .sessions()
                    .iter()
                    .find(|s| s.agent == agent && s.id == old_id && s.has_title)
                    .map(|s| s.title.clone())
            });
            if let Some(session) = tab.sessions.get(&pane_id) {
                session.clear_agent_session_report();
            }
            tab.reset_agent_session(agent, pane_id, old_title.as_deref(), &self.config);
            self.status.reset_tab_turn(tab.id);
            self.workspace.dirty = true;
        }

        // 1. Apply any direct OSC 7501 session_id / title updates immediately (no I/O).
        let mut osc_switched_agents: Vec<HistoryAgent> = Vec::new();
        for tab in &mut self.workspace.tabs {
            let focused_id = tab.focused_pane;
            let sole = tab.sessions.len() == 1;
            let Some((pane_id, session)) = tab
                .sessions
                .get(&focused_id)
                .map(|s| (focused_id, s))
                .or_else(|| {
                    sole.then(|| tab.sessions.iter().next().map(|(&id, s)| (id, s)))
                        .flatten()
                })
            else {
                continue;
            };
            let info = session.agent();
            let Some(reported) = info.session_id.as_deref().filter(|s| !s.is_empty()) else {
                continue;
            };
            let agent = info
                .agent_name
                .as_deref()
                .or(tab.agent.as_deref())
                .or(tab.detected.as_deref())
                .and_then(HistoryAgent::from_name)
                .or_else(|| crate::usage_limits::history_agent_for_tab(tab));
            let Some(agent) = agent else {
                continue;
            };
            let mut cleared_stale = false;
            if tab.custom_title.is_some() {
                if let Some(old_id) = tab.resumed_session_id.as_deref() {
                    if old_id != reported {
                        let old_title = self
                            .sidebar
                            .history
                            .sessions()
                            .iter()
                            .find(|s| s.agent == agent && s.id == old_id && s.has_title)
                            .map(|s| s.title.as_str());
                        cleared_stale = tab.clear_stale_resumed_custom_title(old_title);
                    }
                }
            }
            let prev_id = tab.resumed_session_id.clone();
            let prev_title = tab.session_title.clone();
            let switched = tab.apply_session_update(agent, reported.to_string(), info.title.clone());
            let launch_updated = tab.sync_resume_launch(agent, pane_id, reported, &self.config);
            if switched {
                self.status.reset_tab_turn(tab.id);
                if !osc_switched_agents.contains(&agent) {
                    osc_switched_agents.push(agent);
                }
            }
            if tab.resumed_session_id != prev_id
                || tab.session_title != prev_title
                || cleared_stale
                || launch_updated
            {
                self.workspace.dirty = true;
            }
        }

        // 2. Request off-thread per-agent history checks on turn start/end, new submit (e.g. `/new`), or OSC switch.
        let mut submitted_agents: Vec<HistoryAgent> = Vec::new();
        let mut live_panes: std::collections::HashSet<(u64, u64)> = std::collections::HashSet::new();
        for tab in &self.workspace.tabs {
            for (&pane_id, session) in &tab.sessions {
                live_panes.insert((tab.id, pane_id));
                let Some(sub_ms) = session.last_submit_ms() else {
                    continue;
                };
                let prev = self.last_seen_submit_ms.get(&(tab.id, pane_id)).copied().unwrap_or(0);
                if sub_ms > prev {
                    self.last_seen_submit_ms.insert((tab.id, pane_id), sub_ms);
                    let info = session.agent();
                    if let Some(agent) = info
                        .agent_name
                        .as_deref()
                        .and_then(HistoryAgent::from_name)
                        .or_else(|| crate::usage_limits::history_agent_for_tab(tab))
                    {
                        if !submitted_agents.contains(&agent) {
                            submitted_agents.push(agent);
                        }
                    }
                }
            }
        }
        self.last_seen_submit_ms.retain(|k, _| live_panes.contains(k));

        let now = std::time::Instant::now();
        for &agent in turn_events
            .ended
            .iter()
            .chain(osc_switched_agents.iter())
            .chain(submitted_agents.iter())
        {
            self.session_rechecks.schedule_after_turn_end(agent, now);
        }
        for agent in turn_events
            .started
            .iter()
            .chain(turn_events.ended.iter())
            .chain(osc_switched_agents.iter())
            .chain(submitted_agents.iter())
        {
            self.sidebar.history.request_agent_check(ctx, *agent);
        }
        for agent in self.session_rechecks.take_due(now) {
            self.sidebar.history.request_agent_check(ctx, agent);
        }
        if let Some(wait) = self.session_rechecks.next_wakeup(now) {
            ctx.request_repaint_after(wait);
        }

        // 3. Poll completed checks and resolve panes against fresh metadata.
        let ready = self.sidebar.history.poll_agent_checks();
        if ready.is_empty() {
            return;
        }
        let mut queries = Vec::new();
        for tab in &self.workspace.tabs {
            let group_key = crate::sidebar::project_group_key(&tab.project_key);
            for (&pane_id, session) in &tab.sessions {
                let info = session.agent();
                let Some(agent) = info
                    .agent_name
                    .as_deref()
                    .and_then(HistoryAgent::from_name)
                    .or_else(|| crate::usage_limits::history_agent_for_tab(tab))
                else {
                    continue;
                };
                let Some(cwd) = session.cwd().or_else(|| tab.cwd.clone()) else {
                    continue;
                };
                queries.push(PaneSessionQuery {
                    tab_id: tab.id,
                    pane_id,
                    agent,
                    group_key: group_key.clone(),
                    cwd,
                    agent_pids: info.subtree_pids.clone(),
                    agent_started_ms: info
                        .agent_started_ms
                        .unwrap_or_else(|| session.spawned_ms())
                        .max(session.session_reset_ms().unwrap_or(0)),
                    reported_id: info.session_id.clone(),
                    reported_title: info.title.clone(),
                    current_session_id: tab
                        .resumed_session_id
                        .clone()
                        .or_else(|| info.current_session_id().map(str::to_string)),
                    last_submit_ms: session.last_submit_ms(),
                });
            }
        }
        for (agent, fresh) in ready {
            let mut any_switched = false;
            let mut any_changed = false;
            let mut total_primary_count = 0usize;
            let mut resolved_primary_count = 0usize;
            let mut titled_primary_count = 0usize;
            let mut any_awaiting_post_submit = false;
            let mut order: Vec<usize> = queries
                .iter()
                .enumerate()
                .filter(|(_, q)| q.agent == agent)
                .map(|(i, _)| i)
                .collect();
            for &idx in &order {
                let q = &queries[idx];
                if let Some(tab) = self.workspace.tabs.iter().find(|t| t.id == q.tab_id) {
                    if q.pane_id == tab.focused_pane || tab.sessions.len() == 1 {
                        total_primary_count += 1;
                    }
                }
            }
            // Resolve already-claimed tabs first so unmatched siblings cannot steal their session.
            order.sort_by_key(|&i| {
                let q = &queries[i];
                u8::from(q.reported_id.is_none() && q.current_session_id.is_none())
            });
            for idx in order {
                let Some(resolved) = resolve_pane_session(&queries[idx], &queries, &fresh) else {
                    continue;
                };
                queries[idx].current_session_id = Some(resolved.id.clone());
                let q = &queries[idx];
                let Some(tab) = self.workspace.tabs.iter_mut().find(|t| t.id == q.tab_id) else {
                    continue;
                };
                let pane_count = tab.sessions.len();
                let is_primary = q.pane_id == tab.focused_pane || pane_count == 1;
                if let Some(session) = tab.sessions.get(&q.pane_id) {
                    session.set_resolved_session_id(Some(resolved.id.clone()));
                }
                if is_primary {
                    resolved_primary_count += 1;
                    let mut cleared_stale = false;
                    if tab.custom_title.is_some() {
                        if let Some(old_id) = tab.resumed_session_id.as_deref() {
                            if old_id != resolved.id {
                                let old_title = fresh
                                    .iter()
                                    .chain(self.sidebar.history.sessions().iter())
                                    .find(|s| s.agent == agent && s.id == old_id && s.has_title)
                                    .map(|s| s.title.as_str());
                                cleared_stale = tab.clear_stale_resumed_custom_title(old_title);
                            }
                        }
                    }
                    let matched_updated_ms = fresh
                        .iter()
                        .find(|s| s.agent == agent && s.id == resolved.id)
                        .map(|s| s.updated_ms);
                    let prev_id = tab.resumed_session_id.clone();
                    let prev_title = tab.session_title.clone();
                    let switched = tab.apply_session_update(agent, resolved.id, resolved.title);
                    let launch_updated = tab
                        .resumed_session_id
                        .clone()
                        .is_some_and(|id| tab.sync_resume_launch(agent, q.pane_id, &id, &self.config));
                    if switched {
                        self.status.reset_tab_turn(tab.id);
                        any_switched = true;
                    } else if let (Some(sub), Some(upd)) = (q.last_submit_ms, matched_updated_ms) {
                        if !crate::agent_history::meets_threshold(upd, sub) {
                            any_awaiting_post_submit = true;
                        }
                    }
                    if tab.session_title.as_deref().is_some_and(|s| !s.is_empty()) {
                        titled_primary_count += 1;
                    }
                    if tab.resumed_session_id != prev_id
                        || tab.session_title != prev_title
                        || cleared_stale
                        || launch_updated
                    {
                        any_changed = true;
                        self.workspace.dirty = true;
                    }
                }
            }
            if any_changed || self.sidebar.history.has_loaded() {
                self.sidebar.history.merge_agent(agent, fresh);
            }
            if (any_switched || any_changed)
                && total_primary_count > 0
                && resolved_primary_count == total_primary_count
                && titled_primary_count == total_primary_count
                && !any_awaiting_post_submit
            {
                self.session_rechecks.cancel(agent);
            }
        }
    }
}

#[cfg(debug_assertions)]
fn log_startup_textures(ctx: &egui::Context) {
    if std::env::var_os("ANKAR_MEMLOG").as_deref() != Some(std::ffi::OsStr::new("1")) {
        return;
    }
    let (w, h, fill, faces) = ctx.fonts(|f| {
        let [w, h] = f.font_image_size();
        let faces: Vec<&str> = f.definitions().font_data.keys().map(String::as_str).collect();
        (w, h, f.font_atlas_fill_ratio(), faces.join(" "))
    });
    log::info!("mem font atlas: {w}x{h} fill {fill:.2} faces {faces}");
    let tex = ctx.tex_manager();
    let tex = tex.read();
    let mut total = 0usize;
    for (_, meta) in tex.allocated() {
        total += meta.bytes_used();
        log::info!(
            "mem tex: {} {}x{} {:.2} MB",
            meta.name,
            meta.size[0],
            meta.size[1],
            meta.bytes_used() as f64 / (1024.0 * 1024.0)
        );
    }
    log::info!(
        "mem egui textures: {} totalling {:.2} MB",
        tex.num_allocated(),
        total as f64 / (1024.0 * 1024.0)
    );
}

impl eframe::App for AnkarApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // shortcut: 2048 is egui's default atlas side; GL_MAX_TEXTURE_SIZE (16384) makes a 2 MB strip for 12 px glyphs. Raise it if the atlas fill ratio stays high.
        raw_input.max_texture_side = Some(raw_input.max_texture_side.unwrap_or(2048).min(2048));
        if log::log_enabled!(log::Level::Trace) {
            log_input_events(
                &raw_input.events,
                ctx.input(|input| input.modifiers),
                ctx.memory(|m| m.focused()),
            );
        }
    }

    /// eframe's default is translucent #0C0C0C, which shows through unpainted gaps.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        crate::window_watch::log_repaint_tick(ui.ctx());
        if self.shot.is_none() {
            self.updates.tick(ui.ctx(), self.config.check_updates);
        }
        if self.updates.take_quit() {
            self.allow_close = true;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Second entry: the first frame has already been painted.
        #[cfg(debug_assertions)]
        {
            static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if SEEN.swap(true, std::sync::atomic::Ordering::Relaxed)
                && !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed)
            {
                crate::procs::memlog("first frame");
                if !self.files.syntect_loaded() {
                    crate::procs::memlog("syntect: not loaded");
                }
                if std::env::var_os("ANKAR_MEMLOG").as_deref() == Some(std::ffi::OsStr::new("1")) {
                    log_startup_textures(ui.ctx());
                    let _ = std::thread::Builder::new().name("ankar-mem-idle".into()).spawn(|| {
                        std::thread::sleep(std::time::Duration::from_secs(30));
                        crate::procs::memlog("idle 30s");
                    });
                }
            }
        }
        let seen_a_frame = self.saw_first_frame;
        self.workspace.poll_spawns();
        self.pump_deferred_sessions(ui.ctx());
        self.workspace.poll_profiles();
        if seen_a_frame {
            remember_window_geom(&mut self.window_geom, frame);
        }
        let (window, dpi_changed) = self.window.frame(ui.ctx());
        crate::terminal::hold_layout(window.layout_untrusted());
        crate::procs::publish_interest(&self.workspace);
        crate::procs::ensure_watcher(ui.ctx());
        let procs_dirty = crate::procs::take_dirty();
        if procs_dirty {
            crate::procs::probe(&mut self.workspace);
        }
        if !window.minimized && dpi_changed {
            // New cell metrics: apply the new grid at once instead of painting the old one
            // at the new scale for a debounce.
            resize_now(&mut self.workspace);
        }
        let focused = ui.input(|i| i.focused);
        let mut turn_events = self.status.tick(
            &mut self.workspace,
            &self.config,
            focused,
            self.config.language,
            &mut self.inbox,
        );
        if let Some(toast) = turn_events.in_app_toast.take() {
            self.notif_toast = Some((toast, std::time::Instant::now()));
        }
        if let Some(delay) = turn_events.next_timeout_in {
            ui.ctx()
                .request_repaint_after(delay.max(Duration::from_millis(100)));
        }
        self.sync_agent_sessions(ui.ctx(), &turn_events);
        self.usage.poll();
        let running_usage = self.usage.active_agents(&self.workspace);
        self.usage.sync_running(ui.ctx(), &running_usage, &self.config);
        for agent in turn_events.ended {
            self.usage.on_turn_ended(ui.ctx(), agent, &self.config);
        }
        if let Some(pending) = &self.pending_close {
            let alive = crate::close_confirm::target_exists_with_alive_pane(&self.workspace, pending);
            let only_wsl = !pending.demo
                && !pending.items.is_empty()
                && pending
                    .items
                    .iter()
                    .all(|it| matches!(it.what, crate::close_confirm::RunningWhat::WslBusy));
            let still_running = if !alive
                || crate::close_confirm::all_agents_known_idle(&self.workspace, pending)
            {
                false
            } else if only_wsl {
                crate::close_confirm::target_still_running(&self.workspace, pending, &[])
            } else if procs_dirty && !pending.demo {
                let procs = crate::procs::snapshot();
                crate::close_confirm::target_still_running(&self.workspace, pending, &procs)
            } else {
                true
            };
            if !still_running {
                self.pending_close = None;
            }
        }
        crate::close_confirm::set_open(ui.ctx(), self.pending_close.is_some());
        if let Ok(mut store) = self.ankar_stats.lock() {
            store.tick(&self.workspace);
        }
        // Check close_requested BEFORE the minimized early return so taskbar-thumbnail close asks.
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            let need_probe = self.config.warn_quit_running
                && !self.allow_close
                && self.shot.is_none()
                && !self.demo_hold;
            let running = if need_probe {
                let procs = crate::procs::snapshot();
                crate::close_confirm::running_for_target(
                    &self.workspace,
                    &crate::close_confirm::CloseTarget::Quit,
                    &procs,
                )
            } else {
                Vec::new()
            };
            if crate::close_confirm::should_confirm_quit(crate::close_confirm::QuitCheckInput {
                warn_quit_running: self.config.warn_quit_running,
                allow_close: self.allow_close,
                is_screenshot: self.shot.is_some(),
                demo_hold: self.demo_hold,
                update_quit: false,
                has_running: !running.is_empty(),
            }) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if window.minimized {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                self.pending_close = Some(crate::close_confirm::PendingClose::quit(running));
                crate::close_confirm::set_open(ui.ctx(), true);
                ui.ctx().request_repaint();
            }
        }
        // Minimized: do not draw. Drawing is what schedules the next frame (spinners, blink).
        if window.minimized {
            return;
        }

        if self.workspace.dirty
            && !self.demo_hold
            && self.shot.is_none()
            && self.workspace.last_autosave.elapsed() >= Duration::from_secs(30)
        {
            if let Err(e) = persist::save_workspace(
                &self.workspace,
                &self.sidebar.archived,
                &self.sidebar.expanded_projects,
            ) {
                log::warn!("autosave failed: {e}");
            } else {
                self.workspace.dirty = false;
                self.workspace.skip_save_until_dirty = false;
                self.workspace.last_autosave = std::time::Instant::now();
            }
        }

        let active = self.workspace.active_tab;
        for (i, tab) in self.workspace.tabs.iter_mut().enumerate() {
            let tab_visible = i == active;
            for session in tab.sessions.values_mut() {
                session.set_visible(tab_visible);
                if !tab_visible {
                    session.release_snapshot();
                } else {
                    session.restore_scrollback();
                }
            }
        }

        {
            let mut cwd_dirty = false;
            for tab in &mut self.workspace.tabs {
                let Some(session) = tab.sessions.get(&tab.focused_pane) else {
                    continue;
                };
                let new_cwd =
                    footer::footer_cwd(session.cwd().as_deref(), session.launch_cwd()).to_path_buf();
                if tab.cwd.as_ref() != Some(&new_cwd) {
                    // The sidebar group follows the shell (OSC 7) into another project.
                    tab.project_key = cached_project_key(&mut self.project_keys, &new_cwd);
                    tab.cwd = Some(new_cwd);
                    cwd_dirty = true;
                }
            }
            if cwd_dirty {
                self.workspace.mark_dirty();
            }
        }

        let files_panel = self.sidebar.show && self.sidebar.view == SidebarView::Files;
        let active_tab = self.workspace.active_tab();
        let tab_id = active_tab.map(|t| t.id);
        let cwd = active_tab.and_then(|t| t.cwd.clone());
        self.files.sync_shell_cwd(tab_id, cwd, files_panel);

        let active_id = self.workspace.active_tab().map(|t| t.id);
        if active_id != self.tab_seen {
            if self.tab_seen.is_some() {
                self.tab_prev = self.tab_seen;
            }
            self.tab_seen = active_id;
        }
        let close_modal_open = self.pending_close.is_some();
        if !self.settings.is_rebinding() && !close_modal_open {
            if let Some(size) = ui.input_mut(|i| {
                let map = shortcuts::keymap(&self.config.shortcuts);
                zoom_request(i, self.config.font_size, &map)
            }) {
                self.apply_font_zoom(ui.ctx(), size);
            }
        }
        self.flush_font_save_if_due(ui.ctx());
        sync_appearance_runtime(ui.ctx(), &self.config);
        #[cfg(windows)]
        {
            let stamp = (self.config.window_opacity, self.config.window_backdrop);
            if self.win_fx_stamp != Some(stamp) {
                if let Some(window) = frame.winit_window() {
                    crate::win_effect::apply(window, &self.config);
                    self.win_fx_stamp = Some(stamp);
                }
            }
        }
        self.workspace.term_spawn = crate::config::TermSpawnOpts::from(&self.config);
        self.workspace.restart_requested_panes(ui.ctx());
        self.workspace.new_tab_placement = self.config.new_tab_placement;
        self.files.sync_config(ui.ctx(), &self.config);

        let mut hints_opened_this_frame = false;
        let mut hints_active_this_frame = self.hints.is_some();
        let focus_before_shortcuts = self
            .workspace
            .active_tab()
            .map(|tab| (tab.id, tab.focused_pane));
        let non_term_pane_focused = self.viewer_focused_in_active_pane() || self.stats.focused;
        let mut close_request: Option<crate::close_confirm::CloseTarget> = None;
        if !close_modal_open
            && handle_shortcuts(
                ui,
                &mut self.workspace,
                &mut self.show_profile_menu,
                &mut self.sidebar,
                &mut self.palette,
                &mut self.settings,
                &mut self.stats,
                &mut self.term_search,
                &mut self.hints,
                &mut hints_opened_this_frame,
                &mut hints_active_this_frame,
                non_term_pane_focused,
                &mut self.config,
                &mut self.tab_prev,
                &mut self.tab_seen,
                &mut close_request,
            )
            && !self.config_load_failed
        {
            let _ = self.config.save();
        }
        if let Some(target) = close_request.take() {
            self.request_close(ui.ctx(), target);
        }
        if focus_before_shortcuts.is_some_and(|(tab_id, pane_id)| {
            self.workspace.active_tab().is_some_and(|tab| {
                tab.id == tab_id
                    && tab.focused_pane != pane_id
                    && self.files.host == Some((tab_id, pane_id))
            })
        }) {
            self.files.pane_focused = false;
        }

        if self.hints.is_some() {
            let keep = ui.input(|i| i.focused)
                && !self.workspace.showing_home
                && !self.palette.open
                && !self.settings.open
                && !self.viewer_focused_in_active_pane()
                && !self.stats.focused
                && self
                    .workspace
                    .active_tab()
                    .and_then(|tab| {
                        let session = tab.sessions.get(&tab.focused_pane)?;
                        let state = self.hints.as_mut()?;
                        if session.id() != state.pane_id
                            || session.is_exited()
                            || TerminalView::has_modal(ui.ctx(), session.id())
                        {
                            return None;
                        }
                        state
                            .sync_viewport_with_osc8(
                                session.display_offset(),
                                session.grid(),
                                session.last_output_at(),
                                || (session.viewport_rows(), session.snapshot().osc8_links.clone()),
                            )
                            .then_some(())
                    })
                    .is_some();
            if !keep {
                self.hints = None;
            }
        }
        if self.hints.is_some() || hints_active_this_frame {
            let completed = ui.input_mut(|i| {
                hints::capture_input(
                    &mut self.hints,
                    i,
                    hints_opened_this_frame,
                    hints_active_this_frame,
                )
            });
            if let Some((target, open)) = completed {
                self.apply_hint_target(ui.ctx(), &target, open);
            }
        }

        let (shown_cwd, accept_cd) = self.shown_cwd();
        if let Some((_, _, _, _, at)) = self.pending_cd.as_ref().filter(|_| !accept_cd) {
            let left = Duration::from_secs(1).saturating_sub(at.elapsed());
            ui.ctx().request_repaint_after(left);
        }
        let project_key = self.workspace.active_tab().map(|t| match shown_cwd.as_ref() {
            Some(shown) if t.cwd.as_ref() != Some(shown) => cached_project_key(&mut self.project_keys, shown),
            _ => t.project_key.clone(),
        });
        let mut open_keys: Vec<String> = self.workspace.tabs.iter().map(|t| t.project_key.clone()).collect();
        if let Some(key) = &project_key {
            if !open_keys
                .iter()
                .any(|k| persist::same_path_ci(std::path::Path::new(k), std::path::Path::new(key)))
            {
                open_keys.push(key.clone());
            }
        }
        self.git.refresh(ui.ctx(), project_key.as_deref(), &open_keys);
        let git = self.git.snapshot();
        let active_id = self.workspace.active_tab().map(|t| t.id);
        let changes_shown = self.right_pane() == RightPane::Changes && self.pane_tab.is_some() && self.pane_tab == active_id;

        // Our own title bar, full width above the sidebar (Warp layout): the OS frame is gone.
        let profile_menu_was_open = self.show_profile_menu;
        egui::Panel::top("tab_bar")
            .exact_size(TAB_BAR_H)
            .frame(Frame::NONE.fill(ui_theme::BG))
            .show_separator_line(false)
            .show(ui, |ui| {
                let changes = git.root.as_ref().map(|_| git.totals().map_or((0, 0), |t| (t.1, t.2)));
                let active_voice_agent = if self.workspace.showing_home {
                    None
                } else {
                    self.workspace.active_tab().and_then(|tab| {
                        let pane_id = tab.focused_pane;
                        let session = tab.sessions.get(&pane_id)?;
                        if session.is_exited() {
                            return None;
                        }
                        let allow_tab_fallback = tab
                            .pane_launch
                            .get(&pane_id)
                            .map(|l| l.profile_id == "command")
                            .unwrap_or(true);
                        crate::voice_controls::detect_for_pane(
                            session.agent().agent_name.as_deref(),
                            tab.agent.as_deref(),
                            tab.detected.as_deref(),
                            allow_tab_fallback,
                        )
                    })
                };
                let clicks = draw_tab_bar(
                    ui,
                    &mut self.workspace,
                    &mut self.show_profile_menu,
                    &self.config,
                    &mut self.logos,
                    self.sidebar.show,
                    BarRight {
                        changes: changes.map(|c| (c, changes_shown)),
                        inbox_open: self.inbox.is_open(),
                        inbox_unread: self.inbox.has_items(),
                        inbox_needs: self.inbox.has_needs_you(),
                        updates: &mut self.updates,
                        usage: &mut self.usage,
                        running_usage: &running_usage,
                        active_voice_agent,
                    },
                );
                if let (Some(agent), Some(action)) = (active_voice_agent, clicks.voice_action) {
                    if let Some(tab) = self.workspace.active_tab_mut() {
                        let pane_id = tab.focused_pane;
                        if let Some(session) = tab.sessions.get_mut(&pane_id) {
                            let snap = session.snapshot();
                            let bytes = crate::voice_controls::action_bytes(
                                agent,
                                action,
                                snap.win32_input_mode,
                                snap.mode,
                            );
                            if !bytes.is_empty() {
                                session.write(bytes);
                            }
                        }
                    }
                }
                if clicks.reopen_sidebar {
                    self.sidebar.show = true;
                }
                if clicks.stats {
                    self.stats.toggle();
                }
                if clicks.settings {
                    self.settings.toggle();
                }
                if clicks.changes {
                    self.toggle_changes(changes_shown);
                }
                if clicks.tab && self.settings.open {
                    self.settings.close();
                    self.pane_tab = None;
                }
                if clicks.inbox {
                    self.inbox.toggle();
                }
                if let Some(id) = clicks.close_tab {
                    self.request_close(ui.ctx(), crate::close_confirm::CloseTarget::Tab(id));
                }
                if let Some(id) = self.inbox.show(ui.ctx(), clicks.inbox_rect, active_id, self.config.language) {
                    if let Some(i) = self.workspace.tabs.iter().position(|t| t.id == id) {
                        self.workspace.active_tab = i;
                        self.workspace.showing_home = false;
                    }
                }
            });
        self.updates.draw_popover(ui, self.config.language, running_terminals(&self.workspace));
        self.usage.draw_popover(ui.ctx(), &self.config, &mut self.logos);

        // Manual panel widths — egui's built-in SidePanel resize fought PanelState
        // and bounced on release. We own the width via exact_size + drag handles.
        let width = self.sidebar_drawn_width(ui.ctx());
        let mut sidebar_close = None;
        if width >= 1.0 {
            let panel = egui::Panel::left("sidebar_v6")
                .exact_size(width)
                .resizable(false)
                .frame(Frame::NONE.fill(ui_theme::BG))
                .show_separator_line(false)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_clip_rect(ui.max_rect());
                    sidebar_close = sidebar::draw(
                        ui,
                        &mut self.workspace,
                        &mut self.config,
                        &mut self.sidebar,
                        &mut self.files,
                        &mut self.logos,
                        !self.config_load_failed,
                    );
                });

            let resize = drag_resize_edge(
                ui,
                ui.scope_id().with("sidebar_resize_v6"),
                panel.response.rect.right(),
                panel.response.rect.y_range(),
            );
            if resize.dragged() {
                let dx = ui.input(|i| i.pointer.delta().x);
                self.config.sidebar_width = Config::clamp_sidebar_width(width + dx);
            }
            if resize.drag_stopped() {
                resize_now(&mut self.workspace);
                if !self.config_load_failed {
                    let _ = self.config.save();
                }
            }
        }
        if let Some(target) = sidebar_close {
            self.request_close(ui.ctx(), target);
        }

        // The tree is dropped (caches, highlighter) while the sidebar is not showing it.
        if !(self.sidebar.show && self.sidebar.view == SidebarView::Files) {
            self.files.release();
        }

        let recent_dirs = if self.show_profile_menu {
            recent_dirs(&self.workspace, self.files.root.as_ref())
        } else {
            Vec::new()
        };
        if self.show_profile_menu {
            let profile_menu_id = egui::Id::unique("profile_menu");
            let plus = ui.ctx().data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("ankar_plus_anchor")));
            let screen = ui.ctx().content_rect();
            let (pos, pivot) = profile_menu_anchor(plus, screen);
            let menu_area = egui::Area::new(profile_menu_id)
                .order(egui::Order::Foreground)
                .pivot(pivot)
                .fixed_pos(pos)
                .constrain(true)
                .show(ui.ctx(), |ui| {
                    ui_theme::popup_chrome_frame()
                        .show(ui, |ui| {
                            ui_theme::apply_popup_open_anim(ui, profile_menu_id);
                            ui.set_min_width(180.0);
                            ui.label(ui_theme::text_sub(t(self.config.language, Msg::Profiles)));
                            let profiles = self.workspace.profiles.clone();
                            for profile in &profiles {
                                if ui
                                    .add(
                                        egui::Button::new(ui_theme::text_title(
                                            profile.name.clone(),
                                        ))
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    let profile = self.workspace.runnable_profile(&profile.id);
                                    let cwd = self.workspace.new_tab_cwd(&self.config);
                                    let _ = self.workspace.open_tab(ui.ctx(), &profile, Some(cwd));
                                    self.show_profile_menu = false;
                                }
                            }
                            ui.separator();
                            ui.label(ui_theme::text_sub(t(self.config.language, Msg::Launchers)));
                            let launchers: Vec<_> = launchers::enabled_launchers(&self.config)
                                .into_iter()
                                .cloned()
                                .collect();
                            let cwd = self.workspace.active_tab().and_then(|t| t.cwd.clone());
                            for launcher in &launchers {
                                if ui
                                    .add(
                                        egui::Button::new(ui_theme::text_title(
                                            launcher.name.clone(),
                                        ))
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    let _ = launchers::run_launcher(
                                        ui.ctx(),
                                        &mut self.workspace,
                                        launcher,
                                        cwd.clone(),
                                    );
                                    self.show_profile_menu = false;
                                }
                            }
                            ui.separator();
                            ui.label(ui_theme::text_sub(t(self.config.language, Msg::NewTabIn)));
                            for dir in &recent_dirs {
                                let name = dir
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| dir.display().to_string());
                                let resp = ui
                                    .add(
                                        egui::Button::new(ui_theme::text_title(name))
                                            .frame(false),
                                    )
                                    .on_hover_text(dir.display().to_string());
                                if resp.clicked() {
                                    let profile = self.workspace.runnable_profile(&self.config.default_shell);
                                    let _ = self.workspace.open_tab(
                                        ui.ctx(),
                                        &profile,
                                        Some(dir.clone()),
                                    );
                                    self.show_profile_menu = false;
                                }
                            }
                        });
                });
            let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
            let away = profile_menu_was_open
                && ui.input(|i| {
                    i.pointer.any_click()
                        && i.pointer
                            .interact_pos()
                            .is_some_and(|p| !menu_area.response.rect.contains(p))
                });
            if esc || away {
                self.show_profile_menu = false;
            }
        }

        if self.workspace.tabs.is_empty() {
            self.workspace.showing_home = true;
        }
        let seen = (
            self.workspace.showing_home,
            self.workspace.active_tab().map(|t| t.id),
        );
        if self.settings.open && settings_closes_on_workspace_change(self.settings_seen, seen) {
            self.settings.close();
            self.pane_tab = None;
        }
        self.settings_seen = Some(seen);
        let show_shell_footer = !self.workspace.showing_home
            && self
                .workspace
                .active_tab()
                .is_some_and(|t| t.command.is_none() && t.detected.is_none());
        if show_shell_footer != self.last_footer_shown {
            self.last_footer_shown = show_shell_footer;
            resize_now(&mut self.workspace);
        }
        if show_shell_footer {
            egui::Panel::bottom("shell_footer")
                .exact_size(footer::FOOTER_H)
                .frame(Frame::NONE.fill(ui_theme::BG))
                .show_separator_line(false)
                .show(ui, |ui| {
                    let rect = ui.max_rect();
                    let display = shown_cwd.as_deref().or_else(|| {
                        self.workspace.active_tab().and_then(|t| {
                            t.sessions
                                .get(&t.focused_pane)
                                .map(|s| s.launch_cwd())
                        })
                    });
                    let shell_status = self.workspace.active_tab().map(|t| t.status_change(std::time::Instant::now()));
                    let shell_needs_you = self.workspace.active_tab().is_some_and(|t| t.needs_you_now());
                    match self.footer.draw(
                        ui,
                        rect,
                        display,
                        &git,
                        &self.git,
                        self.config.language,
                        shell_status,
                        shell_needs_you,
                    ) {
                        Some(FooterAction::Cd(dir)) if accept_cd => {
                            let here = self.workspace.active_tab().map(|t| (t.id, t.focused_pane, t.cwd.clone()));
                            self.cd_active_shell(&dir);
                            if let Some((id, pane, Some(origin))) = here {
                                self.pending_cd = Some((id, pane, dir, origin, std::time::Instant::now()));
                            }
                            ui.ctx().request_repaint();
                        }
                        Some(FooterAction::OpenChanges) => self.toggle_changes(changes_shown),
                        _ => {}
                    }
                });
        }

        let prev_font = self.config.font_size;
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(ui_theme::BG))
            .show(ui, |ui| {
                if self.workspace.showing_home {
                    self.focus_file_viewer_from_home(ui.ctx());
                }
                self.sync_file_viewer_host(ui.ctx());
                let viewer_open_here = self.workspace.active_tab().is_some_and(|tab| {
                    self.files.pane_open && self.files.host.is_some_and(|(id, _)| id == tab.id)
                });
                if self.files.pane_focused
                    && self.files.host.is_some_and(|(id, _)| {
                        self.workspace.active_tab().is_some_and(|tab| tab.id != id)
                    })
                {
                    self.files.release_focus(ui.ctx());
                }
                // Settings is the whole area under the tab bar. A pane that just opened
                // falls through so the existing split path can take the slot.
                if self.settings.open
                    && matches!(self.pending_right_pane(), RightPane::None | RightPane::Settings)
                    && !viewer_open_here
                {
                    self.draw_settings_page(ui);
                    return;
                }
                let on_home = self.workspace.showing_home;
                if on_home && !(self.stats.open || self.settings.open) {
                    crate::home::draw(
                        ui,
                        &mut self.workspace,
                        &mut self.config,
                        &mut self.sidebar,
                        &mut self.logos,
                        false,
                    );
                    return;
                }
                let active = self.workspace.active_tab;
                let slot = if on_home { HOME_PANE_TAB } else { self.workspace.tabs[active].id };
                // Changes, stats, and settings share the right-hand slot.
                self.claim_right_pane(slot, on_home);
                let stale = !on_home
                    && self.pane_tab.is_some_and(|id| {
                        id != HOME_PANE_TAB && !self.workspace.tabs.iter().any(|t| t.id == id)
                    });
                if self.files.pane_focused
                    && self.files.host.is_some_and(|(tab_id, _)| tab_id == slot)
                    && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
                {
                    self.files.close_pane_with_ctx(ui.ctx());
                }
                if self.right_pane_esc(ui, slot) || stale {
                    self.close_right_panes_except(RightPane::None);
                    self.pane_tab = None;
                }
                if !on_home {
                    if self.stats.open && self.pane_tab != Some(slot) {
                        self.stats.close();
                    }
                    if self.settings.open && self.pane_tab != Some(slot) {
                        self.settings.close();
                    }
                    if self.right_pane() == RightPane::None {
                        self.pane_tab = None;
                    }
                }
                let shown = self.right_pane();
                let pane = shown != RightPane::None && self.pane_tab == Some(slot);
                let maximized = match shown {
                    RightPane::Changes => self.changes.maximized && !viewer_open_here,
                    _ => false,
                };
                let pane_layout = (pane, pane && maximized);
                if pane_layout != self.last_pane_layout {
                    self.last_pane_layout = pane_layout;
                    resize_now(&mut self.workspace);
                }
                let area = ui.available_rect_before_wrap();
                let (term_rect, divider, viewer) = if pane {
                    files::pane_split(area, self.right_pane_ratio, maximized)
                } else {
                    (Some(area), egui::Rect::NOTHING, egui::Rect::NOTHING)
                };
                if let Some(term_rect) = term_rect {
                    let (frame_rect, inner) = terminal_chrome_rect(term_rect);
                    ui_theme::paint_terminal_frame(ui.painter(), frame_rect);
                    let pointer_down = ui.input(|i| {
                        i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()
                    });
                    if pointer_down.is_some_and(|p| inner.contains(p)) {
                        self.files.pane_focused = false;
                        self.stats.focused = false;
                        self.settings.focused = false;
                    }
                    if pointer_down.is_some_and(|p| pane && viewer.contains(p)) {
                        self.files.pane_focused = false;
                    }
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                    if on_home {
                        crate::home::draw(
                            &mut child,
                            &mut self.workspace,
                            &mut self.config,
                            &mut self.sidebar,
                            &mut self.logos,
                            true,
                        );
                    } else {
                        let mut open_file = None;
                        let ui_lang = self.config.language;
                        let ratio_changed = render_layout(
                            &mut child,
                            &mut self.workspace.tabs[active],
                            self.config.font_size,
                            self.config.dim_inactive_panes,
                            self.config.focus_pane_on_hover && !self.palette.open,
                            &mut self.term_search,
                            &mut self.hints,
                            hints_active_this_frame,
                            &mut open_file,
                            ui_lang,
                            &mut self.config,
                            !self.config_load_failed,
                            slot,
                            &mut self.files,
                        );
                        if let Some((path, line)) = open_file {
                            self.files.open_in_pane(ui.ctx(), path, line);
                        }
                        if ratio_changed {
                            self.workspace.mark_dirty();
                        }
                    }
                }
                if self.hints.is_some()
                    && !hints_opened_this_frame
                    && ui.input(|i| i.pointer.any_click())
                {
                    self.hints = None;
                }
                if !pane {
                    return;
                }
                if term_rect.is_some() {
                    let resp = ui.interact(divider, ui.scope_id().with("viewer_divider"), egui::Sense::drag());
                    let split_vertical = files::pane_split_is_vertical(area);
                    if resp.hovered() || resp.dragged() {
                        ui.ctx().set_cursor_icon(if split_vertical {
                            egui::CursorIcon::ResizeVertical
                        } else {
                            egui::CursorIcon::ResizeHorizontal
                        });
                    }
                    if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
                        let axis_len = if split_vertical { area.height() } else { area.width() };
                        let mut ratio = if split_vertical {
                            (pos.y - area.top()) / area.height()
                        } else {
                            (pos.x - area.left()) / area.width()
                        };
                        ratio = files::clamp_pane_ratio(ratio, axis_len);
                        if !split_vertical {
                            let min_w = match shown {
                                RightPane::Stats => Some(crate::stats::STATS_PANE_MIN_W),
                                RightPane::Settings => Some(crate::settings::SETTINGS_PANE_MIN_W),
                                _ => None,
                            };
                            if let Some(min_w) = min_w {
                                let max_ratio = (1.0
                                    - (min_w + files::PANE_DIVIDER * 0.5) / axis_len)
                                    .max(files::clamp_pane_ratio(0.0, axis_len));
                                ratio = ratio.min(max_ratio);
                            }
                        }
                        self.right_pane_ratio = ratio;
                    }
                    if resp.drag_stopped() {
                        resize_now(&mut self.workspace);
                    }
                    let color = if resp.hovered() || resp.dragged() { ui_theme::DIVIDER_ACTIVE } else { ui_theme::BORDER };
                    if split_vertical {
                        ui.painter().hline(divider.x_range(), divider.center().y, Stroke::new(1.0, color));
                    } else {
                        ui.painter().vline(divider.center().x, divider.y_range(), Stroke::new(1.0, color));
                    }
                }
                match shown {
                    RightPane::Stats => {
                        if self.stats.draw_pane(ui, viewer, &self.config, &mut self.logos) {
                            self.pane_tab = None;
                        }
                    }
                    RightPane::Settings => {
                        let config_path = Config::config_path().unwrap_or_default();
                        let can_save = !self.config_load_failed;
                        self.config.collapsed_groups = sidebar::collapsed_project_groups(
                            &self.workspace,
                            &self.sidebar.expanded_projects,
                        );
                        let esc_ok = !self.popup_blocks_settings_esc();
                        let (closed, action) = self.settings.draw_pane(
                            ui,
                            viewer,
                            &mut self.config,
                            &self.workspace.profiles,
                            &config_path,
                            can_save,
                            &mut self.updates,
                            esc_ok,
                        );
                        if let Some(action) = action {
                            self.apply_settings_action(ui.ctx(), action);
                        }
                        if self.settings.take_appearance_refresh() {
                            refresh_terminal_accent(&mut self.workspace, &self.config.accent);
                        }
                        if closed {
                            self.pane_tab = None;
                        }
                    }
                    RightPane::Changes => match self.changes.draw(ui, viewer, &git, &self.git) {
                        Some(ChangesAction::Close) => {
                            self.changes.close();
                            self.pane_tab = None;
                        }
                        Some(ChangesAction::OpenFile(path)) => self.files.open_in_pane(ui.ctx(), path, None),
                        None => {}
                    },
                    RightPane::None => {}
                }
            });

        let ctx = ui.ctx().clone();
        if let Some(action) = self.palette.draw(
            ui,
            &self.workspace,
            &self.config,
            &self.sidebar.archived,
        ) {
            self.apply_palette_action(&ctx, action);
        }

        if (self.config.font_size - prev_font).abs() > f32::EPSILON {
            ui_theme::set_term_font_size(self.config.font_size);
            resize_now(&mut self.workspace);
        }

        if let Some(mut pending) = self.pending_close.take() {
            match crate::close_confirm::show_dialog(
                &ctx,
                self.config.language,
                &mut pending,
                &self.config,
                &mut self.logos,
            ) {
                crate::close_confirm::CloseDialogChoice::Open => {
                    self.pending_close = Some(pending);
                }
                crate::close_confirm::CloseDialogChoice::Cancel => {
                    crate::close_confirm::set_open(&ctx, false);
                    ctx.memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                }
                crate::close_confirm::CloseDialogChoice::Confirm => {
                    crate::close_confirm::set_open(&ctx, false);
                    ctx.memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                    self.execute_close(&ctx, pending.target);
                }
            }
        }

        paint_window_outline(&ctx);
        window_edge_resize(ui.ctx());
        paint_zoom_toast(
            &ctx,
            &mut self.zoom_toast,
            self.config.in_app_toasts,
            self.config.toast_duration_secs,
        );
        paint_config_toast(
            &ctx,
            &mut self.config_toast,
            self.config.in_app_toasts,
            self.config.toast_duration_secs,
        );
        paint_notif_toast(
            &ctx,
            &mut self.notif_toast,
            self.config.in_app_toasts,
            self.config.toast_duration_secs,
        );
        self.run_color_check(&ctx);
        self.capture_shot(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.shot.is_some() || self.demo_hold {
            return;
        }
        if let Ok(mut store) = self.ankar_stats.lock() {
            store.flush_sync();
        }
        if self.workspace.should_persist() {
            let _ = persist::save_workspace(
                &self.workspace,
                &self.sidebar.archived,
                &self.sidebar.expanded_projects,
            );
        }
        if !self.config_load_failed {
            self.config.collapsed_groups =
                sidebar::collapsed_project_groups(&self.workspace, &self.sidebar.expanded_projects);
            let _ = self.config.save();
        }
        if let Some(geom) = self.window_geom {
            if let Err(e) = persist::save_window(&geom) {
                log::warn!("window save failed: {e}");
            }
        }
    }
}

fn write_shot_png(path: &std::path::Path, image: &egui::ColorImage) -> anyhow::Result<()> {
    let [w, h] = image.size;
    if w == 0 || h == 0 || image.pixels.len() != w * h {
        anyhow::bail!("screenshot was empty");
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for px in &image.pixels {
        rgba.extend_from_slice(&px.to_srgba_unmultiplied());
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let buf = image::RgbaImage::from_raw(w as u32, h as u32, rgba)
        .ok_or_else(|| anyhow::anyhow!("screenshot buffer"))?;
    buf.save_with_format(path, image::ImageFormat::Png)
        .map_err(|err| anyhow::anyhow!("write {}: {err}", path.display()))?;
    Ok(())
}

/// Keep the unmaximized pixel rect. A maximized frame must not replace it.
fn remember_window_geom(geom: &mut Option<persist::SavedWindow>, frame: &eframe::Frame) {
    let Some(window) = frame.winit_window() else { return };
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    if window.is_maximized() {
        if let Some(geom) = geom.as_mut() {
            geom.maximized = true;
        }
        return;
    }
    let Ok(pos) = window.outer_position() else { return };
    let size = window.inner_size();
    let scale = window.scale_factor() as f32;
    if !(scale.is_finite() && scale > 0.0) || size.width == 0 || size.height == 0 {
        return;
    }
    *geom = Some(persist::SavedWindow {
        x: pos.x as f32,
        y: pos.y as f32,
        inner_px_w: size.width as f32,
        inner_px_h: size.height as f32,
        scale,
        maximized: false,
    });
}

/// Apply the saved rect before the first paint. Physical position, point size at the
/// window's current scale (see `inner_px_for_live_scale`).
fn place_saved_window(cc: &eframe::CreationContext<'_>) -> Option<persist::SavedWindow> {
    let window = cc.winit_window()?;
    let saved = persist::load_window()?;
    let monitors: Vec<persist::MonitorPx> = window
        .available_monitors()
        .map(|m| {
            let pos = m.position();
            let size = m.size();
            persist::MonitorPx {
                x: pos.x as f32,
                y: pos.y as f32,
                w: size.width as f32,
                h: size.height as f32,
                scale: m.scale_factor() as f32,
            }
        })
        .collect();
    let primary = window
        .primary_monitor()
        .and_then(|m| {
            let pos = m.position();
            monitors.iter().position(|mon| mon.x == pos.x as f32 && mon.y == pos.y as f32)
        })
        .unwrap_or(0);
    let place = persist::window_placement(&saved, &monitors, primary);
    let live = window.scale_factor() as f32;
    let (w_px, h_px) = persist::inner_px_for_live_scale(&place, live);
    let mut size = window.inner_size();
    size.width = w_px.round().max(1.0) as u32;
    size.height = h_px.round().max(1.0) as u32;
    let _ = window.request_inner_size(size);
    if let Ok(mut pos) = window.outer_position() {
        pos.x = place.x.round() as i32;
        pos.y = place.y.round() as i32;
        window.set_outer_position(pos);
    }
    if place.maximized {
        window.set_maximized(true);
    }
    log::info!(
        "window restore: {:.0}x{:.0} px at {:.0},{:.0} maximized {}",
        w_px,
        h_px,
        place.x,
        place.y,
        place.maximized
    );
    Some(place)
}

/// shortcut: a `git init` in a folder already visited this run keeps its old group until restart;
/// key by `.git` mtime if that ever matters.
fn cached_project_key(cache: &mut std::collections::HashMap<PathBuf, String>, cwd: &std::path::Path) -> String {
    if cache.len() > 512 {
        cache.clear();
    }
    cache
        .entry(cwd.to_path_buf())
        .or_insert_with_key(|k| persist::project_key_for(Some(k)))
        .clone()
}

fn running_terminals(workspace: &Workspace) -> u32 {
    workspace
        .tabs
        .iter()
        .flat_map(|tab| tab.sessions.values())
        .filter(|session| !session.is_exited())
        .count() as u32
}

/// Directories for the "+" menu: the Files root, open tab cwds, then home.
/// Hang the profiles menu under the "+" button. Flip above it when the window is short.
fn profile_menu_anchor(plus: Option<egui::Rect>, screen: egui::Rect) -> (egui::Pos2, egui::Align2) {
    let Some(plus) = plus else {
        return (
            egui::pos2(screen.right() - 8.0, screen.top() + TAB_BAR_H + 2.0),
            egui::Align2::RIGHT_TOP,
        );
    };
    let menu_w = 200.0;
    let menu_h = 280.0;
    let x = plus.left().min(screen.right() - menu_w).max(screen.left());
    let below = plus.bottom() + 4.0;
    if below + menu_h > screen.bottom() && plus.top() - menu_h > screen.top() {
        (egui::pos2(x, plus.top() - 4.0), egui::Align2::LEFT_BOTTOM)
    } else {
        (egui::pos2(x, below), egui::Align2::LEFT_TOP)
    }
}

fn recent_dirs(workspace: &Workspace, files_root: Option<&PathBuf>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |dir: PathBuf| {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };
    if let Some(root) = files_root {
        push(root.clone());
    }
    for tab in &workspace.tabs {
        if let Some(cwd) = &tab.cwd {
            push(cwd.clone());
        }
    }
    if let Some(home) = dirs::home_dir() {
        push(home);
    }
    dirs.truncate(6);
    dirs
}

const SIDEBAR_SLIDE: f32 = 0.20;

/// Drawn sidebar width. Hide/show eases over 200 ms and holds PTY resizes until the slide ends.
fn sidebar_slide_width(
    show: bool,
    last_show: &mut bool,
    px: &mut Option<f32>,
    slide: &mut Option<(f32, f32, std::time::Instant)>,
    target_open: f32,
) -> (f32, bool, bool) {
    let target = if show { target_open } else { 0.0 };
    let mut finished = false;
    if show != *last_show {
        let from = px.unwrap_or(if *last_show { target_open } else { 0.0 });
        *last_show = show;
        if (from - target).abs() < 0.5 {
            *px = Some(target);
            *slide = None;
            finished = true;
        } else {
            *slide = Some((from, target, std::time::Instant::now()));
        }
    }
    if let Some((from, to, at)) = *slide {
        let (w, running) = ui_theme::motion::slide(from, to, at.elapsed().as_secs_f32(), SIDEBAR_SLIDE);
        if running {
            *px = Some(w);
            return (w, true, false);
        }
        *slide = None;
        *px = Some(to);
        return (to, false, true);
    }
    let w = if show { target } else { 0.0 };
    *px = Some(w);
    (w, false, finished)
}

/// Which panel holds the right-hand slot beside the terminal (or Home).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RightPane {
    None,
    Changes,
    Stats,
    Settings,
}

impl RightPane {
    /// Open flags in draw order: stats and settings cover changes.
    fn shown(changes: bool, stats: bool, settings: bool) -> Self {
        if stats {
            Self::Stats
        } else if settings {
            Self::Settings
        } else if changes {
            Self::Changes
        } else {
            Self::None
        }
    }

    /// `just_opened` flags in one frame; the later opener wins.
    fn opened(changes: bool, stats: bool, settings: bool) -> Self {
        if changes {
            Self::Changes
        } else if stats {
            Self::Stats
        } else if settings {
            Self::Settings
        } else {
            Self::None
        }
    }

    /// Only focused stats or settings panes take Esc.
    fn takes_esc(self, stats_focused: bool, settings_focused: bool) -> bool {
        match self {
            Self::Stats => stats_focused,
            Self::Settings => settings_focused,
            Self::Changes | Self::None => false,
        }
    }
}

impl AnkarApp {
    fn right_pane(&self) -> RightPane {
        RightPane::shown(self.changes.open, self.stats.open, self.settings.open)
    }

    fn pending_right_pane(&self) -> RightPane {
        RightPane::opened(
            self.changes.just_opened,
            self.stats.just_opened,
            self.settings.just_opened,
        )
    }

    fn close_right_panes_except(&mut self, keep: RightPane) {
        if keep != RightPane::Changes {
            self.changes.close();
        }
        if keep != RightPane::Stats {
            self.stats.close();
        }
        if keep != RightPane::Settings {
            self.settings.close();
        }
    }

    /// Takes this frame's `just_opened` flags: the new right pane closes the others and claims `slot`.
    fn claim_right_pane(&mut self, slot: u64, on_home: bool) {
        let opened = RightPane::opened(
            !on_home && std::mem::take(&mut self.changes.just_opened),
            std::mem::take(&mut self.stats.just_opened),
            std::mem::take(&mut self.settings.just_opened),
        );
        if opened == RightPane::None {
            return;
        }
        let alone = RightPane::shown(
            self.changes.open && opened != RightPane::Changes,
            self.stats.open && opened != RightPane::Stats,
            self.settings.open && opened != RightPane::Settings,
        ) == RightPane::None;
        if matches!(opened, RightPane::Stats | RightPane::Settings) && (on_home || alone) {
            self.right_pane_ratio = 0.5;
        }
        self.close_right_panes_except(opened);
        self.pane_tab = Some(slot);
    }

    /// Esc in the focused right pane of `slot`. Stats and settings may keep it for an inner step.
    fn right_pane_esc(&mut self, ui: &egui::Ui, slot: u64) -> bool {
        let pane = self.right_pane();
        self.pane_tab == Some(slot)
            && pane.takes_esc(self.stats.focused, self.settings.focused)
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            && match pane {
                RightPane::Stats => self.stats.esc(),
                RightPane::Settings => self.settings.esc(),
                _ => true,
            }
    }

    fn popup_blocks_settings_esc(&self) -> bool {
        self.show_profile_menu
            || self.palette.open
            || self.inbox.is_open()
            || self.sidebar.new_session_picker.is_open()
            || self.footer.popup_open()
            || self.usage.popover_open()
            || self.updates.popover_open()
    }

    fn sidebar_drawn_width(&mut self, ctx: &egui::Context) -> f32 {
        if self.settings.open {
            return 0.0;
        }
        let open = Config::clamp_sidebar_width(self.config.sidebar_width);
        let (width, sliding, finished) = sidebar_slide_width(
            self.sidebar.show,
            &mut self.last_sidebar_show,
            &mut self.sidebar_px,
            &mut self.sidebar_slide,
            open,
        );
        if sliding {
            // A growing pane applies immediately; hold the PTY until the width has settled.
            crate::terminal::hold_layout(true);
            ctx.request_repaint();
        }
        if finished {
            resize_now(&mut self.workspace);
        }
        width
    }
}

/// Drag released / panel toggled: the next layout size is applied at once, not debounced.
fn resize_now(workspace: &mut Workspace) {
    for session in workspace.tabs.iter_mut().flat_map(|t| t.sessions.values_mut()) {
        session.apply_next_resize_now();
    }
}

/// Ctrl+= / Ctrl+- / Ctrl+0 / Ctrl+wheel: the new terminal font size, or `None` when idle.
/// "+" is Shift+= on most layouts, so both are accepted.
fn zoom_request(i: &mut egui::InputState, current: f32, map: &shortcuts::Keymap) -> Option<f32> {
    if let Some(size) = zoom_keyboard(i, current, map) {
        return Some(size);
    }
    let steps = zoom_wheel_steps(i);
    if steps == 0.0 {
        None
    } else {
        Some(zoomed_font(current, steps))
    }
}

fn zoom_keyboard(i: &mut egui::InputState, current: f32, map: &shortcuts::Keymap) -> Option<f32> {
    if map.consume(i, Action::ZoomIn).is_some() {
        Some(zoomed_font(current, 1.0))
    } else if map.consume(i, Action::ZoomOut).is_some() {
        Some(zoomed_font(current, -1.0))
    } else if map.consume(i, Action::ResetZoom).is_some() {
        Some(ui_theme::DEFAULT_TERM_FONT)
    } else {
        None
    }
}

/// Ctrl+wheel ticks this frame (those events are removed so the PTY does not scroll).
fn zoom_wheel_steps(i: &mut egui::InputState) -> f32 {
    let cmd = Modifiers::COMMAND;
    let mut steps = 0.0f32;
    i.events.retain(|e| {
        let egui::Event::MouseWheel { delta, modifiers, .. } = e else {
            return true;
        };
        if !modifiers.matches_logically(cmd) || delta.y.abs() <= f32::EPSILON {
            return true;
        }
        steps += delta.y.signum();
        false
    });
    steps
}

fn zoomed_font(current: f32, step: f32) -> f32 {
    (current + step).clamp(ui_theme::MIN_TERM_FONT, ui_theme::MAX_TERM_FONT)
}

fn zoom_toast_text(size: f32) -> String {
    format!("{size} px")
}

fn toast_frame_motion(
    enabled: bool,
    age: Duration,
    duration_secs: u8,
) -> Option<ui_theme::motion::ToastMotion> {
    if !enabled {
        return None;
    }
    let total = crate::settings_logic::toast_duration(duration_secs).as_secs_f32();
    ui_theme::motion::toast_motion(age.as_secs_f32(), total, 0.18)
}

/// "12 px" centred over the terminal area for the configured toast duration.
fn paint_zoom_toast(
    ctx: &Context,
    toast: &mut Option<(f32, std::time::Instant)>,
    enabled: bool,
    duration_secs: u8,
) {
    let Some((size, at)) = *toast else {
        return;
    };
    let Some(motion) = toast_frame_motion(enabled, at.elapsed(), duration_secs) else {
        *toast = None;
        return;
    };
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("zoom_toast")));
    let galley = painter.layout_no_wrap(
        zoom_toast_text(size),
        egui::FontId::proportional(ui_theme::SIZE_UI + 2.0),
        ui_theme::TEXT.gamma_multiply(motion.alpha),
    );
    let mut rect = egui::Rect::from_center_size(ctx.content_rect().center(), galley.size() + Vec2::new(24.0, 12.0));
    let shift = (1.0 - motion.slide) * (ctx.content_rect().right() - rect.left() + 8.0);
    rect = rect.translate(egui::vec2(shift, 0.0));
    painter.rect(
        rect,
        CornerRadius::same(ui_theme::RADIUS_CARD),
        ui_theme::BG.gamma_multiply(motion.alpha),
        Stroke::new(1.0, ui_theme::BORDER.gamma_multiply(motion.alpha)),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, ui_theme::TEXT.gamma_multiply(motion.alpha));
    if motion.animating {
        ctx.request_repaint();
    } else if motion.hold_for > 0.0 {
        ctx.request_repaint_after(Duration::from_secs_f32(motion.hold_for));
    }
}

/// The config.toml parse error, centred for the configured toast duration. The file itself is not rewritten.
fn paint_config_toast(
    ctx: &Context,
    toast: &mut Option<(String, std::time::Instant)>,
    enabled: bool,
    duration_secs: u8,
) {
    let Some((text, at)) = toast.clone() else {
        return;
    };
    let Some(motion) = toast_frame_motion(enabled, at.elapsed(), duration_secs) else {
        *toast = None;
        return;
    };
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("config_toast"),
    ));
    let max_w = (ctx.content_rect().width() - 48.0).clamp(200.0, 640.0);
    let galley = painter.layout(
        text,
        FontId::proportional(ui_theme::SIZE_UI),
        ui_theme::TEXT.gamma_multiply(motion.alpha),
        max_w,
    );
    let mut rect = egui::Rect::from_center_size(
        ctx.content_rect().center(),
        galley.size() + Vec2::new(24.0, 12.0),
    );
    let shift = (1.0 - motion.slide) * (ctx.content_rect().right() - rect.left() + 8.0);
    rect = rect.translate(egui::vec2(shift, 0.0));
    painter.rect(
        rect,
        CornerRadius::same(ui_theme::RADIUS_CARD),
        ui_theme::BG.gamma_multiply(motion.alpha),
        Stroke::new(1.0, ui_theme::BORDER.gamma_multiply(motion.alpha)),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        rect.center() - galley.size() / 2.0,
        galley,
        ui_theme::TEXT.gamma_multiply(motion.alpha),
    );
    if motion.animating {
        ctx.request_repaint();
    } else if motion.hold_for > 0.0 {
        ctx.request_repaint_after(Duration::from_secs_f32(motion.hold_for));
    }
}

/// Bottom-right in-app toast for agent needs-you / done / non-zero exit events.
fn paint_notif_toast(
    ctx: &Context,
    toast: &mut Option<(crate::status::InAppToast, std::time::Instant)>,
    enabled: bool,
    duration_secs: u8,
) {
    let Some((item, at)) = toast.clone() else {
        return;
    };
    let Some(motion) = toast_frame_motion(enabled, at.elapsed(), duration_secs) else {
        *toast = None;
        return;
    };
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("notif_toast"),
    ));
    let max_w = (ctx.content_rect().width() - 64.0).clamp(180.0, 420.0);
    let galley = painter.layout(
        item.text,
        FontId::proportional(ui_theme::SIZE_UI),
        ui_theme::TEXT.gamma_multiply(motion.alpha),
        max_w,
    );
    let size = Vec2::new(galley.size().x + 36.0, galley.size().y.max(16.0) + 16.0);
    let anchor = ctx.content_rect().right_bottom() - Vec2::new(16.0, 36.0);
    let mut rect = egui::Rect::from_min_size(anchor - size, size);
    let shift = (1.0 - motion.slide) * (ctx.content_rect().right() - rect.left() + 8.0);
    rect = rect.translate(egui::vec2(shift, 0.0));
    painter.rect(
        rect,
        CornerRadius::same(ui_theme::RADIUS_CARD),
        ui_theme::BG.gamma_multiply(motion.alpha),
        Stroke::new(1.0, ui_theme::BORDER.gamma_multiply(motion.alpha)),
        egui::StrokeKind::Inside,
    );
    let dot_color = if item.needs_you {
        ui_theme::NEEDS
    } else {
        ui_theme::TEXT_MUTED
    };
    painter.circle_filled(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        3.0,
        dot_color.gamma_multiply(motion.alpha),
    );
    painter.galley(
        egui::pos2(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5),
        galley,
        ui_theme::TEXT.gamma_multiply(motion.alpha),
    );
    if motion.animating {
        ctx.request_repaint();
    } else if motion.hold_for > 0.0 {
        ctx.request_repaint_after(Duration::from_secs_f32(motion.hold_for));
    }
}

/// Trace raw Ctrl/Alt key and text events before shortcuts or the terminal view handle them.
fn log_input_events(
    events: &[egui::Event],
    mut modifiers: egui::Modifiers,
    focused: Option<egui::Id>,
) {
    for e in events {
        match e {
            egui::Event::Key {
                modifiers: event_modifiers,
                ..
            } => {
                modifiers = *event_modifiers;
                if modifiers.ctrl {
                    log::trace!("key with ctrl: raw={e:?} focus={focused:?}");
                }
                if modifiers.alt {
                    log::trace!("key with alt: raw={e:?} focus={focused:?}");
                }
            }
            egui::Event::ModifiersChanged(event_modifiers) => modifiers = *event_modifiers,
            egui::Event::WindowFocused(_) => modifiers = egui::Modifiers::NONE,
            egui::Event::Text(_) if modifiers.alt => {
                log::trace!("text with alt: raw={e:?} modifiers={modifiers:?} focus={focused:?}");
            }
            _ => {}
        }
    }
}

fn write_cell_dump(workspace: &mut Workspace) {
    let Some(tab) = workspace.active_tab_mut() else {
        return;
    };
    let Some(session) = tab.sessions.get_mut(&tab.focused_pane) else {
        return;
    };
    let Some(text) = crate::terminal::visible_grid_dump(session) else {
        return;
    };
    let Ok(dir) = Config::config_dir() else {
        log::warn!("cell dump: no config dir");
        return;
    };
    let path = dir.join("celldump.txt");
    match std::fs::write(&path, text) {
        Ok(()) => log::info!("cell dump {}", path.display()),
        Err(e) => log::warn!("cell dump failed: {e}"),
    }
}

fn try_open_hints(
    ctx: &Context,
    workspace: &Workspace,
    palette_open: bool,
    settings_open: bool,
    other_pane_focused: bool,
    search: &mut TermSearch,
) -> Option<HintState> {
    if workspace.showing_home || palette_open || settings_open || other_pane_focused {
        return None;
    }
    let tab = workspace.active_tab()?;
    let session = tab.sessions.get(&tab.focused_pane)?;
    if session.is_exited() || TerminalView::has_modal(ctx, session.id()) {
        return None;
    }
    let rows = session.viewport_rows();
    let state = HintState::open_with_osc8(
        session.id(),
        &rows,
        &session.snapshot().osc8_links,
        session.display_offset(),
        session.grid(),
        session.last_output_at(),
    )?;
    if search.is_open() {
        search.close();
        TerminalView::surrender_search_focus(ctx);
    }
    Some(state)
}

#[allow(clippy::too_many_arguments)]
fn handle_shortcuts(
    ui: &egui::Ui,
    workspace: &mut Workspace,
    show_menu: &mut bool,
    sidebar: &mut SidebarState,
    palette: &mut CommandPalette,
    settings: &mut SettingsModal,
    stats: &mut StatsPanel,
    search: &mut TermSearch,
    hints: &mut Option<HintState>,
    hints_opened_this_frame: &mut bool,
    hints_active_this_frame: &mut bool,
    other_pane_focused: bool,
    config: &mut crate::config::Config,
    tab_prev: &mut Option<u64>,
    tab_seen: &mut Option<u64>,
    close_request: &mut Option<crate::close_confirm::CloseTarget>,
) -> bool {
    if settings.is_rebinding() {
        ui.input_mut(|i| settings.capture_rebind(config, i));
        return false;
    }
    let map = shortcuts::keymap(&config.shortcuts);
    let ctx = ui.ctx().clone();
    let cs = Modifiers::COMMAND | Modifiers::SHIFT;
    let mut pinned = false;
    let mut actions = Vec::new();
    ui.input_mut(|i| {
        // Nothing inside this closure may call back into Context.
        // G is free unless ANKAR_CELLDUMP=1. Only then, so the chord still reaches the program.
        if std::env::var("ANKAR_CELLDUMP").ok().as_deref() == Some("1") && consume_chord(i, cs, Key::G) {
            write_cell_dump(workspace);
        }
        actions.extend(std::iter::from_fn(|| map.poll(i)));
    });
    let mut hint_requested = false;
    let mut font_zoom = None;
    for (action, key) in actions {
        pinned |= dispatch_shortcut_action(
            &ctx,
            action,
            key,
            workspace,
            show_menu,
            sidebar,
            palette,
            settings,
            stats,
            search,
            hints,
            hints_active_this_frame,
            &mut hint_requested,
            config,
            tab_prev,
            tab_seen,
            close_request,
            &mut font_zoom,
        );
    }
    let _ = font_zoom;
    if hint_requested {
        if let Some(next) = try_open_hints(
            &ctx,
            workspace,
            palette.open,
            settings.open,
            other_pane_focused,
            search,
        ) {
            *hints = Some(next);
            *hints_opened_this_frame = true;
        }
    }
    pinned
}

#[allow(clippy::too_many_arguments)]
fn dispatch_shortcut_action(
    ctx: &Context,
    action: Action,
    key: Key,
    workspace: &mut Workspace,
    show_menu: &mut bool,
    sidebar: &mut SidebarState,
    palette: &mut CommandPalette,
    settings: &mut SettingsModal,
    stats: &mut StatsPanel,
    search: &mut TermSearch,
    hints: &mut Option<HintState>,
    hints_active_this_frame: &mut bool,
    hint_requested: &mut bool,
    config: &mut crate::config::Config,
    tab_prev: &mut Option<u64>,
    tab_seen: &mut Option<u64>,
    close_request: &mut Option<crate::close_confirm::CloseTarget>,
    font_zoom: &mut Option<f32>,
) -> bool {
    let default_shell = config.default_shell.clone();
    let behavior = config.ctrl_tab_behavior;
    let mut pinned = false;
    if action != Action::HintMode && (hints.is_some() || *hint_requested) {
        *hints = None;
        *hints_active_this_frame = true;
        *hint_requested = false;
    }
    match action {
        Action::NewSession => {
            log::debug!("new session");
            let profile = workspace.runnable_profile(&default_shell);
            workspace.new_session(ctx, &profile, config);
        }
        Action::CloseTab => {
            if !workspace.showing_home {
                if let Some(tab) = workspace.active_tab() {
                    *close_request = Some(if crate::layout::collect_leaves(&tab.layout).len() > 1 {
                        crate::close_confirm::CloseTarget::Pane {
                            tab_id: tab.id,
                            pane_id: tab.focused_pane,
                        }
                    } else {
                        crate::close_confirm::CloseTarget::Tab(tab.id)
                    });
                }
            }
        }
        Action::CommandPalette => {
            if palette.open {
                palette.close(ctx);
            } else {
                let focus = workspace.active_tab().map(|t| (t.id, t.focused_pane));
                palette.open_for(focus);
            }
        }
        Action::Settings => settings.toggle(),
        Action::ToggleSidebar => sidebar.show = !sidebar.show,
        Action::ScrollbackSearch => {
            if !workspace.showing_home {
                search.toggle();
            }
        }
        Action::PrevCommand => {
            if !workspace.showing_home {
                if let Some(sess) = workspace
                    .active_tab_mut()
                    .and_then(|t| t.sessions.get_mut(&t.focused_pane))
                {
                    let _ = sess.jump_command(true);
                }
            }
        }
        Action::NextCommand => {
            if !workspace.showing_home {
                if let Some(sess) = workspace
                    .active_tab_mut()
                    .and_then(|t| t.sessions.get_mut(&t.focused_pane))
                {
                    let _ = sess.jump_command(false);
                }
            }
        }
        Action::CopyLastCommandOutput => {
            if !workspace.showing_home {
                if let Some(text) = workspace
                    .active_tab()
                    .and_then(|t| t.sessions.get(&t.focused_pane))
                    .and_then(|s| s.last_command_output())
                {
                    ctx.copy_text(text);
                }
            }
        }
        Action::HintMode => {
            *hints_active_this_frame = true;
            if hints.is_some() {
                *hints = None;
                *hint_requested = false;
            } else {
                *hint_requested = !*hint_requested;
            }
        }
        Action::FilesSidebar => {
            sidebar.view = SidebarView::Files;
            sidebar.show = true;
        }
        Action::FocusSessionSearch => {
            sidebar.show = true;
            sidebar.view = SidebarView::Sessions;
            sidebar.search_focus = true;
        }
        Action::PinActive => {
            if !workspace.showing_home {
                workspace.toggle_pin_active(&mut config.pinned_sessions);
                pinned = true;
            }
        }
        Action::NewTabMenu => *show_menu = !*show_menu,
        Action::SaveWorkspace => {
            if let Err(e) = persist::save_workspace(
                workspace,
                &sidebar.archived,
                &sidebar.expanded_projects,
            ) {
                log::warn!("manual save failed: {e}");
            } else {
                workspace.dirty = false;
                workspace.skip_save_until_dirty = false;
                workspace.last_autosave = std::time::Instant::now();
            }
        }
        Action::SplitRight => {
            if !workspace.showing_home {
                let _ = workspace.split_focused(ctx, SplitDir::Vertical, &default_shell);
            }
        }
        Action::SplitDown => {
            if !workspace.showing_home {
                let _ = workspace.split_focused(ctx, SplitDir::Horizontal, &default_shell);
            }
        }
        Action::TogglePaneZoom => workspace.toggle_pane_zoom_active(),
        Action::AgentStats => stats.toggle(),
        Action::NextTab => step_tab(workspace, 1, behavior, tab_prev, tab_seen),
        Action::PrevTab => step_tab(workspace, -1, behavior, tab_prev, tab_seen),
        Action::NextPane => {
            if !workspace.showing_home {
                workspace.focus_next_pane();
            }
        }
        Action::PrevPane => {
            if !workspace.showing_home {
                workspace.focus_prev_pane();
            }
        }
        Action::JumpTab => {
            if let Some(n) = shortcuts::digit(key) {
                let idx = (n as usize) - 1;
                if idx < workspace.tabs.len() {
                    focus_tab(workspace, idx, tab_prev, tab_seen);
                }
            }
        }
        Action::JumpWaitingAgent => {
            jump_waiting_agent(workspace, tab_prev, tab_seen);
        }
        Action::ZoomIn => *font_zoom = Some(zoomed_font(config.font_size, 1.0)),
        Action::ZoomOut => *font_zoom = Some(zoomed_font(config.font_size, -1.0)),
        Action::ResetZoom => *font_zoom = Some(ui_theme::DEFAULT_TERM_FONT),
        Action::OpenLink => {}
    }
    pinned
}

fn settings_closes_on_workspace_change(
    prev: Option<(bool, Option<u64>)>,
    now: (bool, Option<u64>),
) -> bool {
    prev.is_some_and(|p| p != now)
}

fn focus_tab(workspace: &mut Workspace, idx: usize, tab_prev: &mut Option<u64>, tab_seen: &mut Option<u64>) {
    if workspace.tabs.is_empty() || idx >= workspace.tabs.len() {
        return;
    }
    if idx != workspace.active_tab {
        *tab_prev = workspace.active_tab().map(|t| t.id);
        workspace.active_tab = idx;
        *tab_seen = workspace.tabs.get(idx).map(|t| t.id);
    }
    workspace.showing_home = false;
}

fn jump_waiting_agent(
    workspace: &mut Workspace,
    tab_prev: &mut Option<u64>,
    tab_seen: &mut Option<u64>,
) {
    let Some(idx) = workspace.next_waiting_agent() else {
        return;
    };
    focus_tab(workspace, idx, tab_prev, tab_seen);
    if let Some(tab) = workspace.tabs.get_mut(idx) {
        let blocked_pane = tab.sessions.iter().find_map(|(&pane, session)| {
            let agent = session.agent();
            (agent.state == Some(crate::terminal::AgentState::Blocked)
                || agent.state.is_none()
                    && agent.progress == Some(crate::terminal::Progress::Paused))
            .then_some(pane)
        });
        if let Some(pane) = blocked_pane {
            tab.focused_pane = pane;
        }
    }
}

fn step_tab(
    workspace: &mut Workspace,
    dir: i32,
    behavior: crate::config::CtrlTabBehavior,
    tab_prev: &mut Option<u64>,
    tab_seen: &mut Option<u64>,
) {
    let n = workspace.tabs.len();
    if n == 0 {
        return;
    }
    let next = match behavior {
        crate::config::CtrlTabBehavior::MostRecent => {
            // shortcut: swaps with the previous tab; a stack picker needs key-up tracking.
            tab_prev
                .and_then(|id| workspace.tabs.iter().position(|t| t.id == id))
                .unwrap_or(workspace.active_tab)
        }
        crate::config::CtrlTabBehavior::NextPrevious => {
            let cur = workspace.active_tab % n;
            if dir > 0 {
                (cur + 1) % n
            } else {
                (cur + n - 1) % n
            }
        }
    };
    focus_tab(workspace, next, tab_prev, tab_seen);
}

fn terminal_chrome_rect(area: egui::Rect) -> (egui::Rect, egui::Rect) {
    let frame = area.shrink(ui_theme::CHROME_INSET);
    let inner = frame.shrink(ui_theme::STROKE);
    (frame, inner)
}

fn sync_file_viewer_host(viewer: &mut FileViewer, workspace: &Workspace, ctx: &Context) {
    if std::mem::take(&mut viewer.just_opened) {
        if let Some(tab) = workspace.active_tab() {
            viewer.host = Some((tab.id, tab.focused_pane));
        }
    }
    let host_exists = viewer.host.is_some_and(|(tab_id, pane_id)| {
        workspace
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .is_some_and(|tab| crate::layout::collect_leaves(&tab.layout).contains(&pane_id))
    });
    if viewer.pane_open && !host_exists {
        viewer.close_pane_with_ctx(ctx);
    }
}

fn sync_appearance_runtime(ctx: &egui::Context, config: &crate::config::Config) {
    ui_theme::set_term_font_size(config.font_size);
    ui_theme::set_line_height(config.line_height);
    ui_theme::set_pane_pad_x(config.terminal_padding);
    ui_theme::set_accent_hex(&config.accent);
    ui_theme::ensure_terminal_font(ctx, &config.terminal_font);
    ui_theme::motion::set_reduced_motion(config.ui_animations == crate::config::UiAnimations::Reduced);
}

fn refresh_terminal_accent(workspace: &mut Workspace, accent: &str) {
    use crate::terminal::theme::TermColors;
    for tab in &mut workspace.tabs {
        for session in tab.sessions.values_mut() {
            session.colors = TermColors::with_accent(accent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::consume_chord;
    use crate::tab_bar::{edge_at, strip_slots};
    use egui::viewport::ResizeDirection::*;

    #[test]
    fn right_pane_switches_to_the_latest_opener_and_esc_needs_focus() {
        assert_eq!(RightPane::shown(false, true, false), RightPane::Stats);
        assert_eq!(RightPane::shown(true, false, false), RightPane::Changes);
        assert_eq!(RightPane::shown(false, false, true), RightPane::Settings);
        assert_eq!(RightPane::shown(false, false, false), RightPane::None);
        assert_eq!(RightPane::opened(true, true, true), RightPane::Changes);
        assert_eq!(RightPane::opened(false, true, false), RightPane::Stats);
        assert_eq!(RightPane::opened(false, false, true), RightPane::Settings);
        assert!(RightPane::Settings.takes_esc(false, true));
        assert!(!RightPane::Changes.takes_esc(true, true));
        assert!(!RightPane::None.takes_esc(true, true));
    }

    #[test]
    fn opening_from_another_pane_moves_the_viewer_host() {
        use crate::layout::{LayoutNode, SplitDir};
        let mut workspace = crate::layout::tests::bare(&[("a", false), ("b", false)]);
        workspace.tabs[0].layout = LayoutNode::Split {
            direction: SplitDir::Vertical,
            ratio: 0.5,
            first: Box::new(LayoutNode::Leaf(1000)),
            second: Box::new(LayoutNode::Leaf(2000)),
        };
        let mut viewer = FileViewer::default();
        let ctx = Context::default();
        viewer.pane_open = true;
        viewer.just_opened = true;
        sync_file_viewer_host(&mut viewer, &workspace, &ctx);
        assert_eq!(viewer.host, Some((workspace.tabs[0].id, workspace.tabs[0].focused_pane)));

        workspace.tabs[0].focused_pane = 2000;
        viewer.just_opened = true;
        sync_file_viewer_host(&mut viewer, &workspace, &ctx);
        assert_eq!(viewer.host, Some((workspace.tabs[0].id, 2000)));

        workspace.active_tab = 1;
        viewer.just_opened = true;
        sync_file_viewer_host(&mut viewer, &workspace, &ctx);
        assert_eq!(viewer.host, Some((workspace.tabs[1].id, workspace.tabs[1].focused_pane)));
    }

    #[test]
    fn viewer_closes_only_when_its_host_pane_or_tab_is_gone() {
        use crate::layout::{LayoutNode, SplitDir};
        let mut workspace = crate::layout::tests::bare(&[("a", false)]);
        workspace.tabs[0].layout = LayoutNode::Split {
            direction: SplitDir::Vertical,
            ratio: 0.5,
            first: Box::new(LayoutNode::Leaf(1000)),
            second: Box::new(LayoutNode::Leaf(2000)),
        };
        let mut viewer = FileViewer::default();
        let ctx = Context::default();
        viewer.pane_open = true;
        viewer.host = Some((workspace.tabs[0].id, 1000));

        workspace.tabs[0].layout = LayoutNode::Leaf(1000);
        sync_file_viewer_host(&mut viewer, &workspace, &ctx);
        assert!(viewer.pane_open, "closing another pane keeps the hosted viewer");

        workspace.tabs[0].layout = LayoutNode::Leaf(2000);
        sync_file_viewer_host(&mut viewer, &workspace, &ctx);
        assert!(!viewer.pane_open, "closing the host pane closes the viewer");

        viewer.pane_open = true;
        viewer.host = Some((workspace.tabs[0].id, 2000));
        workspace.tabs.clear();
        sync_file_viewer_host(&mut viewer, &workspace, &ctx);
        assert!(!viewer.pane_open, "closing the host tab closes the viewer");
    }

    #[test]
    fn viewer_without_a_host_is_closed() {
        let workspace = crate::layout::tests::bare(&[]);
        let mut viewer = FileViewer::default();
        viewer.open_text_in_pane(&Context::default(), "snapshot".into(), "text".into());
        sync_file_viewer_host(&mut viewer, &workspace, &Context::default());
        assert!(!viewer.pane_open);
    }

    /// epaint debug-asserts that a frame's texture uploads were handled before the output drops.
    fn discard(mut out: egui::FullOutput) {
        out.textures_delta.clear();
    }

    #[test]
    fn ctrl_tab_steps_sequentially_or_swaps_with_the_last_tab() {
        use crate::config::CtrlTabBehavior::{MostRecent, NextPrevious};
        let mut ws = crate::layout::tests::bare(&[("a", false), ("b", false), ("c", false)]);
        let (mut prev, mut seen) = (None, None);
        let mut step = |ws: &mut Workspace, dir, behavior| {
            step_tab(ws, dir, behavior, &mut prev, &mut seen);
            ws.active_tab
        };
        assert_eq!(step(&mut ws, 1, MostRecent), 0, "no history yet: stays put");
        assert_eq!(step(&mut ws, 1, NextPrevious), 1);
        assert_eq!(step(&mut ws, 1, NextPrevious), 2);
        assert_eq!(step(&mut ws, 1, NextPrevious), 0, "wraps forward");
        assert_eq!(step(&mut ws, -1, NextPrevious), 2, "wraps back");
        assert_eq!(step(&mut ws, 1, MostRecent), 0, "swaps to the previous tab");
        assert_eq!(step(&mut ws, 1, MostRecent), 2, "and back again");
        assert_eq!(step(&mut ws, 1, MostRecent), 0);
        ws.tabs.truncate(2);
        assert_eq!(step(&mut ws, 1, MostRecent), 0, "a closed previous tab is ignored");
    }

    #[test]
    fn ctrl_tab_most_recent_tracks_tab_id_after_closing_earlier_tab() {
        use crate::config::CtrlTabBehavior::MostRecent;
        let mut ws = crate::layout::tests::bare(&[("a", false), ("b", false), ("c", false), ("d", false)]);
        ws.active_tab = 1;
        let mut prev = None;
        let mut seen = ws.active_tab().map(|t| t.id);
        focus_tab(&mut ws, 3, &mut prev, &mut seen);
        // Closing tab "a" shifts "b" to index 0 and "d" to index 2.
        ws.tabs.remove(0);
        ws.active_tab = 2;
        step_tab(&mut ws, 1, MostRecent, &mut prev, &mut seen);
        assert_eq!(ws.active_tab, 0);
        assert_eq!(ws.tabs[ws.active_tab].title, "b");
    }

    #[test]
    fn settings_closes_only_after_workspace_changes() {
        assert!(!settings_closes_on_workspace_change(None, (false, Some(1))));
        assert!(!settings_closes_on_workspace_change(
            Some((false, Some(1))),
            (false, Some(1))
        ));
        assert!(settings_closes_on_workspace_change(
            Some((false, Some(1))),
            (false, Some(2))
        ));
        assert!(settings_closes_on_workspace_change(
            Some((true, Some(1))),
            (false, Some(1))
        ));
    }

    #[test]
    fn home_guards_terminal_shortcuts() {
        let mut ws = crate::layout::tests::bare(&[("a", false)]);
        ws.showing_home = true;
        let focused_before = ws.tabs[0].focused_pane;
        let ctx = Context::default();
        let mut menu = false;
        let mut sidebar = SidebarState::default();
        let mut palette = CommandPalette::default();
        let mut settings = SettingsModal::default();
        let mut stats = StatsPanel::new(Arc::new(Mutex::new(AnkarStatsStore::default())));
        let mut search = TermSearch::default();
        let mut hints_state = None;
        let mut hints_active = false;
        let mut hint_requested = false;
        let mut cfg = crate::config::Config::default();
        let mut tab_prev = None;
        let mut tab_seen = None;
        let mut close_request = None;
        let mut font_zoom = None;

        for action in [
            Action::PinActive,
            Action::SplitRight,
            Action::SplitDown,
            Action::NextPane,
            Action::PrevPane,
            Action::ScrollbackSearch,
        ] {
            let pinned = dispatch_shortcut_action(
                &ctx,
                action,
                Key::Space,
                &mut ws,
                &mut menu,
                &mut sidebar,
                &mut palette,
                &mut settings,
                &mut stats,
                &mut search,
                &mut hints_state,
                &mut hints_active,
                &mut hint_requested,
                &mut cfg,
                &mut tab_prev,
                &mut tab_seen,
                &mut close_request,
                &mut font_zoom,
            );
            assert!(!pinned, "{action:?} must not pin while Home is visible");
        }
        assert!(!ws.tabs[0].pinned);
        assert!(matches!(ws.tabs[0].layout, crate::layout::LayoutNode::Leaf(_)));
        assert!(ws.tabs[0].pending_panes.is_empty());
        assert_eq!(ws.tabs[0].focused_pane, focused_before);
        assert!(!search.is_open());
    }

    #[test]
    fn chord_matches_by_logical_or_physical_key() {
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let key_event = |key, physical_key| egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            repeat: false,
            modifiers: cs,
        };
        let ctx = Context::default();
        let hit = |ev| {
            let raw = egui::RawInput { events: vec![ev], ..Default::default() };
            let mut hit = false;
            ctx.begin_pass(raw);
            ctx.input_mut(|i| hit = consume_chord(i, cs, Key::T));
            discard(ctx.end_pass());
            hit
        };
        assert!(hit(key_event(Key::T, Some(Key::T))));
        assert!(hit(key_event(Key::Y, Some(Key::T))), "other logical key, T by position");
        assert!(!hit(key_event(Key::Y, Some(Key::Y))));
    }

    /// The whole path a real Ctrl+Shift+T takes inside egui: the event as Windows reports it
    /// (ctrl and command both set), `handle_shortcuts` run first in the frame, and nothing left
    /// over for the terminal view to forward to the PTY.
    #[test]
    fn ctrl_shift_t_opens_a_session_and_is_consumed_before_the_terminal_sees_it() {
        let modifiers = Modifiers { ctrl: true, shift: true, command: true, ..Default::default() };
        let key = |k| egui::Event::Key {
            key: k,
            physical_key: Some(Key::T),
            pressed: true,
            repeat: false,
            modifiers,
        };
        for event in [key(Key::T), key(Key::Y)] {
            let ctx = Context::default();
            let (spawn_tx, spawn_rx) = std::sync::mpsc::channel();
            let mut ws = Workspace {
                tabs: Vec::new(),
                active_tab: 0,
                showing_home: false,
                next_id: 1,
                profiles: crate::shell::list_profiles(),
                pending_profiles: None,
                term_spawn: crate::config::TermSpawnOpts::from(&crate::config::Config::default()),
                dirty: false,
                skip_save_until_dirty: true,
                last_autosave: std::time::Instant::now(),
                new_tab_placement: crate::config::NewTabPlacement::AfterCurrent,
                spawn_tx,
                spawn_rx,
            };
            let mut menu = false;
            let mut sidebar = SidebarState::default();
            let mut palette = CommandPalette::default();
            let mut settings = SettingsModal::default();
            let mut stats = StatsPanel::new(Arc::new(Mutex::new(AnkarStatsStore::default())));
            let mut search = TermSearch::default();
            let mut hints_state = HintState::open(
                99,
                &[("https://example.com", false)],
                0,
                (80, 24),
                std::time::Instant::now(),
            );
            assert!(hints_state.is_some());
            let mut hints_opened = false;
            let mut hints_active = true;
            let mut left_over = usize::MAX;
            let mut cfg = crate::config::Config::default();
            let mut tab_prev = None;
            let mut tab_seen = None;
            let raw = egui::RawInput { events: vec![event], ..Default::default() };
            discard(ctx.run_ui(raw, |ui| {
                let _ = handle_shortcuts(
                    ui,
                    &mut ws,
                    &mut menu,
                    &mut sidebar,
                    &mut palette,
                    &mut settings,
                    &mut stats,
                    &mut search,
                    &mut hints_state,
                    &mut hints_opened,
                    &mut hints_active,
                    false,
                    &mut cfg,
                    &mut tab_prev,
                    &mut tab_seen,
                    &mut None,
                );
                left_over = ui.input(|i| i.events.len());
            }));
            assert!(hints_state.is_none(), "running an app chord closes open hints");
            assert_eq!(ws.tabs.len(), 1, "a session was opened");
            assert_eq!(left_over, 0, "the key event never reaches the terminal");
        }
    }

    #[test]
    fn ctrl_shift_space_opens_hints_and_consumes_the_chord_with_search_open_or_closed() {
        for search_open in [false, true] {
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            std::thread::spawn(move || {
                let result = (|| {
                    let ctx = Context::default();
                    let mut profile = crate::shell::ShellProfile::cmd();
                    profile.args = vec!["/K".into(), "echo https://example.com".into()];
                    let mut ws = crate::layout::tests::bare(&[]);
                    ws.profiles.push(profile.clone());
                    ws.open_tab(&ctx, &profile, None).map_err(|e| e.to_string())?;

                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    loop {
                        ws.poll_spawns();
                        let tab = ws.active_tab().ok_or("missing active tab")?;
                        if let Some(session) = tab.sessions.get(&tab.focused_pane) {
                            if session.viewport_rows().iter().any(|(row, _)| row.contains("https://example.com")) {
                                break;
                            }
                        }
                        if std::time::Instant::now() >= deadline {
                            return Err("URL did not reach the live session viewport".to_owned());
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }

                    let modifiers = Modifiers { ctrl: true, shift: true, command: true, ..Default::default() };
                    let raw = egui::RawInput {
                        events: vec![
                            egui::Event::Key {
                                key: Key::Space,
                                physical_key: Some(Key::Space),
                                pressed: true,
                                repeat: false,
                                modifiers,
                            },
                            egui::Event::Text(" ".into()),
                        ],
                        ..Default::default()
                    };
                    let mut menu = false;
                    let mut sidebar = SidebarState::default();
                    let mut palette = CommandPalette::default();
                    let mut settings = SettingsModal::default();
                    let mut stats = StatsPanel::new(Arc::new(Mutex::new(AnkarStatsStore::default())));
                    let mut search = TermSearch::default();
                    if search_open {
                        search.toggle();
                    }
                    let mut hints_state = None;
                    let mut hints_opened = false;
                    let mut hints_active = false;
                    let mut cfg = crate::config::Config::default();
                    let mut tab_prev = None;
                    let mut tab_seen = None;
                    let mut opened = false;
                    let mut left_over = usize::MAX;
                    discard(ctx.run_ui(raw, |ui| {
                        let _ = handle_shortcuts(
                            ui,
                            &mut ws,
                            &mut menu,
                            &mut sidebar,
                            &mut palette,
                            &mut settings,
                            &mut stats,
                            &mut search,
                            &mut hints_state,
                            &mut hints_opened,
                            &mut hints_active,
                            false,
                            &mut cfg,
                            &mut tab_prev,
                            &mut tab_seen,
                            &mut None,
                        );
                        if hints_state.is_some() || hints_active {
                            let _ = ui.input_mut(|i| {
                                hints::capture_input(
                                    &mut hints_state,
                                    i,
                                    hints_opened,
                                    hints_active,
                                )
                            });
                        }
                        opened = hints_state.is_some();
                        left_over = ui.input(|i| i.events.len());
                    }));
                    if !opened {
                        return Err("hint mode did not open".to_owned());
                    }
                    if left_over != 0 {
                        return Err(format!("{left_over} input events reached the terminal"));
                    }
                    Ok(())
                })();
                let _ = tx.send(result);
            });

            rx.recv_timeout(std::time::Duration::from_secs(7))
                .expect("handle_shortcuts deadlocked on the egui Context lock")
                .unwrap();
        }
    }

    #[test]
    fn ctrl_equals_minus_zero_zoom_the_terminal_font_within_limits() {
        let press = |key, modifiers| {
            let ev = egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
            let ctx = Context::default();
            ctx.begin_pass(egui::RawInput { events: vec![ev], ..Default::default() });
            let map = shortcuts::keymap(&std::collections::BTreeMap::new());
            let size = ctx.input_mut(|i| zoom_request(i, 12.0, &map));
            discard(ctx.end_pass());
            size
        };
        let ctrl = Modifiers::COMMAND;
        assert_eq!(press(Key::Equals, ctrl), Some(13.0));
        assert_eq!(press(Key::Plus, ctrl | Modifiers::SHIFT), Some(13.0));
        assert_eq!(press(Key::Minus, ctrl), Some(11.0));
        assert_eq!(press(Key::Num0, ctrl), Some(ui_theme::DEFAULT_TERM_FONT));
        assert_eq!(press(Key::Equals, Modifiers::NONE), None);
        assert_eq!(zoomed_font(32.0, 1.0), 32.0, "zoom stops at 32 px");
        assert_eq!(zoomed_font(8.0, -1.0), 8.0, "and at 8 px");
        assert_eq!(zoomed_font(10.0, 3.0), 13.0, "wheel steps accumulate in one frame");
        assert_eq!(zoom_toast_text(12.0), "12 px");
    }

    #[test]
    fn logo_sits_top_left_and_tabs_follow_it() {
        let bar = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1100.0, TAB_BAR_H));
        let s = strip_slots(bar, false);
        assert!((36.0..=38.0).contains(&TAB_BAR_H), "Warp-like strip height");
        assert_eq!(s.content, bar, "the title bar has no bottom divider");
        let logo_mid = (s.logo.top() + s.logo.bottom()) * 0.5;
        assert!(
            (logo_mid - bar.center().y).abs() < 0.51,
            "logo is vertically centred in the title bar"
        );
        assert!(
            s.logo.left() >= 16.0 && s.logo.left() <= 20.0,
            "logo inset from the window edge"
        );
        assert!(s.tabs_left > s.logo.right() && s.tabs_left - s.logo.right() <= 16.0, "tabs follow the logo");
    }

    #[test]
    fn window_edges_and_corners_map_to_resize_directions() {
        let win = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(800.0, 600.0));
        let at = |x, y| edge_at(egui::pos2(x, y), win);
        assert_eq!(at(0.0, 300.0), Some(West));
        assert_eq!(at(799.0, 300.0), Some(East));
        assert_eq!(at(400.0, 1.0), Some(North));
        assert_eq!(at(400.0, 599.0), Some(South));
        assert_eq!(at(3.0, 3.0), Some(NorthWest));
        assert_eq!(at(797.0, 597.0), Some(SouthEast));
        assert_eq!(at(400.0, 300.0), None);
        assert_eq!(at(400.0, 16.0), None, "the bar below the top edge only drags");
    }

    #[test]
    fn in_app_toast_settings_control_suppression_and_expiry() {
        assert!(toast_frame_motion(false, Duration::from_millis(100), 5).is_none());
        assert!(toast_frame_motion(true, Duration::from_secs(2), 5).is_some());
        assert!(toast_frame_motion(true, Duration::from_secs(5), 5).is_none());

        let ctx = Context::default();
        let mut zoom = Some((12.0, std::time::Instant::now()));
        let mut notif = Some((
            crate::status::InAppToast {
                needs_you: true,
                text: "waiting".into(),
            },
            std::time::Instant::now(),
        ));
        paint_zoom_toast(&ctx, &mut zoom, false, 5);
        paint_notif_toast(&ctx, &mut notif, false, 5);
        assert!(zoom.is_none());
        assert!(notif.is_none());
    }
}
