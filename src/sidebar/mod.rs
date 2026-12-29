use crate::config::Config;
use crate::dir_picker::{DirPicker, DirPickerChoice};
use crate::dotmatrix;
use crate::files::{FileTreeSpawn, FileViewer};
use crate::i18n::{self, t, Key};
use crate::launchers;
use crate::layout::{SessionStatus, Workspace};
use crate::logos::LogoAtlas;
use crate::persist::{self, ArchivedSession};
use crate::ui_theme::{self, Icon};
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Rect, RichText,
    Sense, Stroke, Ui, Vec2,
};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use crate::ui_theme::motion::{open_amount, seg_pos, thumb_rect};

mod rows;
use rows::*;
pub(crate) use rows::{open_session_menu, run_session_menu};

/// Stable focus id for the sidebar search field.
#[inline]
pub fn search_field_id() -> egui::Id {
    egui::Id::unique("ankar_sidebar_search")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SessionFilter {
    All,
    Waiting,
    Working,
    Idle,
}

/// What the sidebar column shows under its icon switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarView {
    Sessions,
    Files,
}

fn spawn_from_tree(ctx: &egui::Context, workspace: &mut Workspace, config: &Config, spawn: FileTreeSpawn) {
    match spawn {
        FileTreeSpawn::NewTerminal(cwd) => {
            let profile = workspace.runnable_profile(&config.default_shell);
            let _ = workspace.open_tab(ctx, &profile, Some(cwd));
        }
        FileTreeSpawn::Launcher { index, cwd } => {
            if let Some(launcher) = launchers::enabled_launchers(config).get(index).copied() {
                let _ = launchers::run_launcher(ctx, workspace, launcher, Some(cwd));
            }
        }
    }
}

fn strip_launchers(config: &Config) -> Vec<crate::config::Launcher> {
    if !config.show_launchers {
        return Vec::new();
    }
    launchers::enabled_launchers(config)
        .into_iter()
        .cloned()
        .collect()
}

/// Sessions | Files pill and the hide toggle.
const SWITCH_ROW_H: f32 = 34.0;
/// Dot pitch for the SESSIONS / FILES title. The row uses [`dotmatrix::measure`], not a guessed box.
const TITLE_DOT_PX: f32 = 16.0 / 7.0;
/// Space under the title before the switch.
const TITLE_GAP: f32 = 8.0;
/// `>_` / file glyph inside a switch segment.
const SWITCH_ICON_PX: f32 = 13.0;
const SWITCH_ICON_GAP: f32 = 5.0;
/// Cross-fade when the title word changes. Repaint only while this is running.
const TITLE_MORPH: Duration = Duration::from_millis(550);
const FILTER_TEXT_GAP: f32 = 6.0;
/// Inset of the shell controls from the flush column edge.
const SHELL_PAD: f32 = 10.0;
const NEW_H: f32 = 30.0;
/// Folder icon and small chevron on the New session pill.
const FOLDER_SEG: f32 = 56.0;
const ROW_H: f32 = 40.0;
/// Session and launcher logos, same size as the Home pills.
const LOGO_PX: f32 = 20.0;
/// Compact launcher pill: black fill, 1 px border, ~18 px logo, 13 px name.
const LAUNCHER_H: f32 = 30.0;
const LAUNCHER_LOGO: f32 = 18.0;
const LAUNCHER_TEXT: f32 = 13.0;
/// Archived footer stays this tall so the drawer toggle keeps its hit target.
const ARCHIVED_BAND: f32 = 46.0;
/// Half-width of the widest status mark (three working dots).
const STATUS_HALF: f32 = 6.0;
/// Half-width of a 14 px row-action glyph.
const ACTION_HALF: f32 = 7.0;
/// Status mark stays inside the sidebar card.
const STATUS_INSET: f32 = ui_theme::CHROME_INSET + STATUS_HALF;
/// Same gap between pin, archive, and the status mark.
const STATUS_GAP: f32 = 8.0;
/// Space under the Sessions/Files switch before the search row.
const TOP_GAP: f32 = 8.0;
const SEARCH_H: f32 = 30.0;
const BLOCK_GAP: f32 = 6.0;
const FILTER_H: f32 = 28.0;
/// One dim line when Archived is open and empty.
const ARCHIVED_EMPTY_H: f32 = 22.0;
/// Project group row (UI font, not dot-matrix).
const GROUP_H: f32 = 22.0;
const PROJECT_ROW_H: f32 = 28.0;
/// Nested session rows under an expanded project.
const PROJECT_TREE_INDENT: f32 = 16.0;
/// Gap between filter pills. [`fit_pills`] uses the same value.
const PILL_GAP: f32 = 6.0;
const SWITCH_H: f32 = 26.0;
const SEG_PAD_X: f32 = 12.0;
pub(crate) const TOGGLE_SIDE: f32 = 28.0;

/// Title-bar reopen control: only when the sidebar column is hidden.
pub fn show_reopen_sidebar_button(sidebar_show: bool) -> bool {
    !sidebar_show
}

/// One packed row of pill indices. `ellipsis` when that row's only pill is wider than the row.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub indices: Vec<usize>,
    pub ellipsis: bool,
}

/// Greedy left-to-right pack. A pill wider than `available` sits alone with [`Row::ellipsis`].
pub fn fit_pills(widths: &[f32], available: f32) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut current = Vec::new();
    let mut used = 0.0;
    for (i, &w) in widths.iter().enumerate() {
        let w = w.max(0.0);
        if available <= 0.0 || w > available {
            if !current.is_empty() {
                rows.push(Row {
                    indices: std::mem::take(&mut current),
                    ellipsis: false,
                });
                used = 0.0;
            }
            rows.push(Row {
                indices: vec![i],
                ellipsis: true,
            });
            continue;
        }
        let need = if current.is_empty() { w } else { used + PILL_GAP + w };
        if !current.is_empty() && need > available {
            rows.push(Row {
                indices: std::mem::take(&mut current),
                ellipsis: false,
            });
            used = 0.0;
        }
        let need = if current.is_empty() { w } else { used + PILL_GAP + w };
        current.push(i);
        used = need;
    }
    if !current.is_empty() {
        rows.push(Row {
            indices: current,
            ellipsis: false,
        });
    }
    rows
}

fn launcher_pill_width(text_w: f32) -> f32 {
    8.0 + LAUNCHER_LOGO + 6.0 + text_w + 10.0
}

/// Pill width: left pad, logo, gap, name, right pad.
fn launcher_pill_widths(ui: &Ui, names: &[String]) -> Vec<f32> {
    let font = FontId::new(LAUNCHER_TEXT, FontFamily::Proportional);
    names
        .iter()
        .map(|name| {
            let text = ui
                .painter()
                .layout_no_wrap(name.clone(), font.clone(), ui_theme::TEXT)
                .size()
                .x;
            launcher_pill_width(text)
        })
        .collect()
}

/// Height of the inline archived list. Zero while collapsed. Never taller than `room`.
fn archive_body_height(n: usize, open: bool, room: f32) -> f32 {
    if !open || room <= 1.0 {
        return 0.0;
    }
    let want = if n == 0 {
        ARCHIVED_EMPTY_H
    } else {
        n as f32 * ROW_H
    };
    want.min(room)
}

fn launcher_block_height(n_rows: usize) -> f32 {
    if n_rows == 0 {
        return 0.0;
    }
    let n = n_rows as f32;
    6.0 + n * LAUNCHER_H + (n - 1.0) * PILL_GAP + 6.0
}

/// Y of the session list when the filter bar occupies `filter_rows` (at least one).
fn title_row_h() -> f32 {
    let word_h = dotmatrix::measure("SESSIONS", TITLE_DOT_PX).y;
    SHELL_PAD + word_h + TITLE_GAP
}

fn sessions_list_top(filter_rows: usize) -> f32 {
    let n = filter_rows.max(1) as f32;
    let filters = n * FILTER_H + (n - 1.0) * PILL_GAP;
    title_row_h() + SWITCH_ROW_H + TOP_GAP + NEW_H + BLOCK_GAP + SEARCH_H + BLOCK_GAP + filters + BLOCK_GAP
}

/// "Sessions" / "Files" — the chord stays on the tooltip.
fn view_caption(lang: crate::i18n::Language, files: bool) -> String {
    let key = if files { Key::FilesChord } else { Key::Sessions };
    let full = t(lang, key);
    full.split('(').next().unwrap_or(full).trim().to_string()
}

fn view_title(lang: crate::i18n::Language, view: SidebarView) -> String {
    view_caption(lang, view == SidebarView::Files).to_uppercase()
}

/// Dot-matrix title morph. Repaints only while animating.
fn paint_view_title(ui: &Ui, sidebar: &mut SidebarState, lang: crate::i18n::Language, rect: Rect) {
    let pos = egui::pos2(rect.left() + SHELL_PAD, rect.top() + SHELL_PAD);
    let morph_t = |at: Option<Instant>| {
        at.map_or(1.0, |s| (s.elapsed().as_secs_f32() / TITLE_MORPH.as_secs_f32()).min(1.0))
    };
    if ui_theme::motion::reduced_motion() {
        sidebar.set_view_silent(sidebar.view);
    } else if sidebar.view != sidebar.title_to {
        let t = morph_t(sidebar.title_fade_at);
        let (from, to, t) = dotmatrix::retarget(sidebar.title_from, sidebar.title_to, t, sidebar.view);
        let now = Instant::now();
        sidebar.title_from = from;
        sidebar.title_to = to;
        sidebar.title_fade_at = Some(now.checked_sub(TITLE_MORPH.mul_f32(t)).unwrap_or(now));
    }
    let painter = ui.painter();
    let to_word = view_title(lang, sidebar.view);
    if sidebar.title_fade_at.is_some() {
        let t = morph_t(sidebar.title_fade_at);
        if t < 1.0 {
            let from_word = view_title(lang, sidebar.title_from);
            dotmatrix::paint_morph(
                painter,
                (pos, &from_word),
                (pos, &to_word),
                TITLE_DOT_PX,
                ui_theme::TEXT,
                t,
            );
            ui.ctx().request_repaint();
            return;
        }
        sidebar.title_from = sidebar.view;
        sidebar.title_fade_at = None;
    }
    dotmatrix::paint(painter, pos, &to_word, TITLE_DOT_PX, ui_theme::TEXT);
}

struct TopSlots {
    sessions: Rect,
    files: Rect,
    toggle: Rect,
}

/// Segmented switch on the left, hide toggle on the right. Segments shrink to the gap.
fn top_slots(row: Rect, sessions_w: f32, files_w: f32) -> TopSlots {
    let toggle = Rect::from_center_size(
        egui::pos2(row.right() - SHELL_PAD - TOGGLE_SIDE * 0.5, row.center().y),
        Vec2::splat(TOGGLE_SIDE),
    );
    let max_right = (toggle.left() - 8.0).max(row.left() + SHELL_PAD);
    let adorn = SWITCH_ICON_PX + SWITCH_ICON_GAP;
    let natural_s = sessions_w + adorn + SEG_PAD_X * 2.0;
    let natural_f = files_w + adorn + SEG_PAD_X * 2.0;
    let avail = (max_right - (row.left() + SHELL_PAD)).max(0.0);
    let scale = if natural_s + natural_f > avail && natural_s + natural_f > 0.0 {
        avail / (natural_s + natural_f)
    } else {
        1.0
    };
    let y = row.center().y - SWITCH_H * 0.5;
    let sessions = Rect::from_min_size(
        egui::pos2(row.left() + SHELL_PAD, y),
        Vec2::new(natural_s * scale, SWITCH_H),
    );
    let files = Rect::from_min_size(egui::pos2(sessions.right(), y), Vec2::new(natural_f * scale, SWITCH_H));
    TopSlots { sessions, files, toggle }
}

fn new_session_parts(bar: Rect) -> (Rect, Rect, Rect) {
    let right = (bar.right() - SHELL_PAD).max(bar.left() + SHELL_PAD);
    let pill = Rect::from_min_max(egui::pos2(bar.left() + SHELL_PAD, bar.top()), egui::pos2(right, bar.bottom()));
    let seg_w = FOLDER_SEG.min((pill.width() * 0.4).max(0.0));
    let seg = Rect::from_min_max(
        egui::pos2((pill.right() - seg_w).max(pill.left()), pill.top()),
        pill.right_bottom(),
    );
    let main = Rect::from_min_max(pill.left_top(), egui::pos2(seg.left(), pill.bottom()));
    (pill, main, seg)
}

/// Vertical centres and x anchors inside a session row.
struct RowLayout {
    icon_y: f32,
    title_y: f32,
    sub_y: f32,
    time_right: f32,
    status_center: egui::Pos2,
    archive_x: f32,
    pin_x: f32,
}

/// Pin, archive, and the status mark share one vertical centre and the same gap.
fn row_layout(row: Rect) -> RowLayout {
    let mid = row.center().y;
    let status_center = egui::pos2(row.right() - STATUS_INSET, mid);
    let archive_x = status_center.x - STATUS_HALF - STATUS_GAP - ACTION_HALF;
    let pin_x = archive_x - ACTION_HALF - STATUS_GAP - ACTION_HALF;
    RowLayout {
        icon_y: mid,
        title_y: mid - 8.33,
        sub_y: mid + 8.33,
        time_right: status_center.x - STATUS_HALF - STATUS_GAP,
        status_center,
        archive_x,
        pin_x,
    }
}
/// `open_t` 0 points right, 1 points down.
fn paint_chevron(painter: &egui::Painter, center: egui::Pos2, open_t: f32, color: Color32) {
    let a = open_t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    let (s, c) = a.sin_cos();
    let rot = |x: f32, y: f32| egui::pos2(center.x + x * c - y * s, center.y + x * s + y * c);
    let stroke = Stroke::new(1.4, color);
    let p0 = rot(-3.2, -3.6);
    let p1 = rot(2.4, 0.0);
    let p2 = rot(-3.2, 3.6);
    painter.line_segment([p0, p1], stroke);
    painter.line_segment([p1, p2], stroke);
}

/// Hide control: black circle, 1 px border, muted panel icon. Same hit size as before.
pub fn sidebar_toggle(
    ui: &mut Ui,
    rect: Rect,
    open: bool,
    lang: crate::i18n::Language,
    id_salt: &str,
) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with(id_salt), Sense::click());
    let fade = ui_theme::hover_fade(ui.ctx(), resp.id, resp.hovered());
    let fill = ui_theme::mix_color(ui_theme::BG, ui_theme::SURFACE_2, fade);
    let radius = rect.width().min(rect.height()) * 0.5 - 0.5;
    ui.painter().circle_filled(rect.center(), radius, fill);
    ui.painter()
        .circle_stroke(rect.center(), radius, Stroke::new(1.0, ui_theme::BORDER));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        Icon::PanelLeft.codepoint().to_string(),
        FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
        ui_theme::TEXT_MUTED,
    );
    let tip = if open {
        t(lang, Key::HideSidebarChord)
    } else {
        t(lang, Key::ShowSidebarChord)
    };
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    resp.on_hover_text(tip)
}

pub struct SidebarState {
    pub archived: Vec<ArchivedSession>,
    pub show: bool,
    pub view: SidebarView,
    pub search: String,
    pub filter: SessionFilter,
    pub show_archived: bool,
    pub search_focus: bool,
    pub rename_idx: Option<usize>,
    pub rename_buf: String,
    /// Focus the rename field only on its first frame, so clicks elsewhere can take the keyboard.
    rename_just_started: bool,
    /// Set by the rename field when it loses focus: `true` commits, `false` (Esc) cancels.
    rename_finished: Option<bool>,
    pub confirm_delete: Option<usize>,
    /// Relative times (`2m`) share one clock and only move forward once a second.
    last_relative_tick: Instant,
    cached_now: Instant,
    /// Youngest age label painted last frame; picks the next repaint tick.
    min_age: Option<Duration>,
    pub new_session_picker: DirPicker,
    /// Dev screenshot: force the active session row context menu open.
    pub shot_force_session_menu: bool,
    /// `project_group_key` values with an expanded tree body.
    pub expanded_projects: Vec<String>,
    /// Dev screenshot: paint hover chrome on the first project row.
    pub shot_hover_project_row: bool,
    /// Title morph `title_from` -> `title_to`; equal (and no start time) once settled.
    title_from: SidebarView,
    title_to: SidebarView,
    title_fade_at: Option<Instant>,
    /// Saved agent sessions loaded lazily on worker thread when "Previous" opens.
    pub history: crate::agent_history::AgentHistoryLoader,
    /// Project `group_key` values whose "Previous" section is expanded (not saved to disk).
    pub history_open: HashSet<String>,
    /// Project `group_key` values showing every saved session ("View all", not saved).
    pub history_all: HashSet<String>,
    /// Dev screenshot mode: never poll real agent stores.
    pub history_demo: bool,
}

impl Default for SidebarState {
    fn default() -> Self {
        Self {
            archived: Vec::new(),
            show: true,
            view: SidebarView::Sessions,
            search: String::new(),
            filter: SessionFilter::All,
            show_archived: false,
            search_focus: false,
            rename_idx: None,
            rename_buf: String::new(),
            rename_just_started: false,
            rename_finished: None,
            confirm_delete: None,
            last_relative_tick: Instant::now(),
            cached_now: Instant::now(),
            min_age: None,
            new_session_picker: DirPicker::default(),
            shot_force_session_menu: false,
            expanded_projects: Vec::new(),
            shot_hover_project_row: false,
            title_from: SidebarView::Sessions,
            title_to: SidebarView::Sessions,
            title_fade_at: None,
            history: crate::agent_history::AgentHistoryLoader::default(),
            history_open: HashSet::new(),
            history_all: HashSet::new(),
            history_demo: false,
        }
    }
}

impl SidebarState {
    /// Set the column view without playing the title morph (screenshot bootstrap).
    pub fn set_view_silent(&mut self, view: SidebarView) {
        self.view = view;
        self.title_from = view;
        self.title_to = view;
        self.title_fade_at = None;
    }

    /// Same instant for every row in a frame; advances at most once a second.
    fn now(&mut self) -> Instant {
        if self.last_relative_tick.elapsed() >= Duration::from_secs(1) {
            self.cached_now = Instant::now();
            self.last_relative_tick = self.cached_now;
        }
        self.cached_now
    }
}

pub fn collapsed_project_groups(workspace: &Workspace, expanded_projects: &[String]) -> Vec<String> {
    let mut groups: BTreeMap<String, String> = BTreeMap::new();
    for tab in &workspace.tabs {
        let label = project_group_key(&tab.project_key);
        if expanded_projects.iter().any(|g| same_project_group(g, &label)) {
            continue;
        }
        let id = project_group_id(&label);
        groups.entry(id).or_insert(label);
    }
    groups.into_values().collect()
}

pub use rows::archive_tab_by_id;

pub fn draw(
    ui: &mut Ui,
    workspace: &mut Workspace,
    config: &mut Config,
    sidebar: &mut SidebarState,
    files: &mut FileViewer,
    logos: &mut LogoAtlas,
    allow_config_save: bool,
) -> Option<crate::close_confirm::CloseTarget> {
    let sidebar_rect = ui.max_rect();
    if !sidebar.history_demo {
        sidebar.history.poll();
    }
    let now_ms = jiff::Timestamp::now().as_millisecond();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let painter = ui.painter().clone();
    // Flush column: no card gutter. The 1 px line is the edge against the pane.
    let panel = sidebar_rect;
    painter.rect_filled(panel, CornerRadius::ZERO, ui_theme::SIDEBAR_BG);
    painter.vline(
        panel.right() - 0.5,
        panel.y_range(),
        Stroke::new(1.0, ui_theme::BORDER),
    );
    let divider_archived_y = sidebar_rect.bottom() - ARCHIVED_BAND;
    let strip = strip_launchers(config);
    let launcher_names: Vec<String> = strip.iter().map(|l| l.name.clone()).collect();
    let launcher_avail = (sidebar_rect.width() - SHELL_PAD * 2.0).max(0.0);
    let launcher_widths = launcher_pill_widths(ui, &launcher_names);
    let launcher_rows = if launcher_names.is_empty() {
        Vec::new()
    } else {
        fit_pills(&launcher_widths, launcher_avail)
    };
    let divider_launcher_y = divider_archived_y - launcher_block_height(launcher_rows.len());
    // Archived expands inline above the launchers. Filters are one row, so the list top is known.
    let list_top_y = sidebar_rect.top() + sessions_list_top(1);
    let archive_room = (divider_launcher_y - list_top_y).max(0.0);
    let archived_open = open_amount(ui, ui.scope_id().with("archived_body"), sidebar.show_archived);
    let archive_body_h =
        archive_body_height(sidebar.archived.len(), true, archive_room) * archived_open;
    let archive_top = divider_launcher_y - archive_body_h;
    let mut activate = None;
    let mut archive_idx = None;
    let mut close_idx = None;
    let mut toggle_pin_session = None;
    let mut new_session = false;
    let mut toggle_session_folder_picker = false;
    let mut restore = None;
    let mut forget = None;
    let mut start_rename: Option<usize> = None;
    let mut new_terminal_in_project: Option<PathBuf> = None;
    let mut resume_session: Option<crate::agent_history::AgentSession> = None;

    let (title_rect, _) =
        ui.allocate_exact_size(Vec2::new(sidebar_rect.width(), title_row_h()), Sense::hover());
    paint_view_title(ui, sidebar, config.language, title_rect);

    // Sessions | Files pill on the left, hide toggle on the right (also closes Files).
    let (row, _) = ui.allocate_exact_size(Vec2::new(sidebar_rect.width(), SWITCH_ROW_H), Sense::hover());
    let sessions_name = view_caption(config.language, false);
    let files_name = view_caption(config.language, true);
    let switch_font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let text_w = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), switch_font.clone(), ui_theme::TEXT)
            .size()
            .x
    };
    let slots = top_slots(row, text_w(&sessions_name), text_w(&files_name));
    let track = Rect::from_min_max(slots.sessions.min, slots.files.max);
    if track.width() > 1.0 && track.height() > 1.0 {
        painter.rect(
            track,
            CornerRadius::same(ui_theme::RADIUS_PILL),
            Color32::TRANSPARENT,
            Stroke::new(1.0, ui_theme::BORDER),
            egui::StrokeKind::Inside,
        );
    }
    let seg_rects = [slots.sessions, slots.files];
    let selected = usize::from(sidebar.view == SidebarView::Files);
    for (i, seg) in seg_rects.iter().enumerate() {
        let fade = ui_theme::hover_fade(
            ui.ctx(),
            ui.scope_id().with(("view_hover", i)),
            ui.rect_contains_pointer(*seg) && i != selected,
        );
        if fade > 0.01 {
            painter.rect_filled(
                seg.shrink(1.0),
                CornerRadius::same(ui_theme::RADIUS_PILL),
                ui_theme::ROW_HOVER.gamma_multiply(fade),
            );
        }
    }
    if seg_rects[0].width() > 1.0 {
        painter.rect_filled(
            thumb_rect(&seg_rects, seg_pos(ui, ui.scope_id().with("view_slide"), selected)),
            CornerRadius::same(ui_theme::RADIUS_PILL),
            ui_theme::SEGMENT_ACTIVE,
        );
    }
    let views = [
        (SidebarView::Sessions, slots.sessions, sessions_name, t(config.language, Key::Sessions)),
        (SidebarView::Files, slots.files, files_name, t(config.language, Key::FilesChord)),
    ];
    for (i, (view, seg, name, tip)) in views.into_iter().enumerate() {
        let resp = ui
            .interact(seg, ui.scope_id().with(("view", i)), Sense::click())
            .on_hover_text(tip);
        let on = sidebar.view == view;
        let color = if on { ui_theme::TEXT } else { ui_theme::TEXT_MUTED };
        let icon = match view {
            SidebarView::Sessions => Icon::Terminal,
            SidebarView::Files => Icon::File,
        };
        let y = seg.center().y;
        let mut text_left = seg.left() + 4.0;
        if seg.width() >= SWITCH_ICON_PX + 18.0 {
            let icon_font = FontId::new(SWITCH_ICON_PX, FontFamily::Name(ui_theme::FONT_ICONS.into()));
            let icon_galley = painter.layout_no_wrap(icon.codepoint().to_string(), icon_font, color);
            let nudge = switch_icon_nudge(icon);
            paint_ink(
                &painter,
                egui::pos2(seg.left() + SEG_PAD_X + SWITCH_ICON_PX * 0.5 + nudge.x, y + nudge.y),
                icon_galley,
                color,
                true,
            );
            text_left = seg.left() + SEG_PAD_X + SWITCH_ICON_PX + SWITCH_ICON_GAP;
        }
        let text_right = seg.right() - 6.0;
        let shown = ellipsize(ui, &name, switch_font.clone(), (text_right - text_left).max(0.0));
        if text_right > text_left {
            let text_galley = painter.layout_no_wrap(shown, switch_font.clone(), color);
            paint_ink(&painter, egui::pos2(text_left, y), text_galley, color, false);
        }
        ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
        if resp.clicked() {
            sidebar.view = view;
        }
    }
    if sidebar_toggle(ui, slots.toggle, sidebar.show, config.language, "sidebar_toggle").clicked() {
        sidebar.show = false;
    }

    if sidebar.view == SidebarView::Files {
        let area = Rect::from_min_max(
            egui::pos2(row.left() + 10.0, row.bottom() + 4.0),
            egui::pos2(sidebar_rect.right() - 8.0, sidebar_rect.bottom() - 8.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        child.set_clip_rect(area);
        child.spacing_mut().item_spacing = ui.ctx().global_style().spacing.item_spacing;
        let launcher_names: Vec<&str> = launchers::enabled_launchers(config)
            .into_iter()
            .map(|l| l.name.as_str())
            .collect();
        if let Some(spawn) = files.draw(&mut child, &launcher_names, config.language) {
            spawn_from_tree(ui.ctx(), workspace, config, spawn);
        }
        return None;
    }
    // Ages in the subtitles (`2m`) tick only while focused. Glyphs themselves stay still.
    if let Some(after) = age_repaint_after(sidebar.min_age).filter(|_| ui.input(|i| i.focused)) {
        ui.ctx().request_repaint_after(after);
    }
    sidebar.min_age = None;
    let now = sidebar.now();
    ui.add_space(TOP_GAP);
    let (folder_rect, open_session, open_picker) = draw_new_session(ui, config.language);
    if open_session {
        new_session = true;
    }
    if open_picker {
        toggle_session_folder_picker = true;
    }

    ui.add_space(BLOCK_GAP);
    let row = ui.available_rect_before_wrap();
    let (search_row, _) = ui.allocate_exact_size(Vec2::new(row.width(), SEARCH_H), Sense::hover());
    let search_right = (search_row.right() - SHELL_PAD).max(search_row.left() + SHELL_PAD);
    let search_rect = Rect::from_min_max(
        egui::pos2(search_row.left() + SHELL_PAD, search_row.top()),
        egui::pos2(search_right, search_row.bottom()),
    );
    painter.hline(
        search_rect.x_range(),
        search_rect.bottom() - 0.5,
        Stroke::new(1.0, ui_theme::INPUT_BORDER),
    );
    let icon_room = search_rect.width() >= 36.0;
    if icon_room {
        painter.text(
            egui::pos2(search_rect.left() + 10.0, search_rect.center().y),
            Align2::LEFT_CENTER,
            Icon::Search.codepoint().to_string(),
            FontId::new(12.5, FontFamily::Name(ui_theme::FONT_ICONS.into())),
            ui_theme::TEXT_MUTED,
        );
    }

    let search_id = search_field_id();
    let edit_left = if icon_room {
        search_rect.left() + 28.0
    } else {
        search_rect.left() + 6.0
    };
    let edit_right = (search_rect.right() - 6.0).max(edit_left);
    let edit_rect = Rect::from_min_max(
        egui::pos2(edit_left, search_rect.top()),
        egui::pos2(edit_right, search_rect.bottom()),
    );
    let mut edit_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("sidebar_search_edit")
            .max_rect(edit_rect)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    let edit = egui::TextEdit::singleline(&mut sidebar.search)
        .id(search_id)
        .frame(Frame::NONE)
        .margin(Margin::ZERO)
        .align(Align2::LEFT_CENTER)
        .desired_width(edit_rect.width())
        .hint_text(
            RichText::new(t(config.language, Key::SearchAgents))
                .size(ui_theme::SIZE_UI)
                .color(ui_theme::TEXT_MUTED),
        )
        .font(FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional))
        .text_color(ui_theme::TEXT);
    let resp = edit_ui.add(edit);
    if sidebar.search_focus {
        resp.request_focus();
        sidebar.search_focus = false;
    }
    if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        sidebar.search.clear();
        resp.surrender_focus();
    }
    let pointer = ui.input(|i| i.pointer.interact_pos().unwrap_or_default());
    if search_rect.contains(pointer)
        && ui.input(|i| i.pointer.primary_clicked())
        && !resp.has_focus()
    {
        resp.request_focus();
    }
    let show_chord = resp.hovered() || resp.has_focus();
    resp.on_hover_text(format!("{} (Ctrl+Shift+L)", t(config.language, Key::FocusSessionSearch)));
    if show_chord {
        let chord_font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
        let shown_src = if sidebar.search.is_empty() {
            t(config.language, Key::SearchAgents)
        } else {
            sidebar.search.as_str()
        };
        let text_w = painter
            .layout_no_wrap(
                shown_src.to_owned(),
                FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional),
                ui_theme::TEXT,
            )
            .size()
            .x;
        let text_end = edit_left + text_w;
        let mut chord = "Ctrl+Shift+L".to_string();
        let mut chord_w = painter
            .layout_no_wrap(chord.clone(), chord_font.clone(), ui_theme::TEXT_FAINT)
            .size()
            .x;
        let right = search_rect.right() - 6.0;
        if right - chord_w < text_end + 8.0 {
            chord = "⇧^L".into();
            chord_w = painter
                .layout_no_wrap(chord.clone(), chord_font.clone(), ui_theme::TEXT_FAINT)
                .size()
                .x;
        }
        if right - chord_w >= text_end + 6.0 {
            painter.text(
                egui::pos2(right, search_rect.center().y),
                Align2::RIGHT_CENTER,
                chord,
                chord_font,
                ui_theme::TEXT_FAINT,
            );
        }
    }

    ui.add_space(BLOCK_GAP);

    // Counts for filters
    let n_all = workspace.tabs.len();
    let n_waiting = workspace
        .tabs
        .iter()
        .filter(|t| t.status == SessionStatus::Waiting)
        .count();
    let n_working = workspace
        .tabs
        .iter()
        .filter(|t| t.status == SessionStatus::Active)
        .count();
    let n_idle = workspace
        .tabs
        .iter()
        .filter(|t| t.status == SessionStatus::Idle)
        .count();
    let waiting_needs_you = workspace.tabs.iter().any(|t| t.needs_you_now());

    let filter_rows = draw_filter_bar(
        ui,
        &mut sidebar.filter,
        n_all,
        (n_waiting, waiting_needs_you),
        n_working,
        n_idle,
        config.language,
    );
    ui.add_space(BLOCK_GAP);
    let list_top = sidebar_rect.top() + sessions_list_top(filter_rows);
    let scroll_h = (archive_top - list_top).max(0.0);

    // Collect filtered indices
    let q = sidebar.search.to_lowercase();
    let filter = sidebar.filter;
    let mut group_indices: Vec<usize> = Vec::new();
    for (i, tab) in workspace.tabs.iter().enumerate() {
        if !matches_filter(tab.status, filter) {
            continue;
        }
        if !q.is_empty() {
            let hay = format!(
                "{} {} {} {}",
                tab.shown_name(),
                tab.title,
                tab.command.as_deref().unwrap_or(""),
                tab.project_key
            )
            .to_lowercase();
            if !hay.contains(&q) {
                continue;
            }
        }
        group_indices.push(i);
    }
    let flat = !config.group_sessions_by_project;
    let groups = group_project_tabs(&workspace.tabs, group_indices.iter().copied());

    let list_rect = Rect::from_min_max(
        egui::pos2(sidebar_rect.left(), list_top),
        egui::pos2(sidebar_rect.right(), archive_top),
    );
    if sidebar.show_archived
        && ui
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        sidebar.show_archived = false;
    }

    let _ = ui.allocate_exact_size(Vec2::new(list_rect.width(), scroll_h), Sense::hover());
    // Sessions stop where the inline archived rows begin.
    ui.scope_builder(egui::UiBuilder::new().max_rect(list_rect), |ui| {
        ui.set_clip_rect(list_rect);
        egui::ScrollArea::vertical()
            .id_salt("sidebar_sessions")
            .max_height(list_rect.height())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if flat {
                    group_indices.sort_by_key(|i| !workspace.tabs[*i].pinned);
                    for i in &group_indices {
                        let force_menu = sidebar.shot_force_session_menu && *i == workspace.active_tab;
                        draw_session_row(
                            ui,
                            workspace,
                            config,
                            sidebar,
                            logos,
                            now,
                            *i,
                            &mut activate,
                            &mut archive_idx,
                            &mut close_idx,
                            &mut toggle_pin_session,
                            &mut start_rename,
                            force_menu,
                            0.0,
                            false,
                        );
                    }
                    return;
                }

                let mut keys: Vec<String> = groups.keys().cloned().collect();
                keys.sort_by(|a, b| {
                    let ap = config.pinned_projects.iter().any(|p| same_project_group(p, a));
                    let bp = config.pinned_projects.iter().any(|p| same_project_group(p, b));
                    match (ap, bp) {
                        (true, false) => std::cmp::Ordering::Less,
                        (false, true) => std::cmp::Ordering::Greater,
                        _ => a.cmp(b),
                    }
                });

                if !keys.is_empty() {
                    let mut add_folder = false;
                    draw_projects_section_header(ui, config.language, &mut add_folder);
                    if add_folder {
                        toggle_session_folder_picker = true;
                    }
                }
                for (proj_i, key) in keys.iter().enumerate() {
                    let (display, indices) = groups
                        .get(key)
                        .cloned()
                        .unwrap_or_else(|| (key.clone(), Vec::new()));
                    let expanded = sidebar
                        .expanded_projects
                        .iter()
                        .any(|g| same_project_group(g, key));
                    let open_id = ui.scope_id().with(("group_open", key));
                    let mut openness = if flat {
                        1.0
                    } else {
                        open_amount(ui, open_id, expanded)
                    };
                    if !flat {
                        let key_toggle = display.clone();
                        let mut toggled = false;
                        let mut spawn_here = false;
                        let force_hover =
                            sidebar.shot_hover_project_row && proj_i == 0 && keys.first() == Some(key);
                        draw_project_row(
                            ui,
                            config.language,
                            &display,
                            expanded,
                            openness,
                            force_hover,
                            &mut toggled,
                            &mut spawn_here,
                        );
                        if spawn_here {
                            if let Some(cwd) = project_cwd(workspace, &indices) {
                                new_terminal_in_project = Some(cwd);
                            }
                        }
                        if toggled {
                            set_project_expanded(sidebar, workspace, &key_toggle, !expanded);
                            ui.ctx().request_repaint();
                            openness = open_amount(
                                ui,
                                open_id,
                                sidebar
                                    .expanded_projects
                                    .iter()
                                    .any(|g| same_project_group(g, key)),
                            );
                        }
                    }
                    let mut ordered = indices;
                    ordered.sort_by_key(|i| !workspace.tabs[*i].pinned);
                    let hist_open = !flat && sidebar.history_open.contains(key);
                    let hist_all = !flat && sidebar.history_all.contains(key);
                    let hist_loading = sidebar.history.is_loading();
                    let hist_loaded = sidebar.history.has_loaded();
                    let (hist_rows, hist_has_more): (Vec<crate::agent_history::AgentSession>, bool) =
                        if hist_open {
                            let (rows, more) = visible_history_for_group(
                                sidebar.history.sessions(),
                                workspace,
                                key,
                                hist_all,
                            );
                            (rows.into_iter().cloned().collect(), more)
                        } else {
                            (Vec::new(), false)
                        };
                    let hist_extra_rows = if flat {
                        0
                    } else if !hist_open {
                        1
                    } else if hist_rows.is_empty() {
                        2
                    } else {
                        1 + hist_rows.len() + usize::from(hist_has_more)
                    };
                    let mut toggle_hist = false;
                    let mut toggle_hist_all = false;
                    let mut paint_rows = |ui: &mut Ui| {
                        for i in &ordered {
                            let force_menu = sidebar.shot_force_session_menu && *i == workspace.active_tab;
                            draw_session_row(
                                ui,
                                workspace,
                                config,
                                sidebar,
                                logos,
                                now,
                                *i,
                                &mut activate,
                                &mut archive_idx,
                                &mut close_idx,
                                &mut toggle_pin_session,
                                &mut start_rename,
                                force_menu,
                                if flat { 0.0 } else { PROJECT_TREE_INDENT },
                                !flat,
                            );
                        }
                        if !flat {
                            if draw_history_header_row(
                                ui,
                                config.language,
                                hist_open,
                                PROJECT_TREE_INDENT,
                            ) {
                                toggle_hist = true;
                            }
                            if hist_open {
                                if hist_loading && hist_rows.is_empty() {
                                    draw_history_status_row(
                                        ui,
                                        t(config.language, Key::LoadingEllipsis),
                                        PROJECT_TREE_INDENT,
                                    );
                                } else if hist_rows.is_empty() && hist_loaded {
                                    draw_history_status_row(
                                        ui,
                                        t(config.language, Key::NoPreviousSessions),
                                        PROJECT_TREE_INDENT,
                                    );
                                } else {
                                    for s in &hist_rows {
                                        if draw_history_session_row(
                                            ui,
                                            config,
                                            logos,
                                            s,
                                            now_ms,
                                            PROJECT_TREE_INDENT,
                                        ) && !sidebar.history_demo
                                        {
                                            resume_session = Some(s.clone());
                                        }
                                    }
                                    if hist_has_more {
                                        let label = t(
                                            config.language,
                                            if hist_all { Key::ViewLess } else { Key::ViewAll },
                                        );
                                        if draw_history_toggle_row(ui, label, PROJECT_TREE_INDENT) {
                                            toggle_hist_all = true;
                                        }
                                    }
                                }
                            }
                        }
                    };
                    let show = if flat { 1.0 } else { openness };
                    if show >= 0.999 {
                        paint_rows(ui);
                    } else if show > 0.001 && (!ordered.is_empty() || hist_extra_rows > 0) {
                        let h = ((ordered.len() + hist_extra_rows) as f32 * ROW_H * show).max(1.0);
                        egui::ScrollArea::vertical()
                            .id_salt(("group_body", key))
                            .max_height(h)
                            .auto_shrink([false, true])
                            .scroll_source(egui::containers::scroll_area::ScrollSource::NONE)
                            .scroll_bar_visibility(
                                egui::containers::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .animated(false)
                            .show(ui, paint_rows);
                    }
                    if toggle_hist {
                        if hist_open {
                            sidebar.history_open.remove(key);
                            sidebar.history_all.remove(key);
                        } else {
                            sidebar.history_open.insert(key.clone());
                            if !sidebar.history_demo {
                                sidebar.history.request(ui.ctx());
                            }
                        }
                    }
                    if toggle_hist_all {
                        if hist_all {
                            sidebar.history_all.remove(key);
                        } else {
                            sidebar.history_all.insert(key.clone());
                        }
                    }
                }
            });
    });

    if archive_body_h > 0.0 {
        let archive_rect = Rect::from_min_max(
            egui::pos2(sidebar_rect.left(), archive_top),
            egui::pos2(sidebar_rect.right(), divider_launcher_y),
        );
        draw_archived_inline(
            ui,
            archive_rect,
            sidebar,
            config,
            logos,
            &mut restore,
            &mut forget,
        );
    }

    let launcher_rect = Rect::from_min_max(
        egui::pos2(sidebar_rect.left(), divider_launcher_y + 1.0),
        egui::pos2(sidebar_rect.right(), divider_archived_y - 1.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(launcher_rect), |ui| {
        ui.set_clip_rect(launcher_rect.intersect(panel));
        ui.set_width(ui.available_width());
        let cwd = workspace.active_tab().and_then(|t| t.cwd.clone());
        if strip.is_empty() {
            return;
        }
        let top = launcher_rect.top() + 6.0;
        let left = launcher_rect.left() + SHELL_PAD;
        for (r_i, packed) in launcher_rows.iter().enumerate() {
            let mut x = left;
            let y = top + r_i as f32 * (LAUNCHER_H + PILL_GAP);
            for &idx in &packed.indices {
                let Some(launcher) = strip.get(idx) else {
                    continue;
                };
                let natural = launcher_widths.get(idx).copied().unwrap_or(0.0);
                let w = if packed.ellipsis {
                    launcher_avail
                } else {
                    natural.min(launcher_avail)
                };
                let btn_rect = Rect::from_min_size(egui::pos2(x, y), Vec2::new(w.max(1.0), LAUNCHER_H));
                let installed = logos.is_installed(&launcher.command);
                let resp = ui
                    .interact(btn_rect, ui.scope_id().with(&launcher.name), Sense::click())
                    .on_hover_text(logos.launcher_tooltip(
                        &launcher.name,
                        &launcher.command,
                        &launcher.args,
                    ));
                ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
                let inner = (w - (8.0 + LAUNCHER_LOGO + 6.0 + 10.0)).max(0.0);
                let label = if packed.ellipsis {
                    ellipsize(
                        ui,
                        &launcher.name,
                        FontId::new(LAUNCHER_TEXT, FontFamily::Proportional),
                        inner,
                    )
                } else {
                    launcher.name.clone()
                };
                paint_launcher_pill(ui, logos, btn_rect, launcher, installed, resp.hovered(), &label);
                if resp.clicked() {
                if installed || logos.recheck(&launcher.command) {
                    let _ = launchers::run_launcher(ui.ctx(), workspace, launcher, cwd.clone());
                } else {
                    let ps = crate::shell::ShellProfile::powershell();
                    let cmd_line = if launcher.args.is_empty() {
                        launcher.command.clone()
                    } else {
                        format!("{} {}", launcher.command, launcher.args.join(" "))
                    };
                    let cmd_quoted = crate::shell::ShellKind::quote_powershell_literal(&cmd_line);
                    let script = format!(
                        "Write-Host '{name} is not installed.' -ForegroundColor Yellow; Write-Host ('Command: ' + {cmd_quoted}) -ForegroundColor Cyan",
                        name = launcher.name.replace('\'', "''"),
                    );
                    let args = vec!["-NoLogo".into(), "-NoExit".into(), "-Command".into(), script];
                    let _ = workspace.open_command_tab(
                        ui.ctx(),
                        &i18n::fill(config.language, Key::MissingName, "{name}", &launcher.name),
                        &ps.program,
                        &args,
                        cwd.clone(),
                    );
                }
            }
                x += w + PILL_GAP;
            }
        }
    });

    let archived_rect = Rect::from_min_max(
        egui::pos2(sidebar_rect.left(), divider_archived_y + 1.0),
        egui::pos2(sidebar_rect.right(), sidebar_rect.bottom()),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(archived_rect), |ui| {
        ui.set_width(ui.available_width());
        let arch_count = sidebar.archived.len();
        let row_h = ROW_H.min(archived_rect.height().max(1.0));
        let arch_row = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), row_h));
        ui.advance_cursor_after_rect(arch_row);
        let arch_resp = ui.interact(arch_row, archived_bar_id(), Sense::click());        {
            let painter = ui.painter();
            let y = arch_row.center().y;
            let head_hover = ui.rect_contains_pointer(arch_row);
            let fade = ui_theme::hover_fade(ui.ctx(), ui.scope_id().with("arch_head_hover"), head_hover);
            if fade > 0.01 {
                let bg = Rect::from_min_max(
                    egui::pos2(arch_row.left() + 4.0, arch_row.top() + 1.0),
                    egui::pos2(arch_row.right() - 4.0, arch_row.bottom() - 1.0),
                );
                painter.rect_filled(
                    bg,
                    CornerRadius::same(ui_theme::RADIUS_ROW),
                    ui_theme::ROW_HOVER.gamma_multiply(fade),
                );
            }
            let icon_font = FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into()));
            let x0 = arch_row.left() + SHELL_PAD;
            painter.text(
                egui::pos2(x0 + 7.0, y),
                Align2::CENTER_CENTER,
                Icon::Archive.codepoint().to_string(),
                icon_font,
                ui_theme::TEXT_MUTED,
            );
            let text_left = x0 + 20.0;
            let count_font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
            let count = if arch_count > 0 {
                arch_count.to_string()
            } else {
                String::new()
            };
            let count_w = if count.is_empty() {
                0.0
            } else {
                painter
                    .layout_no_wrap(count.clone(), count_font.clone(), ui_theme::TEXT_MUTED)
                    .size()
                    .x
            };
            let title_font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
            let chevron_reserve = 22.0;
            let title_max =
                (arch_row.right() - SHELL_PAD - count_w - 8.0 - text_left - chevron_reserve).max(0.0);
            let title = ellipsize(ui, t(config.language, Key::Archived), title_font.clone(), title_max);
            let title_w = painter
                .layout_no_wrap(title.clone(), title_font.clone(), ui_theme::TEXT)
                .size()
                .x;
            painter.text(
                egui::pos2(text_left, y),
                Align2::LEFT_CENTER,
                title,
                title_font,
                ui_theme::TEXT,
            );
            if !count.is_empty() {
                painter.text(
                    egui::pos2(text_left + title_w + 8.0, y),
                    Align2::LEFT_CENTER,
                    count,
                    count_font,
                    ui_theme::TEXT_MUTED,
                );
            }
            paint_chevron(
                painter,
                egui::pos2(arch_row.right() - SHELL_PAD - 7.0, y),
                archived_open,
                ui_theme::TEXT_MUTED,
            );
        }
        let arch_resp = arch_resp.on_hover_text(t(config.language, Key::Archived));
        ui_theme::paint_focus_if_keyboard(ui.painter(), &arch_resp);
        if arch_resp.clicked() {
            sidebar.show_archived = !sidebar.show_archived;
        }
    });

    // --- Apply deferred actions ---
    if new_session {
        let profile = workspace.runnable_profile(&config.default_shell);
        workspace.new_session(ui.ctx(), &profile, config);
    }
    if let Some(cwd) = new_terminal_in_project {
        let profile = workspace.runnable_profile(&config.default_shell);
        workspace.new_session_in(ui.ctx(), cwd, &profile);
    }
    if let Some(session) = resume_session {
        launchers::resume_agent_session(ui.ctx(), workspace, logos, config, &session);
    }
    if toggle_session_folder_picker {
        sidebar.new_session_picker.toggle_new_session();
    }
    if sidebar.new_session_picker.is_open() {
        let anchor = folder_rect.left_bottom() + Vec2::new(0.0, 4.0);
        let launcher_names: Vec<&str> = launchers::enabled_launchers(config)
            .into_iter()
            .map(|l| l.name.as_str())
            .collect();
        if let Some(DirPickerChoice::Spawn(spawn)) = sidebar
            .new_session_picker
            .show(ui.ctx(), anchor, folder_rect, None, &launcher_names, config.language)
        {
            spawn_from_tree(ui.ctx(), workspace, config, spawn);
        }
    }
    let ctx = ui.ctx().clone();
    if let Some(i) = start_rename {
        run_session_menu(&ctx, workspace, config, sidebar, i, SessionMenuAction::Rename, allow_config_save);
    }
    if let Some(i) = activate {
        workspace.active_tab = i;
        workspace.showing_home = false;
    }
    let mut close_request = None;
    if let Some(i) = close_idx {
        close_request = workspace
            .tabs
            .get(i)
            .map(|t| crate::close_confirm::CloseTarget::Tab(t.id));
    }
    if let Some(i) = toggle_pin_session {
        run_session_menu(&ctx, workspace, config, sidebar, i, SessionMenuAction::TogglePin, allow_config_save);
    }
    if let Some(i) = archive_idx {
        close_request = workspace
            .tabs
            .get(i)
            .map(|t| crate::close_confirm::CloseTarget::Archive(t.id));
    }
    if let Some(i) = restore {
        let arch = sidebar.archived.remove(i);
        if let (Some(prog), args) = (arch.program.clone(), arch.args.clone()) {
            let _ = workspace.open_command_tab(ui.ctx(), &arch.name, &prog, &args, arch.cwd);
        } else {
            let profile = workspace.profile_by_id(&arch.profile_id);
            let _ = workspace.open_tab(ui.ctx(), &profile, arch.cwd);
            if let Some(tab) = workspace.active_tab_mut() {
                tab.session_name = arch.name;
                tab.command = arch.command;
                tab.program = arch.program;
                tab.args = arch.args;
            }
        }
        workspace.mark_dirty();
    }
    if let Some(i) = forget {
        if i < sidebar.archived.len() {
            sidebar.archived.remove(i);
            workspace.mark_dirty();
        }
    }

    // The rename field reports Enter / click away (commit) or Esc (cancel) when it loses focus.
    if let (Some(i), Some(commit)) = (sidebar.rename_idx, sidebar.rename_finished.take()) {
        if commit {
            if let Some(tab) = workspace.tabs.get_mut(i) {
                if !sidebar.rename_buf.trim().is_empty() {
                    let trimmed = sidebar.rename_buf.trim().to_string();
                    tab.custom_title = Some(trimmed.clone());
                    tab.session_name = trimmed.clone();
                    tab.title = trimmed;
                    workspace.mark_dirty();
                }
            }
        }
        sidebar.rename_idx = None;
    }
    close_request
}

/// Full-width outline pill. The main part opens a session; the right segment toggles the folder picker.
fn draw_new_session(ui: &mut Ui, lang: crate::i18n::Language) -> (Rect, bool, bool) {
    let row = ui.available_rect_before_wrap();
    let (bar, _) = ui.allocate_exact_size(Vec2::new(row.width(), NEW_H), Sense::hover());
    let (pill, main, seg) = new_session_parts(bar);
    let painter = ui.painter().clone();
    let y = pill.center().y;
    let new_resp = ui
        .interact(main, search_field_id().with("new_session"), Sense::click())
        .on_hover_text(t(lang, Key::NewTabChord));
    let folder = ui
        .interact(seg, search_field_id().with("new_in_folder"), Sense::click())
        .on_hover_text(t(lang, Key::NewSessionInFolder));
    let main_fade = ui_theme::hover_fade(
        ui.ctx(),
        search_field_id().with("new_hover"),
        new_resp.hovered() && main.width() > 1.0,
    );
    if main_fade > 0.01 {
        painter.rect_filled(
            main,
            CornerRadius {
                nw: ui_theme::RADIUS_PILL,
                ne: 0,
                sw: ui_theme::RADIUS_PILL,
                se: 0,
            },
            ui_theme::ROW_HOVER.gamma_multiply(main_fade),
        );
    }
    let folder_fade = ui_theme::hover_fade(
        ui.ctx(),
        search_field_id().with("folder_hover"),
        folder.hovered() && seg.width() > 1.0,
    );
    if folder_fade > 0.01 {
        painter.rect_filled(
            seg,
            CornerRadius {
                nw: 0,
                ne: ui_theme::RADIUS_PILL,
                sw: 0,
                se: ui_theme::RADIUS_PILL,
            },
            ui_theme::ROW_HOVER.gamma_multiply(folder_fade),
        );
    }
    painter.rect_stroke(
        pill,
        CornerRadius::same(ui_theme::RADIUS_PILL),
        Stroke::new(1.0, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    if seg.left() > pill.left() + 4.0 {
        painter.vline(
            seg.left(),
            seg.shrink(5.0).y_range(),
            Stroke::new(1.0, ui_theme::BORDER),
        );
    }
    let font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let mut label_x = main.left() + 12.0;
    if main.width() >= 36.0 {
        paint_plus(&painter, egui::pos2(main.left() + 16.0, y), ui_theme::TEXT);
        label_x = main.left() + 32.0;
    }
    let label = t(lang, Key::NewSession);
    let label_w = painter
        .layout_no_wrap(label.to_owned(), font.clone(), ui_theme::TEXT)
        .size()
        .x;
    let shortcut_right = (seg.left() - 8.0).max(label_x);
    let mut shortcut = "Ctrl+Shift+T";
    let mut shortcut_w = painter
        .layout_no_wrap(shortcut.to_owned(), font.clone(), ui_theme::TEXT_MUTED)
        .size()
        .x;
    if shortcut_right - shortcut_w < label_x + label_w + 8.0 {
        shortcut = "⇧^T";
        shortcut_w = painter
            .layout_no_wrap(shortcut.to_owned(), font.clone(), ui_theme::TEXT_MUTED)
            .size()
            .x;
    }
    let show_chord = shortcut_right - shortcut_w >= label_x + 8.0;
    let chord_left = if show_chord { shortcut_right - shortcut_w } else { shortcut_right };
    let max_label = (chord_left - 8.0 - label_x).max(0.0);
    let shown = ellipsize(ui, label, font.clone(), max_label);
    if max_label > 0.0 {
        painter.text(
            egui::pos2(label_x, y),
            Align2::LEFT_CENTER,
            shown,
            font.clone(),
            ui_theme::TEXT,
        );
    }
    if show_chord {
        painter.text(
            egui::pos2(shortcut_right, y),
            Align2::RIGHT_CENTER,
            shortcut,
            font,
            ui_theme::TEXT_MUTED,
        );
    }
    let icon_font = FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into()));
    let chev_font = FontId::new(11.0, FontFamily::Name(ui_theme::FONT_ICONS.into()));
    let folder_mark = Icon::Folder.codepoint().to_string();
    let chev = Icon::ChevronDown.codepoint().to_string();
    let folder_w = painter
        .layout_no_wrap(folder_mark.clone(), icon_font.clone(), ui_theme::TEXT)
        .size()
        .x;
    let chev_w = painter
        .layout_no_wrap(chev.clone(), chev_font.clone(), ui_theme::TEXT_MUTED)
        .size()
        .x;
    let left = seg.left() + 6.0;
    let right = seg.right() - 6.0;
    if left + folder_w + 4.0 + chev_w <= right {
        painter.text(egui::pos2(left, y), Align2::LEFT_CENTER, folder_mark, icon_font.clone(), ui_theme::TEXT);
        painter.text(egui::pos2(right, y), Align2::RIGHT_CENTER, chev, chev_font, ui_theme::TEXT_MUTED);
    } else if seg.width() > 8.0 {
        painter.text(seg.center(), Align2::CENTER_CENTER, chev, icon_font, ui_theme::TEXT_MUTED);
    }
    ui_theme::paint_focus_if_keyboard(ui.painter(), &new_resp);
    ui_theme::paint_focus_if_keyboard(ui.painter(), &folder);
    let mut open_picker = folder.clicked();
    let _ = ui_theme::show_context_menu(&new_resp, |ui| {
        if ui_theme::menu_row(
            ui,
            Some(Icon::FolderPlus),
            t(lang, Key::NewSessionInFolder),
            None,
            ui_theme::TEXT,
        )
        .clicked()
        {
            open_picker = true;
            ui.close();
        }
    });
    (seg, new_resp.clicked(), open_picker)
}

fn matches_filter(status: SessionStatus, filter: SessionFilter) -> bool {
    match filter {
        SessionFilter::All => true,
        SessionFilter::Waiting => status == SessionStatus::Waiting,
        SessionFilter::Working => status == SessionStatus::Active,
        SessionFilter::Idle => status == SessionStatus::Idle,
    }
}

/// Sidebar group of a session: the last folder of its project path (git root, else cwd);
/// a drive root is its drive (`C:\` -> `C:`).
/// Index of the open tab matching `s` (by real agent and current session id).
/// If any pane in the tab knows its current session id (OSC 7501 or resolved), match strictly
/// against those panes so an old resumed id stops matching after `/new`.
pub(crate) fn find_open_history_tab(
    workspace: &Workspace,
    s: &crate::agent_history::AgentSession,
) -> Option<usize> {
    workspace.tabs.iter().position(|tab| {
        let mut any_pane_id = false;
        for sess in tab.sessions.values() {
            let info = sess.agent();
            if let Some(cur) = info.current_session_id() {
                any_pane_id = true;
                let pane_agent = info
                    .agent_name
                    .as_deref()
                    .or(tab.agent.as_deref())
                    .or(tab.detected.as_deref());
                if pane_agent.is_some_and(|a| s.agent.matches_name(a)) && cur == s.id {
                    return true;
                }
            }
        }
        if any_pane_id {
            return false;
        }
        let same_agent = if let Some(agent) = tab.agent.as_deref().filter(|a| !a.is_empty()) {
            s.agent.matches_name(agent)
        } else {
            tab.detected
                .as_deref()
                .is_some_and(|a| s.agent.matches_name(a))
                || s.agent.matches_name(tab.shown_name())
        };
        same_agent && tab.resumed_session_id.as_deref() == Some(s.id.as_str())
    })
}

/// True when `s` is already open in a tab.
pub(crate) fn is_history_session_open(
    workspace: &Workspace,
    s: &crate::agent_history::AgentSession,
) -> bool {
    find_open_history_tab(workspace, s).is_some()
}

/// Filter saved sessions for `group_key`, hiding already-open ones. Returns `(visible, has_more)`.
pub(crate) fn visible_history_for_group<'a>(
    sessions: &'a [crate::agent_history::AgentSession],
    workspace: &Workspace,
    group_key: &str,
    show_all: bool,
) -> (Vec<&'a crate::agent_history::AgentSession>, bool) {
    let matching: Vec<&crate::agent_history::AgentSession> = sessions
        .iter()
        .filter(|s| same_project_group(&s.group_key, group_key) && !is_history_session_open(workspace, s))
        .collect();
    let has_more = matching.len() > 5;
    let shown = if show_all {
        matching
    } else {
        matching.into_iter().take(5).collect()
    };
    (shown, has_more)
}

pub(crate) fn project_group_key(project_key: &str) -> String {
    if project_key.is_empty() || project_key == "(no project)" {
        return "C:".into();
    }
    let path = crate::persist::normalize_project_path(Path::new(project_key));
    if let Some(name) = path.file_name() {
        return name.to_string_lossy().into_owned();
    }
    match path.components().next() {
        Some(std::path::Component::Prefix(p)) => p.as_os_str().to_string_lossy().into_owned(),
        _ => "C:".into(),
    }
}

pub(crate) fn project_group_id(group_key: &str) -> String {
    #[cfg(windows)]
    {
        group_key.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        group_key.to_string()
    }
}

pub(crate) fn same_project_group(a: &str, b: &str) -> bool {
    project_group_id(a) == project_group_id(b)
}

pub(crate) fn prefer_group_label(current: &mut String, candidate: &str) {
    if !current.chars().any(char::is_uppercase) && candidate.chars().any(char::is_uppercase) {
        *current = candidate.to_string();
    }
}

pub(crate) fn group_project_tabs(
    tabs: &[crate::layout::Tab],
    indices: impl IntoIterator<Item = usize>,
) -> BTreeMap<String, (String, Vec<usize>)> {
    let mut groups: BTreeMap<String, (String, Vec<usize>)> = BTreeMap::new();
    for i in indices {
        let label = project_group_key(&tabs[i].project_key);
        let id = project_group_id(&label);
        let entry = groups
            .entry(id)
            .or_insert_with(|| (label.clone(), Vec::new()));
        prefer_group_label(&mut entry.0, &label);
        entry.1.push(i);
    }
    groups
}

fn filter_mark_span(kind: SessionFilter) -> f32 {
    match kind {
        SessionFilter::Waiting => 7.0,
        SessionFilter::Working => STATUS_HALF * 2.0,
        SessionFilter::All | SessionFilter::Idle => 0.0,
    }
}

/// One decision for the whole bar: either every segment shows label + count, or none do.
fn filter_labels_fit(
    inner: f32,
    text_w: impl Fn(&str) -> f32,
    specs: &[(SessionFilter, &str, usize)],
) -> bool {
    specs.iter().all(|(kind, name, n)| {
        let mark = filter_mark_span(*kind);
        let gap_after_mark = if mark > 0.0 { FILTER_TEXT_GAP } else { 0.0 };
        let num = n.to_string();
        mark + gap_after_mark + text_w(name) + FILTER_TEXT_GAP + text_w(&num) <= inner
    })
}

fn draw_filter_bar(
    ui: &mut Ui,
    filter: &mut SessionFilter,
    n_all: usize,
    waiting: (usize, bool),
    n_working: usize,
    n_idle: usize,
    lang: crate::i18n::Language,
) -> usize {
    let (n_waiting, waiting_needs_you) = waiting;
    let specs = [
        (SessionFilter::All, t(lang, Key::All), n_all),
        (SessionFilter::Waiting, t(lang, Key::Waiting), n_waiting),
        (SessionFilter::Working, t(lang, Key::Working), n_working),
        (SessionFilter::Idle, t(lang, Key::Idle), n_idle),
    ];
    let font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let row = ui.available_rect_before_wrap();
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(row.width(), FILTER_H), Sense::hover());
    let available = (row_rect.width() - SHELL_PAD * 2.0).max(1.0);
    let track = Rect::from_min_size(
        egui::pos2(row_rect.left() + SHELL_PAD, row_rect.top()),
        Vec2::new(available, FILTER_H),
    );
    let painter = ui.painter();
    painter.rect(
        track,
        CornerRadius::same(ui_theme::RADIUS_PILL),
        Color32::TRANSPARENT,
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    let seg_w = track.width() / specs.len() as f32;
    let seg_rects: Vec<Rect> = (0..specs.len())
        .map(|i| {
            Rect::from_min_size(
                egui::pos2(track.left() + i as f32 * seg_w, track.top()),
                Vec2::new(seg_w, FILTER_H),
            )
        })
        .collect();
    let inner_seg = (seg_w - 8.0).max(0.0);
    let text_w = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), ui_theme::TEXT)
            .size()
            .x
    };
    let show_labels = filter_labels_fit(inner_seg, text_w, &specs);
    let selected = specs.iter().position(|(kind, _, _)| *kind == *filter).unwrap_or(0);
    for (i, seg) in seg_rects.iter().enumerate() {
        let fade = ui_theme::hover_fade(
            ui.ctx(),
            ui.scope_id().with(("filter_hover", i)),
            ui.rect_contains_pointer(*seg) && i != selected,
        );
        if fade > 0.01 {
            painter.rect_filled(
                seg.shrink(1.0),
                CornerRadius::same(ui_theme::RADIUS_PILL),
                ui_theme::SURFACE_2.gamma_multiply(fade),
            );
        }
    }
    painter.rect_filled(
        thumb_rect(&seg_rects, seg_pos(ui, ui.scope_id().with("filter_slide"), selected)),
        CornerRadius::same(ui_theme::RADIUS_PILL),
        ui_theme::SURFACE_2,
    );
    for (i, (kind, name, n)) in specs.into_iter().enumerate() {
        let seg = seg_rects[i];
        let resp = ui.interact(seg, ui.scope_id().with(("filter", i)), Sense::click());
        let selected = *filter == kind;
        if resp.clicked() {
            *filter = kind;
        }
        let color = if selected { ui_theme::TEXT } else { ui_theme::TEXT_MUTED };
        paint_filter_segment(
            ui,
            painter,
            seg,
            kind,
            name,
            n,
            show_labels,
            &font,
            color,
            &text_w,
            waiting_needs_you,
        );
        ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    }
    1
}

#[allow(clippy::too_many_arguments)]
fn paint_filter_segment(
    ui: &Ui,
    painter: &egui::Painter,
    seg: Rect,
    kind: SessionFilter,
    name: &str,
    n: usize,
    show_labels: bool,
    font: &FontId,
    color: Color32,
    text_w: &impl Fn(&str) -> f32,
    waiting_needs_you: bool,
) {
    let mark = filter_mark_span(kind);
    let gap_after_mark = if mark > 0.0 { FILTER_TEXT_GAP } else { 0.0 };
    let num = n.to_string();
    let name_w = if show_labels { text_w(name) } else { 0.0 };
    let num_w = text_w(&num);
    let total = mark + gap_after_mark + name_w + if show_labels { FILTER_TEXT_GAP } else { 0.0 } + num_w;
    let mut x = (seg.center().x - total * 0.5).max(seg.left() + 2.0);
    if mark > 0.0 {
        paint_filter_mark(ui, egui::pos2(x + mark * 0.5, seg.center().y), kind, waiting_needs_you);
        x += mark + gap_after_mark;
    }
    if show_labels && name_w > 0.0 {
        painter.text(
            egui::pos2(x + name_w * 0.5, seg.center().y),
            Align2::CENTER_CENTER,
            name,
            font.clone(),
            color,
        );
        x += name_w + FILTER_TEXT_GAP;
    }
    if num_w > 0.0 {
        painter.text(
            egui::pos2(x + num_w * 0.5, seg.center().y),
            Align2::CENTER_CENTER,
            num,
            font.clone(),
            color,
        );
    }
}

fn switch_icon_nudge(icon: Icon) -> Vec2 {
    if icon == Icon::File {
        egui::vec2(0.85, 0.0)
    } else {
        Vec2::ZERO
    }
}

fn paint_launcher_pill(
    ui: &Ui,
    logos: &mut LogoAtlas,
    rect: Rect,
    launcher: &crate::config::Launcher,
    installed: bool,
    hovered: bool,
    label: &str,
) {
    let painter = ui.painter();
    let fade = ui_theme::hover_fade(ui.ctx(), ui.scope_id().with(("launcher_hover", &launcher.name)), hovered);
    let fill = ui_theme::mix_color(ui_theme::BG, ui_theme::SURFACE_2, fade);
    painter.rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_PILL), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(ui_theme::RADIUS_PILL),
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    let ic_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 8.0 + LAUNCHER_LOGO * 0.5, rect.center().y),
        Vec2::splat(LAUNCHER_LOGO),
    );
    let tex = logos.get(ui.ctx(), launcher.logo_key(), LAUNCHER_LOGO);
    if let Some(tex) = tex {
        let tint = if installed {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(110)
        };
        painter.image(
            tex.id(),
            ic_rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            tint,
        );
    } else {
        let ic = Icon::from_name(&launcher.icon).unwrap_or(Icon::Bot);
        let mut color = ui_theme::parse_hex_color(&launcher.color).unwrap_or(ui_theme::TEXT_MUTED);
        if !installed {
            color = color.gamma_multiply(0.45);
        }
        painter.text(
            ic_rect.center(),
            Align2::CENTER_CENTER,
            ic.codepoint().to_string(),
            FontId::new(16.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
            color,
        );
    }
    painter.text(
        egui::pos2(rect.left() + 8.0 + LAUNCHER_LOGO + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(LAUNCHER_TEXT, FontFamily::Proportional),
        if installed { ui_theme::TEXT } else { ui_theme::TEXT_MUTED },
    );
}

/// Place a galley so its glyph ink sits on `at`. `center_x` uses the ink center; otherwise the ink's left edge.
fn paint_ink(
    painter: &egui::Painter,
    at: egui::Pos2,
    galley: std::sync::Arc<egui::Galley>,
    color: Color32,
    center_x: bool,
) {
    let ink = galley.mesh_bounds;
    let anchor = if ink.width() > 0.0 && ink.height() > 0.0 {
        ink
    } else {
        galley.rect
    };
    let x = if center_x {
        at.x - anchor.center().x
    } else {
        at.x - anchor.left()
    };
    painter.galley(egui::pos2(x, at.y - anchor.center().y), galley, color);
}

/// `2m · working`. Activity replaces the status word when it is not a path.
fn row_subtitle(tab: &crate::layout::Tab, lang: crate::i18n::Language, now: Instant) -> String {
    let age = relative_time(now.saturating_duration_since(tab.status_changed_at));
    let detail = if tab.status == SessionStatus::Active {
        activity_line(tab).map(str::to_string)
    } else {
        None
    };
    let detail = detail.unwrap_or_else(|| match tab.status {
        SessionStatus::Active => t(lang, Key::Working).to_lowercase(),
        SessionStatus::Idle => t(lang, Key::Idle).to_lowercase(),
        SessionStatus::Waiting if tab.needs_you_now() => t(lang, Key::NeedsYou).to_lowercase(),
        SessionStatus::Waiting => t(lang, Key::Done).to_lowercase(),
        SessionStatus::Finished => {
            if let Some(code) = tab.exit_code.filter(|&c| c != 0) {
                i18n::fill(lang, Key::ExitedCode, "{code}", &code.to_string()).to_lowercase()
            } else {
                t(lang, Key::Done).to_lowercase()
            }
        }
    });
    let duration = (tab.status == SessionStatus::Waiting)
        .then(|| tab.last_turn.and_then(crate::status::format_turn_duration))
        .flatten();
    match duration {
        Some(duration) => format!("{age} · {detail} · {duration}"),
        None => format!("{age} · {detail}"),
    }
}

fn activity_line(tab: &crate::layout::Tab) -> Option<&str> {
    let text = tab.activity.as_deref()?.trim();
    if text.is_empty() || text.chars().nth(1) == Some(':') || text.starts_with(['/', '\\']) {
        None
    } else {
        Some(text)
    }
}

/// Seconds labels move every second; minute and longer labels at most once a minute.
fn age_repaint_after(min_age: Option<Duration>) -> Option<Duration> {
    min_age.map(|d| Duration::from_secs(if d.as_secs() < 60 { 1 } else { 60 }))
}

fn relative_time(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86400)
    }
}

fn paint_filter_mark(ui: &Ui, center: egui::Pos2, kind: SessionFilter, waiting_needs_you: bool) {
    match kind {
        SessionFilter::Waiting => paint_session_status(ui, center, SessionStatus::Waiting, waiting_needs_you, false, false),
        SessionFilter::Working => paint_session_status(ui, center, SessionStatus::Active, false, false, false),
        SessionFilter::All | SessionFilter::Idle => {}
    }
}

/// 14 px plus, 1.5 px stroke, for the New session pill.
fn paint_plus(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let arm = 7.0;
    let stroke = Stroke::new(1.5, color);
    painter.line_segment(
        [center + Vec2::new(-arm, 0.0), center + Vec2::new(arm, 0.0)],
        stroke,
    );
    painter.line_segment(
        [center + Vec2::new(0.0, -arm), center + Vec2::new(0.0, arm)],
        stroke,
    );
}

fn waiting_dot_color(needs_you: bool, unseen: bool) -> Color32 {
    if needs_you {
        ui_theme::FILTER_WAITING_DOT
    } else if unseen {
        ui_theme::TEXT
    } else {
        ui_theme::TEXT_MUTED
    }
}

fn paint_session_status(
    ui: &Ui,
    center: egui::Pos2,
    status: SessionStatus,
    needs_you: bool,
    unseen: bool,
    animate_working: bool,
) {
    let painter = ui.painter();
    match status {
        SessionStatus::Active => paint_working_dots(ui, center, animate_working),
        SessionStatus::Waiting => {
            painter.circle_filled(center, 3.5, waiting_dot_color(needs_you, unseen));
        }
        SessionStatus::Idle => {
            painter.circle_filled(center, 3.5, ui_theme::TEXT_FAINT);
        }
        SessionStatus::Finished => {
            painter.circle_stroke(center, 3.5, Stroke::new(1.25, ui_theme::TEXT_FAINT));
        }
    }
}

const STATUS_DOT_SECS: f32 = 0.18;
const WORKING_WAVE_PERIOD_SECS: f32 = 1.2;
const WORKING_WAVE_AMPLITUDE_PX: f32 = 2.0;
const WORKING_WAVE_REPAINT_MS: u64 = 80;

fn working_dots_should_animate(
    visible: bool,
    focused: bool,
    minimized: bool,
    reduced: bool,
) -> bool {
    visible && focused && !minimized && !reduced
}

fn working_dot_offsets(time_secs: f32, animate: bool) -> [f32; 3] {
    if !animate {
        return [0.0; 3];
    }
    let phase = (time_secs / WORKING_WAVE_PERIOD_SECS).rem_euclid(1.0);
    std::array::from_fn(|i| {
        let local = (phase - i as f32 * 0.22).rem_euclid(1.0);
        if local < 0.5 {
            -WORKING_WAVE_AMPLITUDE_PX
                * (0.5 - 0.5 * (local * std::f32::consts::TAU / 0.5).cos())
        } else {
            0.0
        }
    })
}

/// Working's three dots pulled into one (or split back out) as `(dx, dy, radius, colour)`.
/// `None` when there is no Working edge to animate or the motion has finished.
fn status_dots(
    change: crate::layout::StatusChange,
    needs_you: bool,
    unseen: bool,
    wave: [f32; 3],
    reduced: bool,
) -> Option<[(f32, f32, f32, Color32); 3]> {
    use SessionStatus::{Active, Waiting};
    let (e, running) = ui_theme::motion::sample_with(change.secs, STATUS_DOT_SECS, reduced);
    if !running {
        return None;
    }
    let (single, merge) = match (change.from, change.to) {
        (Active, to) if to != Active => (to, e),
        (from, Active) if from != Active => (from, 1.0 - e),
        _ => return None,
    };
    let target = if single == Waiting {
        waiting_dot_color(needs_you, unseen)
    } else {
        ui_theme::TEXT_FAINT
    };
    let spread = 4.5 * (1.0 - merge);
    let r = ui_theme::motion::lerp(1.5, 3.5, merge);
    let c = ui_theme::TEXT.lerp_to_gamma(target, merge);
    let dy = |i: usize| (1.0 - merge) * wave[i];
    Some([
        (-spread, dy(0), r, c),
        (0.0, dy(1), r, c),
        (spread, dy(2), r, c),
    ])
}

/// Row status glyph, morphing for `STATUS_DOT_SECS` after a Working edge.
fn paint_status_change(
    ui: &Ui,
    center: egui::Pos2,
    change: crate::layout::StatusChange,
    needs_you: bool,
    unseen: bool,
) {
    let visible = ui.is_rect_visible(Rect::from_center_size(center, Vec2::new(14.0, 8.0)));
    let focused = ui.input(|i| i.focused);
    let minimized = crate::window_watch::is_minimized()
        || ui.input(|i| i.viewport().minimized.unwrap_or(false));
    let reduced = ui_theme::motion::reduced_motion();
    let active_wave = working_dots_should_animate(visible, focused, minimized, reduced);
    let wave = working_dot_offsets(ui.input(|i| i.time) as f32, active_wave);
    let Some(dots) = status_dots(change, needs_you, unseen, wave, reduced) else {
        paint_session_status(ui, center, change.to, needs_you, unseen, true);
        return;
    };
    for (dx, dy, r, c) in dots {
        ui.painter().circle_filled(center + Vec2::new(dx, dy), r, c);
    }
    if visible && focused && !minimized {
        ui.ctx().request_repaint();
    }
}

pub(crate) fn ellipsize(ui: &Ui, text: &str, font_id: FontId, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font_id.clone(), ui_theme::TEXT);
    if galley.size().x <= max_width {
        return text.to_string();
    }
    const ELLIPSIS: &str = "…";
    let mut end = text.chars().count();
    while end > 0 {
        let prefix: String = text.chars().take(end).collect();
        let trial = format!("{prefix}{ELLIPSIS}");
        let g = ui
            .painter()
            .layout_no_wrap(trial.clone(), font_id.clone(), ui_theme::TEXT);
        if g.size().x <= max_width {
            return trial;
        }
        end -= 1;
    }
    ELLIPSIS.to_string()
}

/// Three small dots for Working. Soft wave when visible, focused, not minimized, and motion is allowed.
fn paint_working_dots(ui: &Ui, center: egui::Pos2, animate: bool) {
    let visible = ui.is_rect_visible(Rect::from_center_size(center, Vec2::new(14.0, 8.0)));
    let focused = ui.input(|i| i.focused);
    let minimized = crate::window_watch::is_minimized()
        || ui.input(|i| i.viewport().minimized.unwrap_or(false));
    let active = animate
        && working_dots_should_animate(visible, focused, minimized, ui_theme::motion::reduced_motion());
    let offsets = working_dot_offsets(ui.input(|i| i.time) as f32, active);
    let pitch = 4.5;
    let left = center.x - pitch;
    let painter = ui.painter();
    for (i, dy) in offsets.into_iter().enumerate() {
        painter.circle_filled(
            egui::pos2(left + i as f32 * pitch, center.y + dy),
            1.5,
            ui_theme::TEXT,
        );
    }
    if active {
        ui.ctx().request_repaint_after(Duration::from_millis(WORKING_WAVE_REPAINT_MS));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn status_dots_coalesce_split_and_settle() {
        use crate::layout::StatusChange;
        use SessionStatus::*;
        let ch = |from, to, secs| StatusChange { from, to, secs };
        let wave = [-1.5, -0.5, 0.0];
        let start = status_dots(ch(Active, Waiting, 0.0), true, false, wave, false).unwrap();
        assert_eq!((start[0].0, start[0].1, start[0].2, start[0].3), (-4.5, -1.5, 1.5, ui_theme::TEXT));
        let end = status_dots(ch(Active, Waiting, 0.179), true, false, wave, false).unwrap();
        assert!(end[2].0 < 0.1 && end[2].2 > 3.4, "outer dots pulled in and grown");
        let split = status_dots(ch(Idle, Active, 0.0), false, false, wave, false).unwrap();
        assert_eq!((split[2].0, split[2].1, split[2].2, split[2].3), (0.0, 0.0, 3.5, ui_theme::TEXT_FAINT));
        assert!(status_dots(ch(Active, Waiting, 0.18), true, false, wave, false).is_none(), "settled: static glyph, no repaint");
        assert!(status_dots(ch(Waiting, Idle, 0.0), false, false, wave, false).is_none(), "no Working edge");
        assert!(status_dots(ch(Active, Waiting, 0.0), true, false, wave, true).is_none(), "reduced motion snaps");
    }

    #[test]
    fn working_dots_wave_positions_and_period() {
        assert_eq!(working_dot_offsets(0.3, false), [0.0; 3]);
        // Peaks occur sequentially at local = 0.25 (0.3s, 0.564s, 0.828s).
        let p0 = working_dot_offsets(0.30, true);
        let p1 = working_dot_offsets(0.564, true);
        let p2 = working_dot_offsets(0.828, true);
        assert!(p0[0] < -1.9, "dot 0 peaks first: {p0:?}");
        assert!(p1[1] < -1.9, "dot 1 peaks second: {p1:?}");
        assert!(p2[2] < -1.9, "dot 2 peaks third: {p2:?}");
        for t in [0.0, 0.2, 0.4, 0.6, 0.8, 1.0] {
            let a = working_dot_offsets(t, true);
            let b = working_dot_offsets(t + WORKING_WAVE_PERIOD_SECS, true);
            for i in 0..3 {
                assert!((-WORKING_WAVE_AMPLITUDE_PX..=0.0).contains(&a[i]));
                assert!((a[i] - b[i]).abs() < 1e-4, "wave repeats every 1.2s");
            }
        }
        assert!(!working_dots_should_animate(false, true, false, false));
        assert!(!working_dots_should_animate(true, false, false, false));
        assert!(!working_dots_should_animate(true, true, true, false));
        assert!(!working_dots_should_animate(true, true, false, true));
        assert!(working_dots_should_animate(true, true, false, false));
    }

    #[test]
    fn working_dots_request_repaint_only_when_active() {
        let run = |status: SessionStatus, center: egui::Pos2, focused: bool, minimized: bool, animate: bool| {
            let ctx = egui::Context::default();
            let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(200.0, 200.0));
            let mut input = egui::RawInput {
                screen_rect: Some(rect),
                focused,
                ..Default::default()
            };
            input.viewports.entry(egui::ViewportId::ROOT).or_default().minimized = Some(minimized);
            let mut delay = Duration::ZERO;
            for _ in 0..3 {
                let mut out = ctx.run_ui(input.clone(), |ui| {
                    ui.set_clip_rect(rect);
                    paint_session_status(ui, center, status, false, false, animate);
                });
                out.textures_delta.clear();
                delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            delay
        };
        let prev_reduced = ui_theme::motion::reduced_motion();
        ui_theme::motion::set_reduced_motion(false);
        let inside = egui::pos2(40.0, 40.0);
        let outside = egui::pos2(400.0, 400.0);
        assert!(run(SessionStatus::Active, inside, true, false, true) <= Duration::from_millis(WORKING_WAVE_REPAINT_MS));
        assert_eq!(run(SessionStatus::Idle, inside, true, false, true), Duration::MAX);
        assert_eq!(run(SessionStatus::Active, inside, false, false, true), Duration::MAX);
        assert_eq!(run(SessionStatus::Active, inside, true, true, true), Duration::MAX);
        assert_eq!(run(SessionStatus::Active, outside, true, false, true), Duration::MAX);
        assert_eq!(run(SessionStatus::Active, inside, true, false, false), Duration::MAX);
        ui_theme::motion::set_reduced_motion(true);
        assert_eq!(run(SessionStatus::Active, inside, true, false, true), Duration::MAX);
        ui_theme::motion::set_reduced_motion(prev_reduced);
    }

    #[test]
    fn waiting_rows_distinguish_needs_you_from_done_in_both_languages() {
        assert_eq!(waiting_dot_color(true, false), ui_theme::FILTER_WAITING_DOT);
        assert_eq!(waiting_dot_color(true, true), ui_theme::FILTER_WAITING_DOT);
        assert_eq!(waiting_dot_color(false, false), ui_theme::TEXT_MUTED);
        assert_eq!(waiting_dot_color(false, true), ui_theme::TEXT);
        let mut tab = sample_tab(1, "agent");
        tab.status = SessionStatus::Waiting;
        let now = Instant::now();
        tab.status_changed_at = now - Duration::from_secs(120);
        tab.needs_you = true;
        assert_eq!(row_subtitle(&tab, crate::i18n::Language::En, now), "2m · needs you");
        assert_eq!(row_subtitle(&tab, crate::i18n::Language::Es, now), "2m · te necesita");
        tab.last_turn = Some(Duration::from_secs(80));
        assert_eq!(
            row_subtitle(&tab, crate::i18n::Language::En, now),
            "2m · needs you · 1m 20s"
        );
        assert_eq!(
            row_subtitle(&tab, crate::i18n::Language::Es, now),
            "2m · te necesita · 1m 20s"
        );
        tab.needs_you = false;
        tab.last_turn = None;
        assert_eq!(row_subtitle(&tab, crate::i18n::Language::En, now), "2m · done");
        assert_eq!(row_subtitle(&tab, crate::i18n::Language::Es, now), "2m · listo");
        tab.last_turn = Some(Duration::from_secs(252));
        assert_eq!(row_subtitle(&tab, crate::i18n::Language::En, now), "2m · done · 4m 12s");
        assert_eq!(row_subtitle(&tab, crate::i18n::Language::Es, now), "2m · listo · 4m 12s");
    }

    #[test]
    fn age_repaint_follows_youngest_label_bucket() {
        assert_eq!(age_repaint_after(None), None);
        assert_eq!(age_repaint_after(Some(Duration::from_secs(5))), Some(Duration::from_secs(1)));
        assert_eq!(age_repaint_after(Some(Duration::from_secs(60))), Some(Duration::from_secs(60)));
    }

    fn empty_workspace() -> Workspace {
        let (spawn_tx, spawn_rx) = std::sync::mpsc::channel();
        Workspace {
            tabs: Vec::new(),
            active_tab: 0,
            showing_home: false,
            next_id: 1,
            profiles: Vec::new(),
            pending_profiles: None,
            term_spawn: crate::config::TermSpawnOpts::from(&crate::config::Config::default()),
            dirty: false,
            skip_save_until_dirty: true,
            last_autosave: Instant::now(),
            new_tab_placement: crate::config::NewTabPlacement::AfterCurrent,
            spawn_tx,
            spawn_rx,
        }
    }

    /// Runs `draw` for one frame of a 360x700 sidebar with the given pointer events.
    fn frame(ctx: &egui::Context, sidebar: &mut SidebarState, events: Vec<egui::Event>) {
        let (mut ws, mut config, mut files) = (empty_workspace(), Config::default(), FileViewer::default());
        let mut logos = LogoAtlas::new(ctx, Vec::new());
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(360.0, 700.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            draw(ui, &mut ws, &mut config, sidebar, &mut files, &mut logos, false);
        });
        out.textures_delta.clear();
    }

    fn click(ctx: &egui::Context, sidebar: &mut SidebarState, pos: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(ctx, sidebar, vec![egui::Event::PointerMoved(pos)]);
        frame(ctx, sidebar, vec![button(true)]);
        frame(ctx, sidebar, vec![button(false)]);
    }

    #[test]
    fn wide_rows_keep_actions_centred_on_the_right() {
        for width in [180.0, 309.33, 420.0] {
            let row = Rect::from_min_size(egui::pos2(0.0, 100.0), Vec2::new(width, ROW_H));
            let l = row_layout(row);
            assert!(
                (l.status_center.x - (row.right() - STATUS_INSET)).abs() < 1e-3,
                "width {width}"
            );
            assert!((l.status_center.y - row.center().y).abs() < 0.5);
            let gap_icons = (l.archive_x - ACTION_HALF) - (l.pin_x + ACTION_HALF);
            let gap_status = (l.status_center.x - STATUS_HALF) - (l.archive_x + ACTION_HALF);
            assert!((gap_icons - STATUS_GAP).abs() < 0.5, "pin/archive gap {gap_icons}");
            assert!((gap_status - STATUS_GAP).abs() < 0.5, "archive/status gap {gap_status}");
            assert!(l.status_center.x + STATUS_HALF <= row.right() - ui_theme::CHROME_INSET + 0.5);
            let (top_pad, bottom_pad) = (l.title_y - row.top(), row.bottom() - l.sub_y);
            assert!((top_pad - bottom_pad).abs() < 0.5, "two lines centred: {top_pad} vs {bottom_pad}");
            assert!((l.icon_y - row.center().y).abs() < 0.5);
        }
    }

    #[test]
    fn pills_fit_in_one_row() {
        let rows = fit_pills(&[20.0, 30.0, 40.0], 200.0);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].indices, vec![0, 1, 2]);
        assert!(!rows[0].ellipsis);
    }

    #[test]
    fn pills_wrap_when_the_row_is_short() {
        let rows = fit_pills(&[40.0, 40.0, 40.0], 90.0);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].indices, vec![0, 1]);
        assert_eq!(rows[1].indices, vec![2]);
        assert!(rows.iter().all(|r| !r.ellipsis));
    }

    #[test]
    fn a_single_too_wide_pill_gets_ellipsis() {
        let rows = fit_pills(&[120.0, 20.0], 50.0);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].ellipsis);
        assert_eq!(rows[0].indices, vec![0]);
        assert!(!rows[1].ellipsis);
        assert_eq!(rows[1].indices, vec![1]);
    }

    #[test]
    fn filter_labels_all_or_none_by_sidebar_width() {
        use crate::i18n::{Key, Language};
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut warm = ctx.run_ui(egui::RawInput::default(), |_| {});
        warm.textures_delta.clear();
        let font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
        let text_w = |s: &str| {
            ctx.fonts_mut(|f| {
                f.layout_no_wrap(s.to_owned(), font.clone(), ui_theme::TEXT)
                    .size()
                    .x
            })
        };
        for lang in [Language::En, Language::Es] {
            let specs = [
                (SessionFilter::All, t(lang, Key::All), 3_usize),
                (SessionFilter::Waiting, t(lang, Key::Waiting), 0),
                (SessionFilter::Working, t(lang, Key::Working), 0),
                (SessionFilter::Idle, t(lang, Key::Idle), 1),
            ];
            for sidebar_w in [220.0_f32, 300.0, 420.0] {
                let available = (sidebar_w - SHELL_PAD * 2.0).max(1.0);
                let inner = (available / 4.0 - 8.0).max(0.0);
                let fit = filter_labels_fit(inner, text_w, &specs);
                if fit {
                    for (kind, name, n) in &specs {
                        let mark = filter_mark_span(*kind);
                        let gap = if mark > 0.0 { FILTER_TEXT_GAP } else { 0.0 };
                        let num = n.to_string();
                        let need =
                            mark + gap + text_w(name) + FILTER_TEXT_GAP + text_w(&num);
                        assert!(
                            need <= inner + 0.5,
                            "lang={lang:?} w={sidebar_w} {name} need {need} > {inner}"
                        );
                    }
                } else {
                    let any_tight = specs.iter().any(|(kind, name, n)| {
                        let mark = filter_mark_span(*kind);
                        let gap = if mark > 0.0 { FILTER_TEXT_GAP } else { 0.0 };
                        let num = n.to_string();
                        mark + gap + text_w(name) + FILTER_TEXT_GAP + text_w(&num) > inner + 0.5
                    });
                    assert!(any_tight, "lang={lang:?} w={sidebar_w}");
                }
            }
        }
    }

    #[test]
    fn files_close_hides_the_whole_sidebar() {
        let ctx = egui::Context::default();
        let mut sidebar = SidebarState::default();
        frame(&ctx, &mut sidebar, Vec::new());
        assert_eq!(sidebar.view, SidebarView::Sessions);
        let lang = Config::default().language;
        let font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
        let w = |label: &str| {
            ctx.fonts_mut(|f| f.layout_no_wrap(label.to_owned(), font.clone(), ui_theme::TEXT).size().x)
        };
        let slots = top_slots(
            Rect::from_min_size(egui::pos2(0.0, title_row_h()), Vec2::new(360.0, SWITCH_ROW_H)),
            w(&view_caption(lang, false)),
            w(&view_caption(lang, true)),
        );
        click(&ctx, &mut sidebar, slots.files.center());
        assert!(sidebar.show && sidebar.view == SidebarView::Files);
        click(&ctx, &mut sidebar, slots.toggle.center());
        assert!(!sidebar.show, "the top-row toggle hides the sidebar");
        assert_eq!(sidebar.view, SidebarView::Files, "the view is kept for next time");
    }

    #[test]
    fn archived_drawer_toggles_and_lists_rows() {
        let ctx = egui::Context::default();
        let mut sidebar = SidebarState::default();
        sidebar.archived.push(ArchivedSession {
            name: "Saved agent".into(),
            profile_id: "pwsh".into(),
            cwd: None,
            command: None,
            program: None,
            args: Vec::new(),
        });
        frame(&ctx, &mut sidebar, Vec::new());
        assert!(!sidebar.show_archived);

        let rect_of = |id| ctx.read_response(id).expect("widget drawn last frame").rect;
        let bar = rect_of(archived_bar_id()).center();
        click(&ctx, &mut sidebar, bar);
        assert!(sidebar.show_archived);
        for _ in 0..16 {
            frame(&ctx, &mut sidebar, Vec::new());
        }
        click(&ctx, &mut sidebar, rect_of(archived_bar_id()).center());
        assert!(!sidebar.show_archived, "the archived row collapses itself");

        sidebar.show_archived = true;
        for _ in 0..16 {
            frame(&ctx, &mut sidebar, Vec::new());
        }
        let row = rect_of(archived_row_id(0)).center();
        frame(&ctx, &mut sidebar, vec![egui::Event::PointerMoved(row)]);
        let restore = rect_of(archived_row_id(0).with("restore")).center();
        click(&ctx, &mut sidebar, restore);
        frame(&ctx, &mut sidebar, Vec::new());
        assert!(sidebar.archived.is_empty(), "restore removes the archived row");
    }

    fn sample_tab(id: u64, name: &str) -> crate::layout::Tab {
        crate::layout::Tab {
            id,
            title: name.into(),
            custom_title: None,
            profile_id: "pwsh".into(),
            cwd: None,
            layout: crate::layout::LayoutNode::Leaf(id + 100),
            sessions: std::collections::HashMap::new(),
            focused_pane: id + 100,
            command: None,
            program: None,
            args: Vec::new(),
            session_name: name.into(),
            pinned: false,
            project_key: name.into(),
            status: SessionStatus::Idle,
            needs_you: false,
            blocked_kind: crate::terminal::BlockedKind::Other,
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
            pending_panes: std::collections::HashMap::new(),
            pane_launch: std::collections::HashMap::new(),
        }
    }

    fn sidebar_frame(
        ctx: &egui::Context,
        ws: &mut Workspace,
        config: &mut Config,
        sidebar: &mut SidebarState,
        events: Vec<egui::Event>,
    ) {
        let mut files = FileViewer::default();
        let mut logos = LogoAtlas::new(ctx, Vec::new());
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(360.0, 700.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            draw(ui, ws, config, sidebar, &mut files, &mut logos, false);
        });
        out.textures_delta.clear();
    }

    /// Secondary click goes through the row widget egui already hit-tested, not a direct menu call.
    #[test]
    fn right_click_on_the_session_row_opens_the_menu_and_pins() {
        let ctx = egui::Context::default();
        let mut sidebar = SidebarState::default();
        let mut ws = empty_workspace();
        ws.tabs.push(sample_tab(7, "Alpha"));
        let mut config = Config::default();
        sidebar.expanded_projects.push(project_group_key(&ws.tabs[0].project_key));
        sidebar_frame(&ctx, &mut ws, &mut config, &mut sidebar, Vec::new());
        let row_id = egui::Id::unique(("session_row", 7u64));
        let rect = ctx
            .read_response(row_id)
            .expect("session row widget")
            .rect;
        let pos = rect.center();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        sidebar_frame(
            &ctx,
            &mut ws,
            &mut config,
            &mut sidebar,
            vec![egui::Event::PointerMoved(pos)],
        );
        sidebar_frame(
            &ctx,
            &mut ws,
            &mut config,
            &mut sidebar,
            vec![button(true)],
        );
        sidebar_frame(
            &ctx,
            &mut ws,
            &mut config,
            &mut sidebar,
            vec![button(false)],
        );
        let popup_id = row_id.with("popup");
        assert!(
            egui::Popup::is_id_open(&ctx, popup_id),
            "right-click opens the session menu"
        );
        for _ in 0..4 {
            sidebar_frame(&ctx, &mut ws, &mut config, &mut sidebar, Vec::new());
        }
        assert!(
            egui::Popup::is_id_open(&ctx, popup_id),
            "menu stays open after the sizing frame"
        );
        let menu = ctx.read_response(popup_id).expect("menu area").rect;
        assert!(
            menu.width() < 220.0,
            "menu stays a menu, not the window (got {menu:?})"
        );
        // Menu rows have auto ids: Pin is the second row below the frame's inner pad.
        let pin_at = egui::pos2(
            menu.center().x,
            menu.top() + ui_theme::POPUP_INNER_PAD + ui_theme::MENU_ROW_H * 1.5,
        );
        let click = |pressed| egui::Event::PointerButton {
            pos: pin_at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        sidebar_frame(
            &ctx,
            &mut ws,
            &mut config,
            &mut sidebar,
            vec![egui::Event::PointerMoved(pin_at)],
        );
        sidebar_frame(
            &ctx,
            &mut ws,
            &mut config,
            &mut sidebar,
            vec![click(true)],
        );
        sidebar_frame(
            &ctx,
            &mut ws,
            &mut config,
            &mut sidebar,
            vec![click(false)],
        );
        assert!(
            ws.tabs[0].pinned,
            "Pin from the menu pins the session (rename={:?} menu={menu:?})",
            sidebar.rename_idx
        );
    }

    #[test]
    fn groups_are_the_project_folder_name_never_other() {
        assert_eq!(project_group_key(r"C:\dev\Ankar"), "Ankar");
        assert_eq!(project_group_key(r"C:\Users\Matias\code\OLAP"), "OLAP");
        assert_eq!(project_group_key(r"C:\Users\Matias"), "Matias");
        assert_eq!(project_group_key(r"C:\"), "C:");
        assert_eq!(project_group_key("(no project)"), "C:");
        assert_eq!(project_group_key(""), "C:");
    }

    #[test]
    fn visible_history_caps_at_five_then_expands_and_groups_correctly() {
        use crate::agent_history::{AgentSession, HistoryAgent};
        let ws = crate::layout::tests::bare(&[("Shell", false)]);
        let sessions: Vec<AgentSession> = (0..7)
            .map(|i| AgentSession {
                agent: HistoryAgent::OpenCode,
                id: format!("ses_{i}"),
                title: format!("Session {i}"),
                has_title: true,
                cwd: PathBuf::from(r"C:\dev\Ankar"),
                group_key: if i == 6 { "Other".into() } else { "Ankar".into() },
                updated_ms: 1000 - i as i64,
                active_pids: Vec::new(),
            })
            .collect();
        let (five, has_more) = visible_history_for_group(&sessions, &ws, "Ankar", false);
        assert_eq!(five.len(), 5);
        assert!(has_more);
        let (all, has_more_all) = visible_history_for_group(&sessions, &ws, "Ankar", true);
        assert_eq!(all.len(), 6);
        assert!(has_more_all);
        let (other, other_more) = visible_history_for_group(&sessions, &ws, "Other", false);
        assert_eq!(other.len(), 1);
        assert!(!other_more);
    }

    #[test]
    fn history_labels_are_localized_en_and_es() {
        use crate::i18n::Language;
        assert_eq!(t(Language::En, Key::PreviousSessions), "Previous");
        assert_eq!(t(Language::Es, Key::PreviousSessions), "Anteriores");
        assert_eq!(t(Language::En, Key::ViewAll), "View all");
        assert_eq!(t(Language::Es, Key::ViewAll), "Ver todas");
        assert_eq!(t(Language::En, Key::ViewLess), "View less");
        assert_eq!(t(Language::Es, Key::ViewLess), "Ver menos");
        assert_eq!(t(Language::En, Key::LoadingEllipsis), "Loading…");
        assert_eq!(t(Language::Es, Key::LoadingEllipsis), "Cargando…");
        assert_eq!(t(Language::En, Key::NoPreviousSessions), "No previous sessions");
        assert_eq!(t(Language::Es, Key::NoPreviousSessions), "Sin sesiones anteriores");
    }

    #[test]
    fn open_history_session_is_hidden_and_double_click_guard_finds_it() {
        use crate::agent_history::{AgentSession, HistoryAgent};
        let mut ws = crate::layout::tests::bare(&[("fix claude parser", false)]);
        ws.tabs[0].agent = Some("opencode".into());
        ws.tabs[0].resumed_session_id = Some("ses_1234567890abcdefghijklmnop".into());

        let same = AgentSession {
            agent: HistoryAgent::OpenCode,
            id: "ses_1234567890abcdefghijklmnop".into(),
            title: "fix claude parser".into(),
            has_title: true,
            cwd: PathBuf::from(r"C:\dev\Ankar"),
            group_key: "Ankar".into(),
            updated_ms: 1000,
            active_pids: Vec::new(),
        };
        let other_agent = AgentSession {
            agent: HistoryAgent::Copilot,
            id: "ses_1234567890abcdefghijklmnop".into(),
            title: "Other".into(),
            has_title: true,
            cwd: PathBuf::from(r"C:\dev\Ankar"),
            group_key: "Ankar".into(),
            updated_ms: 900,
            active_pids: Vec::new(),
        };
        assert_eq!(find_open_history_tab(&ws, &same), Some(0));
        assert_eq!(find_open_history_tab(&ws, &other_agent), None);
        let list = [same, other_agent];
        let (vis, _) = visible_history_for_group(&list, &ws, "Ankar", true);
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].agent, HistoryAgent::Copilot);
    }

    #[test]
    fn switching_session_from_a_to_b_stops_matching_a() {
        use crate::agent_history::{AgentSession, HistoryAgent};
        let mut ws = crate::layout::tests::bare(&[("Antigravity", false)]);
        ws.tabs[0].agent = Some("antigravity".into());
        ws.tabs[0].resumed_session_id = Some("id-a".into());
        let sess_a = AgentSession {
            agent: HistoryAgent::Antigravity,
            id: "id-a".into(),
            title: "Old work".into(),
            has_title: true,
            cwd: PathBuf::from(r"C:\dev\Ankar"),
            group_key: "Ankar".into(),
            updated_ms: 1000,
            active_pids: vec![],
        };
        let sess_b = AgentSession {
            agent: HistoryAgent::Antigravity,
            id: "id-b".into(),
            title: "New work".into(),
            has_title: true,
            cwd: PathBuf::from(r"C:\dev\Ankar"),
            group_key: "Ankar".into(),
            updated_ms: 2000,
            active_pids: vec![],
        };
        assert_eq!(find_open_history_tab(&ws, &sess_a), Some(0));
        assert_eq!(find_open_history_tab(&ws, &sess_b), None);

        // After /new confirms B, tab moves to B and A is no longer matched (appears in Previous).
        ws.tabs[0].resumed_session_id = Some("id-b".into());
        assert_eq!(find_open_history_tab(&ws, &sess_a), None);
        assert_eq!(find_open_history_tab(&ws, &sess_b), Some(0));
        let list = [sess_a, sess_b];
        let (vis, _) = visible_history_for_group(&list, &ws, "Ankar", true);
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].id, "id-a");
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths_differing_in_case_or_slashes_merge_into_one_group_and_share_history() {
        use crate::agent_history::{AgentSession, HistoryAgent};
        let mut ws = crate::layout::tests::bare(&[("lower", false), ("upper", false)]);
        ws.tabs[0].project_key = "c:/programacion/terminal/".into();
        ws.tabs[1].project_key = r"C:\Programacion\Terminal".into();
        ws.tabs[1].agent = Some("antigravity".into());
        ws.tabs[1].resumed_session_id = Some("id-open".into());

        let groups = group_project_tabs(&ws.tabs, [0, 1]);
        assert_eq!(groups.len(), 1);
        let (gid, (label, indices)) = groups.iter().next().unwrap();
        assert_eq!(gid, "terminal");
        assert_eq!(label, "Terminal");
        assert_eq!(indices, &[0, 1]);

        let mut sidebar = SidebarState::default();
        set_project_expanded(&mut sidebar, &mut ws, "Terminal", true);
        assert!(sidebar
            .expanded_projects
            .iter()
            .any(|g| same_project_group(g, "terminal")));
        set_project_expanded(&mut sidebar, &mut ws, "terminal", false);
        assert!(sidebar.expanded_projects.is_empty());

        let sessions = vec![
            AgentSession {
                agent: HistoryAgent::Antigravity,
                id: "id-open".into(),
                title: "Open".into(),
                has_title: true,
                cwd: PathBuf::from("c:/programacion/terminal"),
                group_key: "terminal".into(),
                updated_ms: 2000,
                active_pids: vec![],
            },
            AgentSession {
                agent: HistoryAgent::Antigravity,
                id: "id-prev".into(),
                title: "Previous".into(),
                has_title: true,
                cwd: PathBuf::from(r"C:\Programacion\Terminal"),
                group_key: "Terminal".into(),
                updated_ms: 1000,
                active_pids: vec![],
            },
        ];
        let (vis_lower, _) = visible_history_for_group(&sessions, &ws, "terminal", true);
        let (vis_upper, _) = visible_history_for_group(&sessions, &ws, "Terminal", true);
        assert_eq!(vis_lower.len(), 1);
        assert_eq!(vis_lower[0].id, "id-prev");
        assert_eq!(vis_upper.len(), 1);
        assert_eq!(vis_upper[0].id, "id-prev");
    }

    #[test]
    fn collapsed_project_groups_tracks_unexpanded_projects() {
        let mut ws = crate::layout::tests::bare(&[("a", false), ("b", false), ("p", true)]);
        ws.tabs[0].project_key = r"C:\Work\Alpha".into();
        ws.tabs[1].project_key = r"C:\Work\Beta".into();
        ws.tabs[2].project_key = r"C:\Work\Pinned".into();
        assert_eq!(collapsed_project_groups(&ws, &[]), vec!["Alpha", "Beta", "Pinned"]);
        assert_eq!(collapsed_project_groups(&ws, &["alpha".into()]), vec!["Beta", "Pinned"]);
        assert!(collapsed_project_groups(&ws, &["Alpha".into(), "Beta".into(), "Pinned".into()]).is_empty());
    }

    #[test]
    fn pinned_session_stays_inside_its_project_with_red_pin_and_no_pinned_section() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut ws = empty_workspace();
        let mut t1 = sample_tab(1, "Unpinned Alpha");
        t1.project_key = r"C:\Work\Alpha".into();
        let mut t2 = sample_tab(2, "Pinned Alpha");
        t2.project_key = r"C:\Work\Alpha".into();
        t2.pinned = true;
        ws.tabs.push(t1);
        ws.tabs.push(t2);
        ws.active_tab = 0;

        let mut cfg = Config {
            language: crate::i18n::Language::Es,
            ..Config::default()
        };
        let mut sidebar = SidebarState::default();
        sidebar.expanded_projects.push("Alpha".into());
        let mut files = FileViewer::default();
        let mut logos = LogoAtlas::new(&ctx, Vec::new());

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(300.0, 700.0))),
            focused: true,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            draw(ui, &mut ws, &mut cfg, &mut sidebar, &mut files, &mut logos, false);
        });
        out.textures_delta.clear();

        let pin_glyph = Icon::Pin.codepoint().to_string();
        let mut saw_fijadas = false;
        let mut pinned_y = None;
        let mut unpinned_y = None;
        let mut project_y = None;
        let mut saw_red_pin = false;
        for clipped in &out.shapes {
            if let egui::Shape::Text(ts) = &clipped.shape {
                let text = ts.galley.text();
                if text == "FIJADAS" || text == "PINNED" {
                    saw_fijadas = true;
                }
                if text == "Alpha" {
                    project_y = Some(ts.pos.y);
                }
                if text == "Pinned Alpha" {
                    pinned_y = Some(ts.pos.y);
                }
                if text == "Unpinned Alpha" {
                    unpinned_y = Some(ts.pos.y);
                }
                if text == pin_glyph && ts.override_text_color.or_else(|| ts.galley.rows.first().and_then(|r| r.glyphs.first().map(|_| ts.galley.job.sections.first().map(|s| s.format.color))).flatten()) == Some(ui_theme::NEEDS) {
                    saw_red_pin = true;
                }
            }
        }
        assert!(!saw_fijadas, "separate FIJADAS/PINNED section must not render");
        let (py, pin_y, unpin_y) = (
            project_y.expect("project row rendered"),
            pinned_y.expect("pinned session rendered inside project"),
            unpinned_y.expect("unpinned session rendered inside project"),
        );
        assert!(pin_y > py, "pinned session sits below its project header");
        assert!(pin_y < unpin_y, "pinned session sorts first within its project");
        assert!(saw_red_pin, "pinned session paints a red pin marker");
    }

    #[test]
    fn strip_launchers_hides_when_toggled_off_or_all_disabled() {
        let mut cfg = Config::default();
        assert!(!strip_launchers(&cfg).is_empty());
        cfg.show_launchers = false;
        assert!(strip_launchers(&cfg).is_empty());
        cfg.show_launchers = true;
        let disabled = cfg.launchers[0].name.clone();
        cfg.launchers[0].enabled = false;
        let kept_list = strip_launchers(&cfg);
        let kept: Vec<&str> = kept_list.iter().map(|l| l.name.as_str()).collect();
        assert!(!kept.contains(&disabled.as_str()));
        for l in &mut cfg.launchers {
            l.enabled = false;
        }
        assert!(strip_launchers(&cfg).is_empty());
    }

    #[test]
    fn e2e_sidebar_draw_hides_launchers_with_zero_gap_and_omits_disabled_pills() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut ws = empty_workspace();
        ws.tabs.push(sample_tab(1, "Alpha"));
        let mut sidebar = SidebarState::default();
        let mut files = FileViewer::default();
        let mut logos = LogoAtlas::new(&ctx, Vec::new());

        let mut texts_for = |cfg: &mut Config| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(300.0, 700.0))),
                focused: true,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                draw(ui, &mut ws, cfg, &mut sidebar, &mut files, &mut logos, false);
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(ts) => Some(ts.galley.job.text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        let mut hidden_cfg = Config {
            show_launchers: false,
            ..Config::default()
        };
        let hidden_texts = texts_for(&mut hidden_cfg);
        assert_eq!(launcher_block_height(0), 0.0);
        for l in &hidden_cfg.launchers {
            assert!(!hidden_texts.iter().any(|t| t == &l.name), "hidden launcher {:?} painted", l.name);
        }

        let mut partial_cfg = Config::default();
        let disabled = partial_cfg.launchers[0].name.clone();
        let enabled = partial_cfg.launchers[1].name.clone();
        partial_cfg.launchers[0].enabled = false;
        let partial_texts = texts_for(&mut partial_cfg);
        assert!(!partial_texts.iter().any(|t| t == &disabled), "disabled launcher painted");
        assert!(partial_texts.iter().any(|t| t == &enabled), "enabled launcher missing");
    }

    #[test]
    fn e2e_sidebar_unfocused_and_minimized_do_not_repaint_quickly() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut ws = empty_workspace();
        let mut tab = sample_tab(1, "Worker");
        tab.status = SessionStatus::Active;
        ws.tabs.push(tab);
        let mut cfg = Config::default();
        let mut sidebar = SidebarState::default();
        let mut files = FileViewer::default();
        let mut logos = LogoAtlas::new(&ctx, Vec::new());

        for (focused, size) in [
            (false, Vec2::new(300.0, 700.0)),
            (true, Vec2::ZERO),
        ] {
            let mut delay = Duration::ZERO;
            for _ in 0..3 {
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                    focused,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    draw(ui, &mut ws, &mut cfg, &mut sidebar, &mut files, &mut logos, false);
                });
                out.textures_delta.clear();
                delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            assert!(
                delay >= Duration::from_secs(5),
                "focused={focused} size={size:?} scheduled repaint_delay={delay:?}"
            );
        }
    }
}
