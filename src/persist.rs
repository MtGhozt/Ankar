use crate::layout::{LayoutNode, SplitDir, Tab, Workspace};
use crate::shell::{self, ShellProfile};
use egui::Context;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SavedWorkspace {
    pub active_tab: usize,
    pub tabs: Vec<SavedTab>,
    pub archived: Vec<ArchivedSession>,
    /// Sidebar project groups (`sidebar::project_group_key`) that stay expanded.
    #[serde(default)]
    pub expanded_projects: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedTab {
    pub title: String,
    pub profile_id: String,
    pub cwd: Option<PathBuf>,
    pub layout: SavedLayout,
    pub focused_pane: u64,
    pub command: Option<String>,
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    pub session_name: String,
    pub pinned: bool,
    /// User rename. Missing on older sessions.json.
    #[serde(default)]
    pub custom_title: Option<String>,
    /// Real agent id/name (e.g. `opencode`), kept separate from the tab title.
    #[serde(default)]
    pub agent: Option<String>,
    /// Saved session id passed when resuming from sidebar history.
    #[serde(default)]
    pub resumed_session_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum SavedLayout {
    Leaf {
        id: u64,
        profile_id: String,
        cwd: Option<PathBuf>,
        command: Option<String>,
        #[serde(default)]
        program: Option<String>,
        #[serde(default)]
        args: Vec<String>,
    },
    Split {
        direction: SplitDirSerde,
        ratio: f32,
        first: Box<SavedLayout>,
        second: Box<SavedLayout>,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum SplitDirSerde {
    Horizontal,
    Vertical,
}

impl From<SplitDir> for SplitDirSerde {
    fn from(d: SplitDir) -> Self {
        match d {
            SplitDir::Horizontal => Self::Horizontal,
            SplitDir::Vertical => Self::Vertical,
        }
    }
}

impl From<SplitDirSerde> for SplitDir {
    fn from(d: SplitDirSerde) -> Self {
        match d {
            SplitDirSerde::Horizontal => Self::Horizontal,
            SplitDirSerde::Vertical => Self::Vertical,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchivedSession {
    pub name: String,
    pub profile_id: String,
    pub cwd: Option<PathBuf>,
    pub command: Option<String>,
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
}

pub fn save_workspace(
    ws: &Workspace,
    archived: &[ArchivedSession],
    expanded_projects: &[String],
) -> anyhow::Result<()> {
    let path = crate::config::Config::sessions_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let saved = SavedWorkspace {
        active_tab: ws.active_tab,
        tabs: ws.tabs.iter().map(tab_to_saved).collect(),
        archived: archived.to_vec(),
        expanded_projects: expanded_projects.to_vec(),
    };
    let text = serde_json::to_string_pretty(&saved)?;
    atomic_write(&path, &text)?;
    Ok(())
}

pub(crate) fn atomic_write(path: &Path, text: &str) -> anyhow::Result<()> {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    let tmp = path.with_extension(format!("{ext}.tmp"));
    fs::write(&tmp, text)?;
    if path.exists() {
        let bak = path.with_extension(format!("{ext}.bak"));
        let _ = fs::remove_file(&bak);
        fs::rename(path, &bak)?;
        if let Err(e) = fs::rename(&tmp, path) {
            let _ = fs::rename(&bak, path);
            return Err(e.into());
        }
        let _ = fs::remove_file(&bak);
    } else {
        fs::rename(&tmp, path)?;
    }
    Ok(())
}

pub type LoadedWorkspace = (
    Vec<Tab>,
    usize,
    Vec<ArchivedSession>,
    u64,
    bool,
    Vec<DeferredSpawn>,
    Vec<String>,
);

/// A saved pane whose console starts off the UI thread.
pub struct DeferredSpawn {
    pub tab_id: u64,
    pub pane_id: u64,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub immediate: bool,
}

struct PaneSpec {
    pane_id: u64,
    saved_id: u64,
    program: String,
    args: Vec<String>,
    cwd: Option<PathBuf>,
    launch: crate::layout::PaneLaunch,
}

/// Which restored tabs get a console before the window is shown.
/// The active index is clamped into range; it is the only immediate tab.
fn restore_spawn_plan(active: usize, tab_count: usize) -> (Vec<usize>, Vec<usize>) {
    if tab_count == 0 {
        return (Vec::new(), Vec::new());
    }
    let active = active.min(tab_count - 1);
    let mut now = Vec::with_capacity(1);
    let mut later = Vec::with_capacity(tab_count - 1);
    for i in 0..tab_count {
        if i == active {
            now.push(i);
        } else {
            later.push(i);
        }
    }
    (now, later)
}

/// Returns `(tabs, active, archived, next_id, corrupt, deferred)`.
/// `corrupt` is true when the JSON did not parse — caller must not overwrite
/// until the user makes a structural change. Hidden tabs are fully built here;
/// only their PTYs are deferred.
pub(crate) fn last_used_cwd_from_json(text: &str) -> Option<PathBuf> {
    let saved: SavedWorkspace = serde_json::from_str(text).ok()?;
    let tab = saved.tabs.get(saved.active_tab).or_else(|| saved.tabs.first())?;
    tab.cwd.clone().filter(|p| p.is_dir())
}

pub fn last_used_cwd() -> Option<PathBuf> {
    let path = crate::config::Config::sessions_path().ok()?;
    let text = fs::read_to_string(path).ok()?;
    last_used_cwd_from_json(&text)
}

pub fn load_workspace(
    _ctx: &Context,
    profiles: &[ShellProfile],
    config: &crate::config::Config,
    _term_spawn: &crate::config::TermSpawnOpts,
    restore_sessions: bool,
) -> anyhow::Result<LoadedWorkspace> {
    let path = crate::config::Config::sessions_path()?;
    if !path.exists() {
        return Ok((Vec::new(), 0, Vec::new(), 1, false, Vec::new(), Vec::new()));
    }
    let text = fs::read_to_string(&path)?;
    let saved: SavedWorkspace = match serde_json::from_str(&text) {
        Ok(s) => s,
        Err(e) => {
            log::warn!("sessions.json parse failed: {e}");
            let bad = path.with_extension("json.bad");
            if let Err(copy_err) = fs::copy(&path, &bad) {
                log::warn!("could not back up broken sessions.json: {copy_err}");
            } else {
                log::warn!("broken sessions copied to {}", bad.display());
            }
            return Ok((Vec::new(), 0, Vec::new(), 1, true, Vec::new(), Vec::new()));
        }
    };
    let expanded_projects = saved.expanded_projects.clone();
    if !restore_sessions {
        return Ok((
            Vec::new(),
            0,
            saved.archived,
            1,
            false,
            Vec::new(),
            expanded_projects,
        ));
    }
    let mut next_id = 1u64;
    let built: Vec<_> = saved
        .tabs
        .iter()
        .map(|st| restore_tab(st, profiles, config, &mut next_id))
        .collect();
    let (now, _) = restore_spawn_plan(saved.active_tab, built.len());
    let active = now.first().copied().unwrap_or(0);
    let mut deferred = Vec::new();
    let mut tabs = Vec::with_capacity(built.len());
    for (i, (mut tab, panes)) in built.into_iter().enumerate() {
        let immediate = i == active;
        for pane in panes {
            tab.pending_panes
                .insert(pane.pane_id, crate::layout::PaneSpawnState::Starting);
            deferred.push(DeferredSpawn {
                tab_id: tab.id,
                pane_id: pane.pane_id,
                program: pane.program,
                args: pane.args,
                cwd: pane.cwd,
                immediate,
            });
        }
        tabs.push(tab);
    }
    Ok((
        tabs,
        active,
        saved.archived,
        next_id,
        false,
        deferred,
        expanded_projects,
    ))
}

fn tab_to_saved(tab: &Tab) -> SavedTab {
    SavedTab {
        title: tab.title.clone(),
        profile_id: tab.profile_id.clone(),
        cwd: tab.cwd.clone(),
        layout: layout_to_saved(&tab.layout, tab),
        focused_pane: tab.focused_pane,
        command: tab.command.clone(),
        program: tab.program.clone(),
        args: tab.args.clone(),
        session_name: tab.session_name.clone(),
        pinned: tab.pinned,
        custom_title: tab.custom_title.clone(),
        agent: tab.agent.clone(),
        resumed_session_id: tab.resumed_session_id.clone(),
    }
}

fn layout_to_saved(node: &LayoutNode, tab: &Tab) -> SavedLayout {
    match node {
        LayoutNode::Leaf(id) => {
            let launch = tab.pane_launch.get(id);
            let cwd = tab
                .sessions
                .get(id)
                .map(|s| crate::footer::footer_cwd(s.cwd().as_deref(), s.launch_cwd()).to_path_buf())
                .or_else(|| launch.and_then(|l| l.cwd.clone()))
                .or_else(|| tab.cwd.clone());
            SavedLayout::Leaf {
                id: *id,
                profile_id: launch
                    .map(|l| l.profile_id.clone())
                    .unwrap_or_else(|| tab.profile_id.clone()),
                cwd,
                command: launch
                    .map(|l| l.command.clone())
                    .unwrap_or_else(|| tab.command.clone()),
                program: launch
                    .map(|l| l.program.clone())
                    .unwrap_or_else(|| tab.program.clone()),
                args: launch
                    .map(|l| l.args.clone())
                    .unwrap_or_else(|| tab.args.clone()),
            }
        }
        LayoutNode::Split {
            direction,
            ratio,
            first,
            second,
        } => SavedLayout::Split {
            direction: (*direction).into(),
            ratio: *ratio,
            first: Box::new(layout_to_saved(first, tab)),
            second: Box::new(layout_to_saved(second, tab)),
        },
    }
}

fn is_upgradable_agent_args(args: &[String], id: &str) -> bool {
    !args.iter().any(|a| a.eq_ignore_ascii_case("-NoExit"))
        && !args.iter().any(|a| a.contains(id))
        && args.iter().any(|a| a.eq_ignore_ascii_case("-Command"))
}

fn maybe_upgrade_saved_agent_resume(
    saved: &SavedTab,
    panes: &mut [PaneSpec],
    tab_args: &mut Vec<String>,
    tab_command: &mut Option<String>,
    config: &crate::config::Config,
) {
    if saved.profile_id != "command" {
        return;
    }
    let Some(agent) = saved
        .agent
        .as_deref()
        .and_then(crate::agent_history::HistoryAgent::from_name)
    else {
        return;
    };
    let Some(id) = saved
        .resumed_session_id
        .as_deref()
        .filter(|s| crate::agent_history::is_valid_session_id(agent, s))
    else {
        return;
    };
    let Some((_cmd, script)) =
        crate::agent_history::resume_powershell_script(agent, id, config)
    else {
        return;
    };
    let new_args = vec!["-NoLogo".into(), "-Command".into(), script];
    if let Some(prog) = saved.program.as_deref().filter(|p| !p.is_empty()) {
        if is_upgradable_agent_args(tab_args, id) {
            *tab_args = new_args.clone();
            *tab_command = Some(format!("{prog} {}", new_args.join(" ")));
        }
    }
    for pane in panes {
        if pane.launch.profile_id == "command"
            && pane.launch.program.as_deref().is_some_and(|p| !p.is_empty())
            && is_upgradable_agent_args(&pane.args, id)
        {
            pane.args = new_args.clone();
            pane.launch.args = new_args.clone();
            pane.launch.command = Some(format!("{} {}", pane.program, new_args.join(" ")));
        }
    }
}

fn restore_tab(
    saved: &SavedTab,
    profiles: &[ShellProfile],
    config: &crate::config::Config,
    next_id: &mut u64,
) -> (Tab, Vec<PaneSpec>) {
    let mut panes = Vec::new();
    let layout = layout_from_saved(&saved.layout, profiles, next_id, &mut panes);
    let tab_id = *next_id;
    *next_id += 1;
    let cwd = resolve_cwd(saved.cwd.clone());
    let sessions = HashMap::new();
    let focused = panes
        .iter()
        .find(|p| p.saved_id == saved.focused_pane)
        .map(|p| p.pane_id)
        .or_else(|| crate::layout::collect_leaves(&layout).into_iter().next())
        .unwrap_or(0);
    let mut tab_args = saved.args.clone();
    let mut tab_command = saved.command.clone();
    maybe_upgrade_saved_agent_resume(saved, &mut panes, &mut tab_args, &mut tab_command, config);
    let mut pane_launch = HashMap::new();
    for p in &panes {
        pane_launch.insert(p.pane_id, p.launch.clone());
    }
    let tab = Tab {
        id: tab_id,
        title: saved.title.clone(),
        custom_title: saved.custom_title.clone().filter(|s| !s.is_empty()),
        profile_id: saved.profile_id.clone(),
        cwd: cwd.clone(),
        layout,
        sessions,
        focused_pane: focused,
        command: tab_command,
        program: saved.program.clone(),
        args: tab_args,
        session_name: saved.session_name.clone(),
        pinned: saved.pinned,
        project_key: project_key_for(cwd.as_ref()),
        status: crate::layout::SessionStatus::Idle,
        needs_you: false,
        blocked_kind: crate::terminal::BlockedKind::Other,
        unseen: false,
        last_turn: None,
        activity: None,
        exit_code: None,
        status_changed_at: std::time::Instant::now(),
        prev_status: crate::layout::SessionStatus::Idle,
        agent: saved.agent.clone().filter(|s| !s.is_empty()),
        resumed_session_id: saved.resumed_session_id.clone().filter(|s| !s.is_empty()),
        session_title: None,
        detected: None,
        busy_child: false,
        zoomed_pane: None,
        pending_panes: HashMap::new(),
        pane_launch,
    };
    (tab, panes)
}

fn resolve_cwd(cwd: Option<PathBuf>) -> Option<PathBuf> {
    match cwd {
        Some(p) if p.is_dir() => Some(p),
        Some(p) => {
            log::warn!(
                "saved cwd {} no longer exists; falling back to home",
                p.display()
            );
            dirs::home_dir()
        }
        None => None,
    }
}

fn layout_from_saved(
    node: &SavedLayout,
    profiles: &[ShellProfile],
    next_id: &mut u64,
    panes: &mut Vec<PaneSpec>,
) -> LayoutNode {
    match node {
        SavedLayout::Leaf {
            id: saved_id,
            profile_id,
            cwd,
            command,
            program,
            args,
        } => {
            let id = *next_id;
            *next_id += 1;
            let cwd = resolve_cwd(cwd.clone());
            let (spawn_prog, spawn_args) = spawn_argv(profile_id, command, program, args, profiles);
            panes.push(PaneSpec {
                pane_id: id,
                saved_id: *saved_id,
                program: spawn_prog,
                args: spawn_args,
                cwd: cwd.clone(),
                launch: crate::layout::PaneLaunch {
                    profile_id: profile_id.clone(),
                    cwd,
                    command: command.clone(),
                    program: program.clone(),
                    args: args.clone(),
                },
            });
            LayoutNode::Leaf(id)
        }
        SavedLayout::Split {
            direction,
            ratio,
            first,
            second,
        } => LayoutNode::Split {
            direction: (*direction).into(),
            ratio: *ratio,
            first: Box::new(layout_from_saved(first, profiles, next_id, panes)),
            second: Box::new(layout_from_saved(second, profiles, next_id, panes)),
        },
    }
}

fn spawn_argv(
    profile_id: &str,
    command: &Option<String>,
    program: &Option<String>,
    args: &[String],
    profiles: &[ShellProfile],
) -> (String, Vec<String>) {
    let profile = shell::profile_for_id(profiles, profile_id);
    if let Some(prog) = program.as_ref().filter(|p| !p.is_empty()) {
        (prog.clone(), args.to_vec())
    } else if command.is_some() {
        // Legacy sessions.json: command-only tabs would be re-wrapped in
        // pwsh -Command and break on paths with spaces. Restore a plain
        // default-profile shell instead.
        log::warn!(
            "legacy command tab without program/args ({command:?}); opening default shell"
        );
        let def = shell::default_profile();
        (def.program, def.args)
    } else {
        (profile.program, profile.args)
    }
}

/// Normalize Windows separators, strip verbatim prefixes (`\\?\`, `\\?\UNC\`),
/// uppercase ASCII drive letters, and trim trailing `\` while keeping `C:\`.
pub fn normalize_project_path(path: &Path) -> PathBuf {
    let mut s = path.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let up = (bytes[0] as char).to_ascii_uppercase();
        s.replace_range(0..1, &up.to_string());
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    PathBuf::from(s)
}

/// Compare two paths after normalization (case-insensitive on Windows).
pub fn same_path_ci(a: &Path, b: &Path) -> bool {
    let na = normalize_project_path(a);
    let nb = normalize_project_path(b);
    #[cfg(windows)]
    {
        na.to_string_lossy().to_lowercase() == nb.to_string_lossy().to_lowercase()
    }
    #[cfg(not(windows))]
    {
        na == nb
    }
}

fn canonical_local_path(path: &Path) -> PathBuf {
    let norm = normalize_project_path(path);
    #[cfg(windows)]
    {
        if !norm.to_string_lossy().starts_with(r"\\") {
            return fs::canonicalize(&norm)
                .map(|p| normalize_project_path(&p))
                .unwrap_or(norm);
        }
    }
    norm
}

/// The project a session belongs to, as a path: the git repo root above `cwd` (folders are
/// walked up looking for `.git`), else `cwd` itself. The home folder never counts as a repo
/// root, so a stray `~/.git` cannot turn every session into one project.
pub fn project_key_for(cwd: Option<&PathBuf>) -> String {
    let Some(cwd) = cwd else {
        return "(no project)".into();
    };
    let resolved = canonical_local_path(cwd);
    let home = dirs::home_dir().map(|h| canonical_local_path(&h));
    let root = resolved
        .ancestors()
        .take_while(|p| home.as_deref().is_none_or(|h| !same_path_ci(p, h)))
        .find(|p| p.join(".git").exists())
        .unwrap_or(resolved.as_path());
    root.display().to_string()
}

pub fn project_name(cwd: Option<&PathBuf>) -> String {
    cwd.and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "No project".into())
}

/// Same default `main` uses when nothing is saved.
pub const DEFAULT_WINDOW_POINTS: [f32; 2] = [1100.0, 700.0];

/// One monitor, in physical pixels. `scale` is its DPI (`pixels_per_point`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonitorPx {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub scale: f32,
}

/// Outer position and inner size in physical pixels, plus the scale they were saved at.
/// Point size is `inner_px / scale`. Saving the physical size as points makes the window
/// a scale-factor larger on every launch.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    pub x: f32,
    pub y: f32,
    pub inner_px_w: f32,
    pub inner_px_h: f32,
    pub scale: f32,
    #[serde(default)]
    pub maximized: bool,
}

/// Where to put the window. Physical pixels, same fields as [`SavedWindow`].
pub type WindowPlacement = SavedWindow;

fn sane_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
}

fn overlaps(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    let (ax, ay, aw, ah) = a;
    let (bx, by, bw, bh) = b;
    aw > 0.0
        && ah > 0.0
        && bw > 0.0
        && bh > 0.0
        && ax < bx + bw
        && ax + aw > bx
        && ay < by + bh
        && ay + ah > by
}

/// The saved inner rect meets some monitor (physical pixels).
pub fn window_visible(saved: &SavedWindow, monitors: &[MonitorPx]) -> bool {
    if !saved.x.is_finite()
        || !saved.y.is_finite()
        || !saved.inner_px_w.is_finite()
        || !saved.inner_px_h.is_finite()
    {
        return false;
    }
    if !(saved.scale.is_finite() && saved.scale > 0.0) {
        return false;
    }
    let rect = (saved.x, saved.y, saved.inner_px_w, saved.inner_px_h);
    monitors.iter().any(|m| overlaps(rect, (m.x, m.y, m.w, m.h)))
}

/// Saved rect if any monitor shows it; otherwise the default point size centered on `monitors[primary]`.
pub fn window_placement(saved: &SavedWindow, monitors: &[MonitorPx], primary: usize) -> WindowPlacement {
    if window_visible(saved, monitors) {
        return *saved;
    }
    let Some(mon) = monitors.get(primary).or_else(|| monitors.first()) else {
        return SavedWindow {
            x: 0.0,
            y: 0.0,
            inner_px_w: DEFAULT_WINDOW_POINTS[0],
            inner_px_h: DEFAULT_WINDOW_POINTS[1],
            scale: 1.0,
            maximized: false,
        };
    };
    let scale = sane_scale(mon.scale);
    let w = DEFAULT_WINDOW_POINTS[0] * scale;
    let h = DEFAULT_WINDOW_POINTS[1] * scale;
    SavedWindow {
        x: mon.x + (mon.w - w) * 0.5,
        y: mon.y + (mon.h - h) * 0.5,
        inner_px_w: w,
        inner_px_h: h,
        scale,
        maximized: false,
    }
}

/// Physical inner size to request while the window still has `live_scale`.
/// Same scale: the saved pixels. A different scale: the saved point size at the live
/// scale, so the DPI change after the move does not scale the pixels a second time.
pub fn inner_px_for_live_scale(place: &WindowPlacement, live_scale: f32) -> (f32, f32) {
    let live = sane_scale(live_scale);
    let saved = sane_scale(place.scale);
    if (live - saved).abs() < 0.02 {
        (place.inner_px_w, place.inner_px_h)
    } else {
        (place.inner_px_w / saved * live, place.inner_px_h / saved * live)
    }
}

fn window_path() -> anyhow::Result<PathBuf> {
    Ok(crate::config::Config::config_dir()?.join("window.json"))
}

pub fn load_window() -> Option<SavedWindow> {
    let path = window_path().ok()?;
    let text = fs::read_to_string(&path).ok()?;
    match serde_json::from_str(&text) {
        Ok(saved) => Some(saved),
        Err(e) => {
            log::warn!("window.json parse failed: {e}");
            None
        }
    }
}

pub fn save_window(saved: &SavedWindow) -> anyhow::Result<()> {
    let path = window_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    atomic_write(&path, &serde_json::to_string_pretty(saved)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(x: f32, y: f32, w: f32, h: f32, scale: f32) -> MonitorPx {
        MonitorPx { x, y, w, h, scale }
    }

    #[test]
    fn a_rect_off_every_monitor_centers_the_default_on_the_primary() {
        let monitors = [
            mon(0.0, 0.0, 2560.0, 1440.0, 1.5),
            mon(2560.0, 0.0, 1920.0, 1080.0, 1.0),
        ];
        let saved = SavedWindow {
            x: 9000.0,
            y: 9000.0,
            inner_px_w: 800.0,
            inner_px_h: 600.0,
            scale: 1.0,
            maximized: true,
        };
        assert!(!window_visible(&saved, &monitors));
        let place = window_placement(&saved, &monitors, 0);
        assert!(!place.maximized);
        assert_eq!(place.scale, 1.5);
        assert_eq!(place.inner_px_w, 1100.0 * 1.5);
        assert_eq!(place.inner_px_h, 700.0 * 1.5);
        assert_eq!(place.x, (2560.0 - 1100.0 * 1.5) * 0.5);
        assert_eq!(place.y, (1440.0 - 700.0 * 1.5) * 0.5);
        // The side monitor is not the fallback target.
        let on_side = window_placement(&saved, &monitors, 1);
        assert_eq!(on_side.x, 2560.0 + (1920.0 - 1100.0) * 0.5);
        assert_eq!(on_side.scale, 1.0);
    }

    #[test]
    fn a_rect_on_another_monitor_keeps_its_point_size() {
        let monitors = [
            mon(0.0, 0.0, 1920.0, 1080.0, 1.0),
            mon(-1920.0, 0.0, 1920.0, 1080.0, 1.5),
        ];
        let saved = SavedWindow {
            x: -1500.0,
            y: 80.0,
            inner_px_w: 1650.0,
            inner_px_h: 1050.0,
            scale: 1.5,
            maximized: true,
        };
        assert!(window_visible(&saved, &monitors), "left monitor");
        let place = window_placement(&saved, &monitors, 0);
        assert_eq!(place, saved);
        assert_eq!(inner_px_for_live_scale(&place, 1.5), (1650.0, 1050.0));
        // Live scale is the monitor the window is created on, not the saved one.
        assert_eq!(inner_px_for_live_scale(&place, 1.0), (1100.0, 700.0));
        let gap = SavedWindow { x: 1920.0, y: 0.0, inner_px_w: 40.0, inner_px_h: 40.0, ..saved };
        assert!(!window_visible(&gap, &monitors));
    }

    #[test]
    fn project_is_the_git_root_above_the_cwd_else_the_cwd() {
        let base = std::env::temp_dir().join(format!("ankar-proj-{}", std::process::id()));
        let repo = base.join("my-repo");
        let deep = repo.join("src").join("deep");
        let plain = base.join("plain");
        fs::create_dir_all(&deep).unwrap();
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(&plain).unwrap();
        let repo_key = canonical_local_path(&repo).display().to_string();
        let plain_key = canonical_local_path(&plain).display().to_string();
        assert_eq!(project_key_for(Some(&deep)), repo_key);
        assert_eq!(project_key_for(Some(&repo)), repo_key);
        assert_eq!(project_key_for(Some(&plain)), plain_key);
        assert_eq!(project_key_for(None), "(no project)");
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn windows_project_key_normalizes_case_slashes_and_trailing_sep() {
        let base = std::env::temp_dir().join(format!("ankar-proj-ci-{}", std::process::id()));
        let real = base.join("Terminal");
        fs::create_dir_all(&real).unwrap();
        let canonical = project_key_for(Some(&real));
        let lower_slashes = PathBuf::from(
            format!("{}/", real.display())
                .to_lowercase()
                .replace('\\', "/"),
        );
        assert_eq!(project_key_for(Some(&lower_slashes)), canonical);
        assert!(canonical.ends_with(r"\Terminal"), "got {canonical}");
        assert!(same_path_ci(
            Path::new(r"C:\Programacion\Terminal"),
            Path::new("c:/programacion/terminal/"),
        ));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn only_the_active_tab_spawns_before_the_first_frame() {
        let (now, later) = restore_spawn_plan(1, 4);
        assert_eq!(now, vec![1]);
        assert_eq!(later, vec![0, 2, 3]);

        let (now, later) = restore_spawn_plan(0, 1);
        assert_eq!(now, vec![0]);
        assert!(later.is_empty());

        let (now, later) = restore_spawn_plan(9, 3);
        assert_eq!(now, vec![2]);
        assert_eq!(later, vec![0, 1]);
    }

    #[test]
    fn split_launcher_tab_round_trips_in_memory() {
        let mut pending_panes = HashMap::new();
        pending_panes.insert(1, crate::layout::PaneSpawnState::Starting);
        let tab = Tab {
            id: 1,
            title: "opencode".into(),
            custom_title: None,
            profile_id: "launcher".into(),
            cwd: None,
            layout: LayoutNode::Split {
                direction: SplitDir::Horizontal,
                ratio: 0.5,
                first: Box::new(LayoutNode::Leaf(10)),
                second: Box::new(LayoutNode::Leaf(11)),
            },
            sessions: HashMap::new(),
            focused_pane: 10,
            command: None,
            program: Some("powershell.exe".into()),
            args: vec![
                "-NoLogo".to_string(),
                "-Command".to_string(),
                "opencode".to_string(),
            ],
            session_name: "opencode".into(),
            pinned: false,
            project_key: String::new(),
            status: crate::layout::SessionStatus::Idle,
            needs_you: false,
            blocked_kind: crate::terminal::BlockedKind::Other,
            unseen: false,
            last_turn: None,
            activity: None,
            exit_code: None,
            status_changed_at: std::time::Instant::now(),
            prev_status: crate::layout::SessionStatus::Idle,
            agent: None,
            resumed_session_id: None,
            session_title: None,
            detected: None,
            busy_child: false,
            zoomed_pane: None,
            pending_panes,
            pane_launch: HashMap::new(),
        };
        let saved = SavedWorkspace {
            active_tab: 0,
            tabs: vec![tab_to_saved(&tab)],
            archived: Vec::new(),
            expanded_projects: vec!["Ankar".into()],
        };
        let json = serde_json::to_string(&saved).unwrap();
        let back: SavedWorkspace = serde_json::from_str(&json).unwrap();
        assert_eq!(back.expanded_projects, vec!["Ankar"]);
        let st = &back.tabs[0];
        let mut next_id = 1u64;
        let mut panes = Vec::new();
        let layout = layout_from_saved(&st.layout, &[], &mut next_id, &mut panes);
        match &layout {
            LayoutNode::Split { first, second, .. } => {
                assert!(matches!(first.as_ref(), LayoutNode::Leaf(_)));
                assert!(matches!(second.as_ref(), LayoutNode::Leaf(_)));
            }
            LayoutNode::Leaf(_) => panic!("split was dropped"),
        }
        let leaves = saved_leaves(&st.layout);
        assert_eq!(leaves.len(), 2);
        assert_eq!(panes.len(), 2);
        assert!(st.custom_title.is_none());
        for (pane, leaf) in panes.iter().zip(&leaves) {
            let SavedLayout::Leaf {
                profile_id,
                command,
                program,
                args,
                ..
            } = leaf
            else {
                panic!("expected a leaf");
            };
            let spawned = spawn_argv(profile_id, command, program, args, &[]);
            let launcher = [
                "-NoLogo".to_string(),
                "-Command".to_string(),
                "opencode".to_string(),
            ];
            assert_eq!(spawned.0, "powershell.exe");
            assert_eq!(spawned.1, launcher);
            assert_eq!(pane.program, spawned.0);
            assert_eq!(pane.args, spawned.1);
        }
    }

    #[test]
    fn custom_title_round_trips_and_old_json_omits_it() {
        let saved = SavedTab {
            title: "auto".into(),
            profile_id: "pwsh".into(),
            cwd: None,
            layout: SavedLayout::Leaf {
                id: 1,
                profile_id: "pwsh".into(),
                cwd: None,
                command: None,
                program: None,
                args: vec![],
            },
            focused_pane: 1,
            command: None,
            program: None,
            args: vec![],
            session_name: "auto".into(),
            pinned: false,
            custom_title: Some("Mine".into()),
            agent: Some("opencode".into()),
            resumed_session_id: Some("ses_1234567890abcdefghijklmnop".into()),
        };
        let ws = SavedWorkspace {
            active_tab: 0,
            tabs: vec![saved],
            archived: vec![],
            expanded_projects: vec![],
        };
        let json = serde_json::to_string(&ws).unwrap();
        let back: SavedWorkspace = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tabs[0].custom_title.as_deref(), Some("Mine"));
        assert_eq!(back.tabs[0].agent.as_deref(), Some("opencode"));
        assert_eq!(
            back.tabs[0].resumed_session_id.as_deref(),
            Some("ses_1234567890abcdefghijklmnop")
        );
        let cfg = crate::config::Config::default();
        let mut next = 1u64;
        let (tab, _) = restore_tab(&back.tabs[0], &[], &cfg, &mut next);
        assert_eq!(tab.custom_title.as_deref(), Some("Mine"));
        assert_eq!(tab.agent.as_deref(), Some("opencode"));
        assert_eq!(
            tab.resumed_session_id.as_deref(),
            Some("ses_1234567890abcdefghijklmnop")
        );
        assert_eq!(tab.bar_title(), "Mine");

        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value["tabs"][0].as_object_mut().unwrap().remove("custom_title");
        value["tabs"][0].as_object_mut().unwrap().remove("agent");
        value["tabs"][0].as_object_mut().unwrap().remove("resumed_session_id");
        let old: SavedWorkspace = serde_json::from_value(value).unwrap();
        assert!(old.tabs[0].custom_title.is_none());
        assert!(old.tabs[0].agent.is_none());
        assert!(old.tabs[0].resumed_session_id.is_none());
        let (tab, _) = restore_tab(&old.tabs[0], &[], &cfg, &mut next);
        assert!(tab.custom_title.is_none());
        assert!(tab.agent.is_none());
        assert!(tab.resumed_session_id.is_none());
        assert_eq!(tab.bar_title(), "auto");
    }

    #[test]
    fn old_sessions_json_loads_and_home_is_not_saved() {
        let old = r#"{
            "active_tab": 0,
            "tabs": [{
                "title": "PowerShell",
                "profile_id": "pwsh",
                "cwd": null,
                "layout": {"Leaf": {"id": 1, "profile_id": "pwsh", "cwd": null, "command": null}},
                "focused_pane": 1,
                "command": null,
                "session_name": "proj",
                "pinned": false
            }],
            "archived": []
        }"#;
        let saved: SavedWorkspace = serde_json::from_str(old).expect("old sessions.json");
        assert!(saved.expanded_projects.is_empty());
        assert_eq!(saved.tabs.len(), 1);
        let cfg = crate::config::Config::default();
        let mut next = 1u64;
        let (tab, _) = restore_tab(&saved.tabs[0], &[], &cfg, &mut next);
        assert_eq!(tab.session_name, "proj");
        assert!(tab.sessions.is_empty(), "loading does not start a console");
        let round = SavedWorkspace {
            active_tab: 0,
            tabs: vec![tab_to_saved(&tab)],
            archived: vec![],
            expanded_projects: vec![],
        };
        assert_eq!(round.tabs.len(), 1);
        let json = serde_json::to_string(&round).unwrap();
        assert!(!json.contains("Home"));
    }

    #[test]
    fn last_used_cwd_reads_active_tab_dir_and_skips_missing() {
        let dir = std::env::temp_dir().join(format!("ankar-last-cwd-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let make = |active: usize, cwd: Option<&Path>| {
            serde_json::to_string(&SavedWorkspace {
                active_tab: active,
                tabs: vec![SavedTab {
                    title: "pwsh".into(),
                    profile_id: "pwsh".into(),
                    cwd: cwd.map(Path::to_path_buf),
                    layout: SavedLayout::Leaf {
                        id: 1,
                        profile_id: "pwsh".into(),
                        cwd: cwd.map(Path::to_path_buf),
                        command: None,
                        program: None,
                        args: vec![],
                    },
                    focused_pane: 1,
                    command: None,
                    program: None,
                    args: vec![],
                    session_name: "s".into(),
                    pinned: false,
                    custom_title: None,
                    agent: None,
                    resumed_session_id: None,
                }],
                archived: vec![],
                expanded_projects: vec![],
            })
            .unwrap()
        };
        assert_eq!(last_used_cwd_from_json(&make(0, Some(&dir))), Some(dir.clone()));
        assert_eq!(last_used_cwd_from_json(&make(0, Some(&dir.join("missing")))), None);
        assert_eq!(last_used_cwd_from_json("not json"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    fn saved_leaves(node: &SavedLayout) -> Vec<SavedLayout> {
        match node {
            SavedLayout::Leaf { .. } => vec![node.clone()],
            SavedLayout::Split { first, second, .. } => {
                let mut out = saved_leaves(first);
                out.extend(saved_leaves(second));
                out
            }
        }
    }

    #[test]
    fn split_agent_tab_preserves_leaf_launch_and_focused_pane() {
        let mut ws = crate::layout::tests::bare(&[("agent", false)]);
        let tab = &mut ws.tabs[0];
        tab.program = Some("agy.cmd".into());
        tab.command = Some("agy.cmd".into());
        tab.layout = LayoutNode::Split {
            direction: SplitDir::Vertical,
            ratio: 0.5,
            first: Box::new(LayoutNode::Leaf(10)),
            second: Box::new(LayoutNode::Leaf(20)),
        };
        tab.focused_pane = 20;
        tab.pane_launch.insert(
            20,
            crate::layout::PaneLaunch {
                profile_id: "cmd".into(),
                ..Default::default()
            },
        );

        let saved = tab_to_saved(tab);
        let leaves = saved_leaves(&saved.layout);
        assert_eq!(leaves.len(), 2);
        match &leaves[0] {
            SavedLayout::Leaf { program, .. } => assert_eq!(program.as_deref(), Some("agy.cmd")),
            _ => panic!("expected leaf"),
        }
        match &leaves[1] {
            SavedLayout::Leaf { profile_id, program, .. } => {
                assert_eq!(profile_id, "cmd");
                assert!(program.is_none());
            }
            _ => panic!("expected leaf"),
        }

        let cfg = crate::config::Config::default();
        let mut next_id = 100;
        let (restored, _) = restore_tab(&saved, &[], &cfg, &mut next_id);
        let restored_leaves = crate::layout::collect_leaves(&restored.layout);
        assert_eq!(restored_leaves.len(), 2);
        assert_eq!(restored.focused_pane, restored_leaves[1]);
        assert_eq!(restored.pane_launch[&restored_leaves[1]].profile_id, "cmd");
    }

    #[test]
    fn restore_tab_upgrades_stale_agent_launcher_args_when_resumed_session_id_is_valid() {
        let uuid = "11111111-2222-3333-4444-555555555555";
        let saved = SavedTab {
            title: "Fix importer security".into(),
            profile_id: "command".into(),
            cwd: None,
            layout: SavedLayout::Split {
                direction: SplitDirSerde::Vertical,
                ratio: 0.5,
                first: Box::new(SavedLayout::Leaf {
                    id: 1,
                    profile_id: "command".into(),
                    cwd: None,
                    command: Some("pwsh.exe -NoLogo -Command & 'agy'".into()),
                    program: Some("pwsh.exe".into()),
                    args: vec!["-NoLogo".into(), "-Command".into(), "& 'agy'".into()],
                }),
                second: Box::new(SavedLayout::Leaf {
                    id: 2,
                    profile_id: "powershell".into(),
                    cwd: None,
                    command: None,
                    program: None,
                    args: vec![],
                }),
            },
            focused_pane: 1,
            command: Some("pwsh.exe -NoLogo -Command & 'agy'".into()),
            program: Some("pwsh.exe".into()),
            args: vec!["-NoLogo".into(), "-Command".into(), "& 'agy'".into()],
            session_name: "Fix importer security".into(),
            pinned: true,
            custom_title: None,
            agent: Some("Antigravity".into()),
            resumed_session_id: Some(uuid.into()),
        };

        let cfg = crate::config::Config::default();
        let mut next_id = 10;
        let (tab, panes) = restore_tab(&saved, &[], &cfg, &mut next_id);
        let want = vec![
            "-NoLogo".to_string(),
            "-Command".to_string(),
            format!("& 'agy' '--conversation' '{uuid}'"),
        ];
        assert_eq!(tab.args, want);
        assert_eq!(panes[0].args, want);
        assert_eq!(tab.pane_launch[&panes[0].pane_id].args, want);
        assert_ne!(panes[1].args, want, "split plain shell pane must not be rewritten");

        // Missing-tool (-NoExit) and tabs without a resumed_session_id stay untouched.
        let mut no_exit = saved.clone();
        no_exit.args = vec!["-NoLogo".into(), "-NoExit".into(), "-Command".into(), "Write-Host".into()];
        let (tab_ne, _) = restore_tab(&no_exit, &[], &cfg, &mut next_id);
        assert_eq!(tab_ne.args, no_exit.args);

        let mut fresh = saved;
        fresh.resumed_session_id = None;
        let (tab_fresh, panes_fresh) = restore_tab(&fresh, &[], &cfg, &mut next_id);
        assert_eq!(tab_fresh.args, vec!["-NoLogo", "-Command", "& 'agy'"]);
        assert_eq!(panes_fresh[0].args, vec!["-NoLogo", "-Command", "& 'agy'"]);
    }
}
