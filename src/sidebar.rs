use crate::config::Config;
use crate::dir_picker::{DirPicker, DirPickerChoice};
use crate::dotmatrix;
use crate::footer::{measure_status_label, paint_status_label, session_status_label};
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
use std::collections::BTreeMap;
use std::path::Path;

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
            let profile = workspace.profile_by_id(&config.default_shell);
            let _ = workspace.open_tab(ctx, &profile, Some(cwd));
        }
        FileTreeSpawn::Launcher { index, cwd } => {
            if let Some(launcher) = config.launchers.get(index) {
                let _ = launchers::run_launcher(ctx, workspace, launcher, Some(cwd));
            }
        }
    }
}

/// Sessions | Files icon row at the top of the sidebar.
const SWITCH_ROW_H: f32 = 34.0;
const ROW_H: f32 = 40.0;
/// Session row: status dot centre is this far from the right edge.
const STATUS_INSET: f32 = 12.0;
/// Gap between the time label and the status dot.
const STATUS_GAP: f32 = 8.0;
/// Space under the Sessions/Files switch before the search row.
const TOP_GAP: f32 = 8.0;
const SEARCH_H: f32 = 30.0;
const BLOCK_GAP: f32 = 6.0;
const FILTER_H: f32 = 26.0;
const SECTION_H: f32 = 20.0;
/// Gap between filter pills. [`fit_pills`] uses the same value.
const PILL_GAP: f32 = 6.0;
const PILL_PAD: f32 = 16.0;
/// Dot pitch for section titles: 7 rows × pitch = 16 px.
const SECTION_DOT: f32 = 16.0 / 7.0;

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

/// Y of the session list when the filter bar occupies `filter_rows` (at least one).
fn sessions_list_top(filter_rows: usize) -> f32 {
    let n = filter_rows.max(1) as f32;
    let filters = n * FILTER_H + (n - 1.0) * PILL_GAP;
    SWITCH_ROW_H + TOP_GAP + SEARCH_H + BLOCK_GAP + filters + BLOCK_GAP + SECTION_H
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

/// Time sits left of the status dot; on hover archive and pin sit just left of the time.
fn row_layout(row: Rect, time_w: f32) -> RowLayout {
    let mid = row.center().y;
    let status_center = egui::pos2(row.right() - STATUS_INSET, mid);
    let time_right = status_center.x - STATUS_GAP;
    let archive_x = time_right - time_w - 6.0 - 9.0;
    RowLayout {
        icon_y: mid,
        title_y: mid - 8.33,
        sub_y: mid + 8.33,
        time_right,
        status_center,
        archive_x,
        pin_x: archive_x - 20.0,
    }
}
/// The sidebar toggle: 28 px hit area, white icon, a subtle box while the sidebar is open.
pub fn sidebar_toggle(ui: &mut Ui, rect: Rect, open: bool, lang: crate::i18n::Language) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with("sidebar_toggle"), Sense::click());
    let fill = if open {
        ui_theme::TOGGLE_OPEN_BG
    } else if resp.hovered() {
        ui_theme::HOVER
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_ROW), fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        Icon::PanelLeft.codepoint().to_string(),
        FontId::new(15.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
        Color32::WHITE,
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
    pub new_session_picker: DirPicker,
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
            new_session_picker: DirPicker::default(),
        }
    }
}

pub fn draw(
    ui: &mut Ui,
    workspace: &mut Workspace,
    config: &mut Config,
    sidebar: &mut SidebarState,
    files: &mut FileViewer,
    logos: &mut LogoAtlas,
    allow_config_save: bool,
) {
    let sidebar_rect = ui.max_rect();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let painter = ui.painter().clone();
    let panel = sidebar_rect.shrink2(Vec2::splat(ui_theme::CHROME_INSET));
    painter.rect(
        panel,
        CornerRadius::same(ui_theme::RADIUS_CARD),
        ui_theme::SIDEBAR_BG,
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    // midterm footer: launchers y 951–974, archived baseline 1016 in 1033 window → ~92 / ~46 from bottom.
    let divider_launcher_y = sidebar_rect.bottom() - 92.0;
    let divider_archived_y = sidebar_rect.bottom() - 46.0;
    let mut activate = None;
    let mut archive_idx = None;
    let mut close_idx = None;
    let mut toggle_pin_session = None;
    let mut new_session = false;
    let mut toggle_session_folder_picker = false;
    let mut restore = None;
    let mut forget = None;
    let mut toggle_group: Option<String> = None;
    let mut start_rename: Option<usize> = None;

    // --- Sessions | Files icon switch, at the top (the toggle lives in the tab bar above) ---
    let (row, _) = ui.allocate_exact_size(Vec2::new(sidebar_rect.width(), SWITCH_ROW_H), Sense::hover());
    let views = [
        (SidebarView::Sessions, Icon::Terminal, t(config.language, Key::Sessions)),
        (SidebarView::Files, Icon::File, t(config.language, Key::FilesChord)),
    ];
    for (i, (view, icon, tip)) in views.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            egui::pos2(row.left() + 8.0 + i as f32 * 30.0, row.center().y - 12.0),
            Vec2::new(28.0, 24.0),
        );
        let resp = ui
            .interact(rect, ui.scope_id().with(("view", i)), Sense::click())
            .on_hover_text(tip);
        let on = sidebar.view == view;
        if on || resp.hovered() {
            let fill = if on { ui_theme::SEGMENT_ACTIVE } else { ui_theme::ROW_HOVER };
            painter.rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_KBD), fill);
        }
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon.codepoint().to_string(),
            FontId::new(15.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
            if on { ui_theme::TEXT } else { ui_theme::TEXT_MUTED },
        );
        ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
        if resp.clicked() {
            sidebar.view = view;
        }
    }
    // Files view: the close X sits in this row, at the right edge, and hides the sidebar.
    if sidebar.view == SidebarView::Files {
        let close_rect = Rect::from_center_size(
            egui::pos2(row.right() - 18.0, row.center().y),
            Vec2::splat(22.0),
        );
        let close = ui
            .interact(close_rect, ui.scope_id().with("files_close"), Sense::click())
            .on_hover_text(t(config.language, Key::HideSidebarChord));
        if close.hovered() {
            painter.rect_filled(close_rect, CornerRadius::same(ui_theme::RADIUS_KBD), ui_theme::HOVER);
        }
        painter.text(
            close_rect.center(),
            Align2::CENTER_CENTER,
            Icon::X.codepoint().to_string(),
            FontId::new(12.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
            ui_theme::TEXT_MUTED,
        );
        ui_theme::paint_focus_if_keyboard(ui.painter(), &close);
        if close.clicked() {
            sidebar.show = false;
        }
    }
    painter.hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, ui_theme::SIDEBAR_DIVIDER));

    if sidebar.view == SidebarView::Files {
        let area = Rect::from_min_max(
            egui::pos2(row.left() + 10.0, row.bottom() + 4.0),
            egui::pos2(sidebar_rect.right() - 8.0, sidebar_rect.bottom() - 8.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        child.set_clip_rect(area);
        child.spacing_mut().item_spacing = ui.ctx().global_style().spacing.item_spacing;
        let launcher_names: Vec<&str> = config.launchers.iter().map(|l| l.name.as_str()).collect();
        if let Some(spawn) = files.draw(&mut child, &launcher_names, config.language) {
            spawn_from_tree(ui.ctx(), workspace, config, spawn);
        }
        return;
    }
    // Search and new-session share one row. The chord stays on the + tooltip.
    ui.add_space(TOP_GAP);
    let row = ui.available_rect_before_wrap();
    let (search_row, _) = ui.allocate_exact_size(Vec2::new(row.width(), SEARCH_H), Sense::hover());
    let side = 6.0;
    let plus_w = 28.0_f32.min((search_row.width() - side * 2.0).max(0.0));
    let plus_rect = Rect::from_min_size(
        egui::pos2(search_row.right() - side - plus_w, search_row.top()),
        Vec2::new(plus_w, SEARCH_H),
    );
    let search_right = (plus_rect.left() - PILL_GAP).max(search_row.left() + side);
    let search_rect = Rect::from_min_max(
        egui::pos2(search_row.left() + side, search_row.top()),
        egui::pos2(search_right, search_row.top() + SEARCH_H),
    );

    painter.rect(
        search_rect,
        CornerRadius::same(ui_theme::RADIUS_ROW),
        ui_theme::INPUT_BG,
        Stroke::new(1.0, ui_theme::INPUT_BORDER),
        egui::StrokeKind::Inside,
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
    resp.on_hover_text(format!("{} (Ctrl+Shift+L)", t(config.language, Key::FocusSessionSearch)));

    let plus = ui
        .interact(plus_rect, search_field_id().with("new_session"), Sense::click())
        .on_hover_text(t(config.language, Key::NewTabChord));
    let plus_fill = if plus.hovered() { ui_theme::ROW_HOVER } else { ui_theme::BUTTON_BG };
    painter.rect(
        plus_rect,
        CornerRadius::same(ui_theme::RADIUS_PILL),
        plus_fill,
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    painter.text(
        plus_rect.center(),
        Align2::CENTER_CENTER,
        "+",
        FontId::new(16.0, FontFamily::Proportional),
        ui_theme::TEXT,
    );
    ui_theme::paint_focus_if_keyboard(ui.painter(), &plus);
    if plus.clicked() {
        new_session = true;
    }
    plus.context_menu(|ui| {
        if ui.button(t(config.language, Key::NewSessionInFolder)).clicked() {
            toggle_session_folder_picker = true;
            ui.close();
        }
    });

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

    let filter_rows = draw_filter_bar(ui, &mut sidebar.filter, n_all, n_waiting, n_working, config.language);
    ui.add_space(BLOCK_GAP);
    draw_section_title(ui, t(config.language, Key::Sessions));
    let list_top = sidebar_rect.top() + sessions_list_top(filter_rows);
    let scroll_h = (divider_launcher_y - list_top).max(0.0);

    // Collect filtered indices
    let q = sidebar.search.to_lowercase();
    let filter = sidebar.filter;
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut pinned: Vec<usize> = Vec::new();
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
        if tab.pinned {
            pinned.push(i);
        } else {
            let key = project_group_key(&tab.project_key);
            groups.entry(key).or_default().push(i);
        }
    }

    let list_rect = Rect::from_min_max(
        egui::pos2(sidebar_rect.left(), list_top),
        egui::pos2(sidebar_rect.right(), divider_launcher_y),
    );
    let slide = ui.ctx().animate_bool_with_time_and_easing(
        search_field_id().with("archived_slide"),
        sidebar.show_archived,
        0.15,
        egui::emath::easing::cubic_out,
    );
    if (sidebar.show_archived || slide > 0.0)
        && ui
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        sidebar.show_archived = false;
    }

    let _ = ui.allocate_exact_size(Vec2::new(list_rect.width(), scroll_h), Sense::hover());
    let shift = slide * list_rect.height();
    let sessions_rect = list_rect.translate(Vec2::new(0.0, -shift));
    ui.scope_builder(egui::UiBuilder::new().max_rect(sessions_rect), |ui| {
        ui.set_clip_rect(list_rect);
        egui::ScrollArea::vertical()
            .id_salt("sidebar_sessions")
            .max_height(list_rect.height())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !pinned.is_empty() {
                    draw_group_header(ui, t(config.language, Key::Pinned), false, false, || {});
                    for i in &pinned {
                        draw_session_row(
                            ui,
                            workspace,
                            config,
                            sidebar,
                            logos,
                            *i,
                            &mut activate,
                            &mut archive_idx,
                            &mut close_idx,
                            &mut toggle_pin_session,
                            &mut start_rename,
                        );
                    }
                }

                let mut keys: Vec<String> = groups.keys().cloned().collect();
                keys.sort_by(|a, b| {
                    let ap = config.pinned_projects.iter().any(|p| p == a);
                    let bp = config.pinned_projects.iter().any(|p| p == b);
                    match (ap, bp) {
                        (true, false) => std::cmp::Ordering::Less,
                        (false, true) => std::cmp::Ordering::Greater,
                        _ => a.cmp(b),
                    }
                });

                for key in keys {
                    let indices = groups.get(&key).cloned().unwrap_or_default();
                    let display = key.clone();
                    let collapsed = config.collapsed_groups.iter().any(|g| g == &key);
                    let key_clone = key.clone();
                    draw_group_header(ui, &display, collapsed, true, || {
                        toggle_group = Some(key_clone.clone());
                    });
                    if collapsed {
                        continue;
                    }
                    let mut ordered = indices;
                    ordered.sort_by_key(|i| !workspace.tabs[*i].pinned);
                    for i in ordered {
                        draw_session_row(
                            ui,
                            workspace,
                            config,
                            sidebar,
                            logos,
                            i,
                            &mut activate,
                            &mut archive_idx,
                            &mut close_idx,
                            &mut toggle_pin_session,
                            &mut start_rename,
                        );
                    }
                }
            });
    });

    if slide > 0.0 {
        let drawer_h = slide * list_rect.height();
        let drawer_rect = Rect::from_min_max(
            egui::pos2(list_rect.left(), list_rect.bottom() - drawer_h),
            list_rect.right_bottom(),
        );
        draw_archived_drawer(
            ui,
            drawer_rect,
            list_rect,
            sidebar,
            config,
            &mut restore,
            &mut forget,
        );
    }

    // --- Footer (absolute y from sidebar_rect) ---
    painter.hline(
        sidebar_rect.x_range(),
        divider_launcher_y,
        Stroke::new(1.0, ui_theme::SIDEBAR_DIVIDER),
    );
    painter.hline(
        sidebar_rect.x_range(),
        divider_archived_y,
        Stroke::new(1.0, ui_theme::SIDEBAR_DIVIDER),
    );

    let launcher_rect = Rect::from_min_max(
        egui::pos2(sidebar_rect.left(), divider_launcher_y + 1.0),
        egui::pos2(sidebar_rect.right(), divider_archived_y - 1.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(launcher_rect), |ui| {
        ui.set_clip_rect(launcher_rect);
        ui.set_width(ui.available_width());
        let launchers = config.launchers.clone();
        let cwd = workspace.active_tab().and_then(|t| t.cwd.clone());
        let n = launchers.len();
        if n == 0 {
            return;
        }
        let pad = 8.0;
        let avail = (launcher_rect.width() - pad * 2.0).max(1.0);
        let n_f = n as f32;
        let gap = 4.0_f32.min(avail / (n_f * 4.0));
        let slot_w = ((avail - gap * (n_f - 1.0)) / n_f).max(1.0);
        let side = slot_w.min(launcher_rect.height() - 6.0).clamp(1.0, 28.0);
        let y_center = launcher_rect.center().y;
        let mut x = launcher_rect.left() + pad;
        for launcher in &launchers {
            let btn_rect = Rect::from_center_size(
                egui::pos2(x + slot_w * 0.5, y_center),
                Vec2::splat(side),
            );
            let installed = logos.is_installed(&launcher.command);
            let resp = ui
                .interact(btn_rect, ui.scope_id().with(&launcher.name), Sense::click())
                .on_hover_text(logos.launcher_tooltip(
                    &launcher.name,
                    &launcher.command,
                    &launcher.args,
                ));
            ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
            paint_launcher_button(ui, btn_rect, launcher, installed, resp.hovered());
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
            x += slot_w + gap;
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
        let (arch_row, arch_resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
        {
            let painter = ui.painter();
            let l = row_layout(arch_row, 0.0);
            let text_left = arch_row.left() + 12.0;
            let text_w = (arch_row.right() - 10.0 - text_left).max(0.0);
            let title_font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
            let sub_font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
            if ui.rect_contains_pointer(arch_row) {
                let bg = Rect::from_min_max(
                    egui::pos2(arch_row.left() + 6.0, arch_row.top() + 1.0),
                    egui::pos2(arch_row.right() - 2.0, arch_row.bottom() - 1.0),
                );
                painter.rect_filled(bg, CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::ROW_HOVER);
            }
            let title = ellipsize(ui, t(config.language, Key::Archived), title_font.clone(), text_w);
            painter.text(
                egui::pos2(text_left, l.title_y),
                Align2::LEFT_CENTER,
                title,
                title_font,
                ui_theme::TEXT,
            );
            let sub = if arch_count == 0 {
                t(config.language, Key::NoArchivedSessions).to_string()
            } else {
                arch_count.to_string()
            };
            let sub = ellipsize(ui, &sub, sub_font.clone(), text_w);
            painter.text(
                egui::pos2(text_left, l.sub_y),
                Align2::LEFT_CENTER,
                sub,
                sub_font,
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
    if let Some(key) = toggle_group {
        if let Some(pos) = config.collapsed_groups.iter().position(|g| g == &key) {
            config.collapsed_groups.remove(pos);
        } else {
            config.collapsed_groups.push(key);
        }
        if allow_config_save {
            let _ = config.save();
        }
    }
    if new_session {
        let profile = workspace.profile_by_id(&config.default_shell);
        workspace.new_session(ui.ctx(), &profile);
    }
    if toggle_session_folder_picker {
        sidebar.new_session_picker.toggle_new_session();
    }
    if sidebar.new_session_picker.is_open() {
        let anchor = plus_rect.left_bottom() + Vec2::new(0.0, 4.0);
        let launcher_names: Vec<&str> = config.launchers.iter().map(|l| l.name.as_str()).collect();
        if let Some(DirPickerChoice::Spawn(spawn)) = sidebar
            .new_session_picker
            .show(ui.ctx(), anchor, plus_rect, None, &launcher_names, config.language)
        {
            spawn_from_tree(ui.ctx(), workspace, config, spawn);
        }
    }
    if let Some(i) = start_rename {
        if let Some(tab) = workspace.tabs.get(i) {
            sidebar.rename_idx = Some(i);
            sidebar.rename_buf = tab.session_name.clone();
            sidebar.rename_just_started = true;
            sidebar.rename_finished = None;
        }
    }
    if let Some(i) = activate {
        workspace.active_tab = i;
        workspace.showing_home = false;
    }
    if let Some(i) = close_idx {
        workspace.close_tab(i);
    }
    if let Some(i) = toggle_pin_session {
        workspace.toggle_pin(i, &mut config.pinned_sessions);
        if allow_config_save {
            let _ = config.save();
        }
    }
    if let Some(i) = archive_idx {
        if i < workspace.tabs.len() {
            let tab = workspace.tabs.remove(i);
            sidebar.archived.push(ArchivedSession {
                name: tab.session_name,
                profile_id: tab.profile_id,
                cwd: tab.cwd,
                command: tab.command,
                program: tab.program,
                args: tab.args,
            });
            if workspace.active_tab >= workspace.tabs.len() && !workspace.tabs.is_empty() {
                workspace.active_tab = workspace.tabs.len() - 1;
            } else if i < workspace.active_tab {
                workspace.active_tab = workspace.active_tab.saturating_sub(1);
            }
            workspace.focus_home_if_no_tabs();
            workspace.mark_dirty();
            let _ = persist::save_workspace(workspace, &sidebar.archived);
            workspace.dirty = false;
            workspace.skip_save_until_dirty = false;
        }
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
                    tab.session_name = sidebar.rename_buf.trim().to_string();
                    tab.title = tab.session_name.clone();
                    workspace.mark_dirty();
                }
            }
        }
        sidebar.rename_idx = None;
    }
}

fn matches_filter(status: SessionStatus, filter: SessionFilter) -> bool {
    match filter {
        SessionFilter::All => true,
        SessionFilter::Waiting => status == SessionStatus::Waiting,
        SessionFilter::Working => status == SessionStatus::Active,
    }
}

/// Sidebar group of a session: the last folder of its project path (git root, else cwd);
/// a drive root is its drive (`C:\` -> `C:`).
fn project_group_key(project_key: &str) -> String {
    if project_key.is_empty() || project_key == "(no project)" {
        return "C:".into();
    }
    let path = Path::new(project_key);
    if let Some(name) = path.file_name() {
        return name.to_string_lossy().into_owned();
    }
    match path.components().next() {
        Some(std::path::Component::Prefix(p)) => p.as_os_str().to_string_lossy().into_owned(),
        _ => "C:".into(),
    }
}

fn draw_filter_bar(
    ui: &mut Ui,
    filter: &mut SessionFilter,
    n_all: usize,
    n_waiting: usize,
    n_working: usize,
    lang: crate::i18n::Language,
) -> usize {
    let specs = [
        (SessionFilter::All, t(lang, Key::All), n_all),
        (SessionFilter::Waiting, t(lang, Key::Waiting), n_waiting),
        (SessionFilter::Working, t(lang, Key::Working), n_working),
    ];
    let font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let width_of = |label: &str| -> f32 {
        let g = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), ui_theme::TEXT);
        g.size().x + PILL_PAD
    };
    let pill_w = |(filter, name, n): &(SessionFilter, &str, usize)| -> f32 {
        match filter {
            SessionFilter::All => width_of(&format!("{name} {n}")),
            SessionFilter::Waiting | SessionFilter::Working => {
                let upper = match filter {
                    SessionFilter::Waiting => t(lang, Key::Waiting).to_uppercase(),
                    SessionFilter::Working => t(lang, Key::Working).to_uppercase(),
                    SessionFilter::All => unreachable!(),
                };
                let count_s = format!(" {n}");
                measure_status_label(&upper).x
                    + ui
                        .painter()
                        .layout_no_wrap(count_s, font.clone(), ui_theme::TEXT)
                        .size()
                        .x
                    + PILL_PAD
            }
        }
    };
    let full: Vec<String> = specs.iter().map(|(_, name, n)| format!("{name} {n}")).collect();
    let counts: Vec<String> = specs.iter().map(|(_, _, n)| n.to_string()).collect();
    let row = ui.available_rect_before_wrap();
    let available = (row.width() - 12.0).max(0.0);
    let full_w: Vec<f32> = specs.iter().map(pill_w).collect();
    let full_rows = fit_pills(&full_w, available);
    let collapse = full_rows.len() != 1 || full_rows.iter().any(|r| r.ellipsis);
    let labels = if collapse { &counts } else { &full };
    let widths: Vec<f32> = if collapse {
        specs.iter().map(|(_, _, n)| width_of(&n.to_string())).collect()
    } else {
        specs.iter().map(pill_w).collect()
    };
    let rows = if collapse { fit_pills(&widths, available) } else { full_rows };
    let n_rows = rows.len().max(1);
    let bar_h = n_rows as f32 * FILTER_H + (n_rows - 1) as f32 * PILL_GAP;
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(row.width(), bar_h), Sense::hover());
    let left = row_rect.left() + 6.0;
    let painter = ui.painter();
    for (r_i, packed) in rows.iter().enumerate() {
        let mut x = left;
        let y = row_rect.top() + r_i as f32 * (FILTER_H + PILL_GAP);
        for &idx in &packed.indices {
            let natural = widths[idx];
            let w = if packed.ellipsis { available.max(1.0) } else { natural };
            let seg = Rect::from_min_size(egui::pos2(x, y), Vec2::new(w.min(available.max(1.0)), FILTER_H));
            let selected = *filter == specs[idx].0;
            painter.rect(
                seg,
                CornerRadius::same(ui_theme::RADIUS_PILL),
                if selected { ui_theme::SURFACE_2 } else { Color32::TRANSPARENT },
                Stroke::new(ui_theme::STROKE, ui_theme::CHIP_BORDER),
                egui::StrokeKind::Inside,
            );
            let resp = ui.interact(seg, ui.scope_id().with(("filter", idx)), Sense::click());
            if resp.clicked() {
                *filter = specs[idx].0;
            }
            let color = if selected { ui_theme::TEXT } else { ui_theme::TEXT_MUTED };
            if !collapse
                && matches!(specs[idx].0, SessionFilter::Waiting | SessionFilter::Working)
                && !packed.ellipsis
            {
                let upper = match specs[idx].0 {
                    SessionFilter::Waiting => t(lang, Key::Waiting).to_uppercase(),
                    SessionFilter::Working => t(lang, Key::Working).to_uppercase(),
                    SessionFilter::All => unreachable!(),
                };
                let count_s = specs[idx].2.to_string();
                let dm = measure_status_label(&upper);
                let count_w = painter
                    .layout_no_wrap(format!(" {count_s}"), font.clone(), color)
                    .size()
                    .x;
                let total = dm.x + count_w;
                let start = seg.center().x - total / 2.0;
                paint_status_label(
                    painter,
                    egui::pos2(start, seg.center().y - dm.y * 0.5),
                    &upper,
                    color,
                );
                painter.text(
                    egui::pos2(start + dm.x, seg.center().y),
                    Align2::LEFT_CENTER,
                    count_s,
                    font.clone(),
                    color,
                );
            } else {
                let shown = if packed.ellipsis {
                    ellipsize(ui, &labels[idx], font.clone(), (seg.width() - 12.0).max(0.0))
                } else {
                    labels[idx].clone()
                };
                painter.text(seg.center(), Align2::CENTER_CENTER, shown, font.clone(), color);
            }
            x += w + PILL_GAP;
        }
    }
    n_rows
}

fn draw_archived_drawer(
    ui: &mut Ui,
    drawer_rect: Rect,
    clip_rect: Rect,
    sidebar: &mut SidebarState,
    config: &Config,
    restore: &mut Option<usize>,
    forget: &mut Option<usize>,
) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(drawer_rect), |ui| {
        ui.set_clip_rect(clip_rect);
        ui.painter().rect(
            drawer_rect,
            CornerRadius::same(ui_theme::RADIUS_CARD),
            ui_theme::SIDEBAR_BG,
            Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
            egui::StrokeKind::Inside,
        );
        const HEADER_H: f32 = 34.0;
        let (header_rect, _) =
            ui.allocate_exact_size(Vec2::new(drawer_rect.width(), HEADER_H), Sense::hover());
        let arch_count = sidebar.archived.len();
        let heading = i18n::fill(
            config.language,
            Key::ArchivedHeading,
            "{n}",
            &arch_count.to_string(),
        );
        let painter = ui.painter();
        let y_mid = header_rect.center().y;
        painter.text(
            egui::pos2(header_rect.left() + 13.33, y_mid),
            Align2::LEFT_CENTER,
            heading,
            FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional),
            ui_theme::TEXT,
        );
        let close_rect = Rect::from_center_size(
            egui::pos2(header_rect.right() - 16.0, y_mid),
            Vec2::splat(22.0),
        );
        let close = ui
            .interact(
                close_rect,
                ui.scope_id().with("archived_drawer_close"),
                Sense::click(),
            )
            .on_hover_text(t(config.language, Key::CloseEsc));
        if close.hovered() {
            painter.rect_filled(
                close_rect,
                CornerRadius::same(ui_theme::RADIUS_KBD),
                ui_theme::ROW_HOVER,
            );
        }
        painter.text(
            close_rect.center(),
            Align2::CENTER_CENTER,
            Icon::ChevronDown.codepoint().to_string(),
            FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
            ui_theme::TEXT_MUTED,
        );
        ui_theme::paint_focus_if_keyboard(ui.painter(), &close);
        if close.clicked() {
            sidebar.show_archived = false;
        }
        painter.hline(
            header_rect.x_range(),
            header_rect.bottom() - 0.5,
            Stroke::new(1.0, ui_theme::SIDEBAR_DIVIDER),
        );

        let body_h = (drawer_rect.bottom() - header_rect.bottom()).max(0.0);
        if arch_count == 0 {
            let (empty_rect, _) =
                ui.allocate_exact_size(Vec2::new(drawer_rect.width(), body_h.max(ROW_H)), Sense::hover());
            ui.painter().text(
                empty_rect.center(),
                Align2::CENTER_CENTER,
                t(config.language, Key::NoArchivedSessions),
                FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional),
                ui_theme::TEXT_MUTED,
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("sidebar_archived")
            .max_height(body_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for i in 0..arch_count {
                    draw_archived_row(ui, sidebar, config, i, restore, forget);
                }
            });
    });
}

fn draw_archived_row(
    ui: &mut Ui,
    sidebar: &mut SidebarState,
    config: &Config,
    idx: usize,
    restore: &mut Option<usize>,
    forget: &mut Option<usize>,
) {
    let Some(arch) = sidebar.archived.get(idx) else {
        return;
    };
    let full = ui.available_rect_before_wrap();
    let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(full.width(), ROW_H), Sense::hover());
    let row_hovered = ui.rect_contains_pointer(row_rect);
    let title_font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let l = row_layout(row_rect, 48.0);
    let title_y = l.title_y;
    let text_left = row_rect.left() + 42.67;
    let title_end = if row_hovered {
        l.pin_x - 13.0
    } else {
        row_rect.right() - 14.0
    };
    let text_w = (title_end - text_left).max(40.0);
    let restore_r = Rect::from_center_size(egui::pos2(l.archive_x, title_y), Vec2::splat(18.0));
    let trash_r = Rect::from_center_size(egui::pos2(l.pin_x, title_y), Vec2::splat(18.0));

    {
        let painter = ui.painter();
        let bg = Rect::from_min_max(
            egui::pos2(row_rect.left() + 6.0, row_rect.top() + 1.0),
            egui::pos2(row_rect.right() - 2.0, row_rect.bottom() - 1.0),
        );
        if row_hovered {
            painter.rect_filled(bg, CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::ROW_HOVER);
        }
        painter.text(
            egui::pos2(row_rect.left() + 24.0, row_rect.center().y),
            Align2::CENTER_CENTER,
            Icon::Archive.codepoint().to_string(),
            FontId::new(16.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
            ui_theme::TEXT_MUTED,
        );
        let title = ellipsize(ui, &arch.name, title_font.clone(), text_w);
        painter.text(
            egui::pos2(text_left, title_y),
            Align2::LEFT_CENTER,
            title,
            title_font,
            ui_theme::TEXT,
        );
        if row_hovered || sidebar.confirm_delete == Some(idx) {
            if sidebar.confirm_delete == Some(idx) {
                let kbd = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
                painter.text(
                    restore_r.center(),
                    Align2::CENTER_CENTER,
                    t(config.language, Key::Yes),
                    kbd.clone(),
                    ui_theme::TEXT,
                );
                painter.text(
                    trash_r.center(),
                    Align2::CENTER_CENTER,
                    t(config.language, Key::No),
                    kbd.clone(),
                    ui_theme::TEXT,
                );
                painter.text(
                    egui::pos2(trash_r.left() - 8.0, title_y),
                    Align2::RIGHT_CENTER,
                    t(config.language, Key::DeleteAsk),
                    kbd,
                    ui_theme::TEXT_MUTED,
                );
            } else {
                painter.text(
                    restore_r.center(),
                    Align2::CENTER_CENTER,
                    Icon::ArchiveRestore.codepoint().to_string(),
                    FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                    ui_theme::TEXT_MUTED,
                );
                painter.text(
                    trash_r.center(),
                    Align2::CENTER_CENTER,
                    Icon::Trash2.codepoint().to_string(),
                    FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                    ui_theme::TEXT_MUTED,
                );
            }
        }
    }

    if row_hovered || sidebar.confirm_delete == Some(idx) {
        let sid = ui.scope_id().with(("arch_row", idx));
        if sidebar.confirm_delete == Some(idx) {
            if ui.interact(restore_r, sid.with("yes"), Sense::click()).clicked() {
                *forget = Some(idx);
                sidebar.confirm_delete = None;
            }
            if ui.interact(trash_r, sid.with("no"), Sense::click()).clicked() {
                sidebar.confirm_delete = None;
            }
        } else {
            let restore_btn = ui
                .interact(restore_r, sid.with("restore"), Sense::click())
                .on_hover_text(t(config.language, Key::Restore));
            let trash_btn = ui
                .interact(trash_r, sid.with("trash"), Sense::click())
                .on_hover_text(t(config.language, Key::Delete));
            ui_theme::paint_focus_if_keyboard(ui.painter(), &restore_btn);
            ui_theme::paint_focus_if_keyboard(ui.painter(), &trash_btn);
            if restore_btn.clicked() {
                *restore = Some(idx);
            }
            if trash_btn.clicked() {
                sidebar.confirm_delete = Some(idx);
            }
        }
    }
    let _ = resp;
}

fn draw_section_title(ui: &mut Ui, name: &str) {
    let row = ui.available_rect_before_wrap();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(row.width(), SECTION_H), Sense::hover());
    let x = rect.left() + 13.0;
    paint_matrix_label(ui, egui::pos2(x, rect.center().y), name, (rect.right() - x - 8.0).max(0.0));
}

fn draw_group_header(
    ui: &mut Ui,
    name: &str,
    collapsed: bool,
    interactive: bool,
    mut on_toggle: impl FnMut(),
) {
    let row = ui.available_rect_before_wrap();
    let (hdr_rect, resp) = ui.allocate_exact_size(Vec2::new(row.width(), SECTION_H), Sense::click());
    let painter = ui.painter();
    let mut x = hdr_rect.left() + 13.0;
    if interactive {
        let chev = if collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
        painter.text(
            egui::pos2(hdr_rect.left() + 4.0, hdr_rect.center().y),
            Align2::LEFT_CENTER,
            chev.codepoint().to_string(),
            FontId::new(12.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
            ui_theme::TEXT_FAINT,
        );
        x = hdr_rect.left() + 18.0;
    }
    paint_matrix_label(ui, egui::pos2(x, hdr_rect.center().y), name, (hdr_rect.right() - x - 8.0).max(0.0));
    if interactive && resp.clicked() {
        on_toggle();
    }
}

/// ASCII (after uppercasing) is dot-matrix. Anything else, including accents, stays in the UI font.
fn paint_matrix_label(ui: &Ui, center_left: egui::Pos2, text: &str, max_w: f32) {
    let upper: String = text.chars().map(|c| c.to_ascii_uppercase()).collect();
    let ascii = upper.chars().all(|c| {
        matches!(c, 'A'..='Z' | '0'..='9' | ':' | '.' | ',' | '-' | '/' | '%' | '+' | '!' | '?' | ' ')
    });
    if ascii {
        let shown = truncate_matrix(&upper, max_w);
        let h = dotmatrix::measure(&shown, SECTION_DOT).y;
        dotmatrix::paint(
            ui.painter(),
            egui::pos2(center_left.x, center_left.y - h * 0.5),
            &shown,
            SECTION_DOT,
            ui_theme::TEXT_FAINT,
        );
    } else {
        let font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
        let shown = ellipsize(ui, &upper, font.clone(), max_w);
        ui.painter().text(
            center_left,
            Align2::LEFT_CENTER,
            shown,
            font,
            ui_theme::TEXT_FAINT,
        );
    }
}

fn truncate_matrix(text: &str, max_w: f32) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    if dotmatrix::measure(text, SECTION_DOT).x <= max_w {
        return text.to_string();
    }
    let mut n = text.chars().count();
    while n > 0 {
        n -= 1;
        let s: String = text.chars().take(n).collect();
        if s.is_empty() || dotmatrix::measure(&s, SECTION_DOT).x <= max_w {
            return s;
        }
    }
    String::new()
}

#[allow(clippy::too_many_arguments)]
fn draw_session_row(
    ui: &mut Ui,
    workspace: &Workspace,
    config: &Config,
    sidebar: &mut SidebarState,
    logos: &mut LogoAtlas,
    idx: usize,
    activate: &mut Option<usize>,
    archive_idx: &mut Option<usize>,
    close_idx: &mut Option<usize>,
    toggle_pin: &mut Option<usize>,
    start_rename: &mut Option<usize>,
) {
    let Some(tab) = workspace.tabs.get(idx) else {
        return;
    };
    let selected = idx == workspace.active_tab;
    let (agent_icon, agent_color, logo_key) = crate::logos::agent_visual(tab, config);
    let logo_tex = logo_key.and_then(|k| logos.get(ui.ctx(), k, 18.0));
    let (status_sub, sub, sub_color) = subtitle_for(tab, config.language);

    let full = ui.available_rect_before_wrap();
    let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(full.width(), ROW_H), Sense::click());
    // Not `resp.hovered()`: that turns false while the pointer is on the pin/archive buttons.
    let row_hovered = ui.rect_contains_pointer(resp.rect);

    let title_font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let sub_font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
    let l = row_layout(row_rect, 0.0);
    // Icon 26.7 box at x 10.67; glyph ≈18 centered.
    let icon_rect = Rect::from_center_size(
        egui::pos2(row_rect.left() + 10.67 + 13.35, l.icon_y),
        Vec2::splat(26.7),
    );
    let (title_y, sub_y) = (l.title_y, l.sub_y);
    let text_left = row_rect.left() + 42.67;
    let title_end = if row_hovered {
        l.pin_x - 13.0
    } else {
        l.time_right - 8.0
    };
    let text_w = (title_end - text_left).max(0.0);
    let sub_w = (l.time_right - text_left).max(0.0);

    if sidebar.rename_idx == Some(idx) {
        let edit_rect = Rect::from_min_size(
            egui::pos2(text_left, title_y - 8.0),
            Vec2::new(text_w, 18.0),
        );
        let mut edit_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("rename", idx))
                .max_rect(edit_rect)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        let edit = edit_ui.add(
            egui::TextEdit::singleline(&mut sidebar.rename_buf)
                .desired_width(text_w)
                .font(egui::TextStyle::Body),
        );
        if sidebar.rename_just_started {
            edit.request_focus();
            sidebar.rename_just_started = false;
        } else if edit.lost_focus() {
            let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape));
            sidebar.rename_finished = Some(!cancelled);
        }
    }

    {
        let painter = ui.painter();
        // Hover / selected inset x 6 (spec).
        let bg = Rect::from_min_max(
            egui::pos2(row_rect.left() + 6.0, row_rect.top() + 1.0),
            egui::pos2(row_rect.right() - 2.0, row_rect.bottom() - 1.0),
        );
        if selected {
            painter.rect_filled(
                bg,
                CornerRadius::same(ui_theme::RADIUS_ROW),
                ui_theme::ROW_SELECTED,
            );
        } else if row_hovered {
            painter.rect_filled(
                bg,
                CornerRadius::same(ui_theme::RADIUS_ROW),
                ui_theme::ROW_HOVER,
            );
        }

        let glyph_rect = Rect::from_center_size(icon_rect.center(), Vec2::splat(18.0));
        if let Some(tex) = logo_tex.as_ref() {
            painter.image(
                tex.id(),
                glyph_rect,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            painter.text(
                glyph_rect.center(),
                Align2::CENTER_CENTER,
                agent_icon.codepoint().to_string(),
                FontId::new(18.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                agent_color,
            );
        }
        paint_session_status(ui, l.status_center, tab.status);

        if sidebar.rename_idx != Some(idx) {
            let title = ellipsize(ui, tab.shown_name(), title_font.clone(), text_w);
            painter.text(
                egui::pos2(text_left, title_y),
                Align2::LEFT_CENTER,
                title,
                title_font,
                ui_theme::TEXT,
            );
        }
        if let Some(status) = status_sub {
            let label = session_status_label(status, config.language);
            let dm = measure_status_label(&label);
            paint_status_label(
                painter,
                egui::pos2(text_left, sub_y - dm.y * 0.5),
                &label,
                sub_color,
            );
        } else {
            let sub_text = ellipsize(ui, &sub, sub_font.clone(), sub_w);
            painter.text(
                egui::pos2(text_left, sub_y),
                Align2::LEFT_CENTER,
                sub_text,
                sub_font.clone(),
                sub_color,
            );
        }

        if row_hovered {
            let archive_r = Rect::from_center_size(egui::pos2(l.archive_x, title_y), Vec2::splat(18.0));
            let pin_r = Rect::from_center_size(egui::pos2(l.pin_x, title_y), Vec2::splat(18.0));
            let pin_ic = if tab.pinned {
                Icon::PinOff
            } else {
                Icon::Pin
            };
            painter.text(
                archive_r.center(),
                Align2::CENTER_CENTER,
                Icon::Archive.codepoint().to_string(),
                FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                ui_theme::TEXT_MUTED,
            );
            painter.text(
                pin_r.center(),
                Align2::CENTER_CENTER,
                pin_ic.codepoint().to_string(),
                FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                ui_theme::TEXT_MUTED,
            );
        }
    }

    if row_hovered {
        let archive_r = Rect::from_center_size(egui::pos2(l.archive_x, title_y), Vec2::splat(18.0));
        let pin_r = Rect::from_center_size(egui::pos2(l.pin_x, title_y), Vec2::splat(18.0));
        let pin_tip = if tab.pinned {
            t(config.language, Key::Unpin)
        } else {
            t(config.language, Key::Pin)
        };
        let a = ui
            .interact(archive_r, ui.scope_id().with(("arch", idx)), Sense::click())
            .on_hover_text(t(config.language, Key::Archive));
        let p = ui
            .interact(pin_r, ui.scope_id().with(("pin", idx)), Sense::click())
            .on_hover_text(pin_tip);
        ui_theme::paint_focus_if_keyboard(ui.painter(), &a);
        ui_theme::paint_focus_if_keyboard(ui.painter(), &p);
        if a.clicked() {
            *archive_idx = Some(idx);
        }
        if p.clicked() {
            *toggle_pin = Some(idx);
        }
    }

    if resp.clicked() {
        *activate = Some(idx);
    }
    if resp.double_clicked() {
        *start_rename = Some(idx);
    }
    resp.context_menu(|ui| {
        if ui.button(t(config.language, Key::Rename)).clicked() {
            *start_rename = Some(idx);
            ui.close();
        }
        let pin_label = if tab.pinned {
            t(config.language, Key::Unpin)
        } else {
            t(config.language, Key::Pin)
        };
        if ui.button(pin_label).clicked() {
            *toggle_pin = Some(idx);
            ui.close();
        }
        if ui.button(t(config.language, Key::Archive)).clicked() {
            *archive_idx = Some(idx);
            ui.close();
        }
        if ui.button(t(config.language, Key::Close)).clicked() {
            *close_idx = Some(idx);
            ui.close();
        }
    });

}

fn paint_launcher_button(
    ui: &Ui,
    rect: Rect,
    launcher: &crate::config::Launcher,
    installed: bool,
    hovered: bool,
) {
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(ui_theme::RADIUS_PILL),
        if hovered { ui_theme::SURFACE_2 } else { ui_theme::BUTTON_BG },
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    let color = if installed { ui_theme::TEXT } else { ui_theme::TEXT_FAINT };
    let dot = ((rect.height() - 8.0) / 7.0).max(0.6);
    if let Some(rows) = launcher_bitmap(launcher) {
        dotmatrix::paint_bitmap_cols(painter, rect.center(), &rows, 7, dot, color);
    } else {
        let ch = launcher_letter(&launcher.name);
        dotmatrix::paint_bitmap(painter, rect.center(), dotmatrix::glyph(ch), dot, color);
    }
}

/// Original 7×7 marks. Bit 6 is the left column. Not traced from vendor logos.
fn launcher_bitmap(launcher: &crate::config::Launcher) -> Option<[u8; 7]> {
    let mut hay = String::new();
    hay.push_str(&launcher.name.to_lowercase());
    hay.push(' ');
    hay.push_str(&launcher.command.to_lowercase());
    hay.push(' ');
    for arg in &launcher.args {
        hay.push_str(&arg.to_lowercase());
        hay.push(' ');
    }
    const OPENCODE: [u8; 7] = [
        0b1100011, 0b1100011, 0b1100011, 0b1110111, 0b1100011, 0b1100011, 0b1100011,
    ];
    const CURSOR: [u8; 7] = [
        0b1110000, 0b1111000, 0b1111100, 0b1111110, 0b1111100, 0b1101100, 0b1000100,
    ];
    const JUNIE: [u8; 7] = [
        0b0001000, 0b0001000, 0b1011101, 0b0111110, 0b1011101, 0b0001000, 0b0001000,
    ];
    const COPILOT: [u8; 7] = [
        0b0011100, 0b0110110, 0b1100011, 0b0000000, 0b0011100, 0b0110110, 0b1100011,
    ];
    const POWERSHELL: [u8; 7] = [
        0b0000000, 0b0110000, 0b0011000, 0b0001100, 0b0011000, 0b0110000, 0b0000000,
    ];
    const WSL: [u8; 7] = [
        0b1111111, 0b1000001, 0b1011101, 0b1010101, 0b1011101, 0b1000001, 0b1111111,
    ];
    if hay.contains("opencode") {
        Some(OPENCODE)
    } else if hay.contains("cursor") {
        Some(CURSOR)
    } else if hay.contains("junie") {
        Some(JUNIE)
    } else if hay.contains("copilot") {
        Some(COPILOT)
    } else if hay.contains("powershell") || hay.contains("pwsh") {
        Some(POWERSHELL)
    } else if hay.contains("wsl") {
        Some(WSL)
    } else {
        None
    }
}

fn launcher_letter(name: &str) -> char {
    let ch = name
        .chars()
        .find(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or('?');
    if dotmatrix::glyph(ch).iter().any(|b| *b != 0) {
        ch
    } else {
        '?'
    }
}

fn subtitle_for(
    tab: &crate::layout::Tab,
    lang: crate::i18n::Language,
) -> (Option<SessionStatus>, String, Color32) {
    if let Some(leaf) = tab.cwd.as_ref().and_then(|p| p.file_name()) {
        let leaf = leaf.to_string_lossy();
        if !leaf.is_empty() {
            return (None, leaf.into_owned(), ui_theme::TEXT_MUTED);
        }
    }
    if tab.status == SessionStatus::Finished {
        if let Some(code) = tab.exit_code.filter(|&c| c != 0) {
            let text = i18n::fill(lang, Key::ExitedCode, "{code}", &code.to_string());
            return (None, text, ui_theme::TEXT_MUTED);
        }
    }
    let color = if tab.status == SessionStatus::Idle {
        ui_theme::TEXT_FAINT
    } else if tab.status == SessionStatus::Waiting {
        ui_theme::NEEDS
    } else {
        ui_theme::TEXT_MUTED
    };
    (Some(tab.status), String::new(), color)
}

fn paint_session_status(ui: &Ui, center: egui::Pos2, status: SessionStatus) {
    let painter = ui.painter();
    match status {
        SessionStatus::Active => paint_working_dots(painter, center),
        SessionStatus::Waiting => {
            painter.circle_filled(center, 3.5, ui_theme::FILTER_WAITING_DOT);
        }
        SessionStatus::Idle => {
            painter.circle_filled(center, 3.5, ui_theme::TEXT_FAINT);
        }
        SessionStatus::Finished => {
            painter.circle_stroke(center, 3.5, Stroke::new(1.25, ui_theme::TEXT_FAINT));
        }
    }
}

fn ellipsize(ui: &Ui, text: &str, font_id: FontId, max_width: f32) -> String {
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

/// Three small dots for Working. Static: the row repaints when status changes, not on a timer.
fn paint_working_dots(painter: &egui::Painter, center: egui::Pos2) {
    let pitch = 4.5;
    let left = center.x - pitch;
    for i in 0..3 {
        painter.circle_filled(
            egui::pos2(left + i as f32 * pitch, center.y),
            1.5,
            ui_theme::TEXT,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn empty_workspace() -> Workspace {
        Workspace {
            tabs: Vec::new(),
            active_tab: 0,
            showing_home: false,
            next_id: 1,
            profiles: Vec::new(),
            scrollback_lines: 100,
            dirty: false,
            skip_save_until_dirty: true,
            last_autosave: Instant::now(),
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
    fn wide_rows_keep_the_time_at_the_right_edge_and_icons_beside_it() {
        for width in [180.0, 309.33, 420.0] {
            let row = Rect::from_min_size(egui::pos2(0.0, 100.0), Vec2::new(width, ROW_H));
            let l = row_layout(row, 14.0);
            assert!(
                (l.status_center.x - (row.right() - STATUS_INSET)).abs() < 1e-3,
                "width {width}"
            );
            assert!(l.archive_x + 9.0 <= l.time_right - 14.0, "archive left of the time");
            assert!(l.pin_x + 9.0 <= l.archive_x - 9.0, "pin left of archive");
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
    fn files_close_hides_the_whole_sidebar_and_the_switch_sits_at_the_top() {
        let ctx = egui::Context::default();
        let mut sidebar = SidebarState::default();
        frame(&ctx, &mut sidebar, Vec::new());
        assert_eq!(sidebar.view, SidebarView::Sessions);
        // Files icon: second slot of the switch row, the sidebar's first row.
        let row_mid = SWITCH_ROW_H / 2.0;
        click(&ctx, &mut sidebar, egui::pos2(8.0 + 30.0 + 14.0, row_mid));
        assert!(sidebar.show && sidebar.view == SidebarView::Files);
        click(&ctx, &mut sidebar, egui::pos2(360.0 - 18.0, row_mid));
        assert!(!sidebar.show, "X hides the sidebar like the toggle");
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

        let arch_bar_y = 700.0 - 46.0 + 14.0;
        click(&ctx, &mut sidebar, egui::pos2(100.0, arch_bar_y));
        assert!(sidebar.show_archived);
        for _ in 0..8 {
            frame(&ctx, &mut sidebar, Vec::new());
        }

        let list_top = sessions_list_top(1);
        let header_mid_y = list_top + 17.0;
        let close_x = 360.0 - 16.0;
        click(&ctx, &mut sidebar, egui::pos2(close_x, header_mid_y));
        assert!(!sidebar.show_archived);

        sidebar.show_archived = true;
        for _ in 0..8 {
            frame(&ctx, &mut sidebar, Vec::new());
        }
        let row_rect =
            Rect::from_min_size(egui::pos2(0.0, list_top + 34.0), Vec2::new(360.0, ROW_H));
        let l = row_layout(row_rect, 48.0);
        click(&ctx, &mut sidebar, egui::pos2(l.archive_x, l.title_y));
        frame(&ctx, &mut sidebar, Vec::new());
        assert!(sidebar.archived.is_empty(), "restore removes the archived row");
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
}
