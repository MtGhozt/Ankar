//! Tab strip, caption buttons, and edge resize for the chromeless window.
//! Moved out of the frame loop; drawing is unchanged.

use crate::changes;
use crate::config::Config;
use crate::i18n::{t, Key as Msg};
use crate::layout::{SessionStatus, Workspace};
use crate::logos::LogoAtlas;
use crate::sidebar::SidebarState;
use crate::dotmatrix;
use crate::ui_theme::{self, Icon};
use egui::{Color32, Context, CornerRadius, Key, Modifiers, Sense, Stroke, Vec2};

/// Dot pitch so the title-bar logo is at least 16 px tall.
const LOGO_DOT_PX: f32 = 16.0 / 7.0;

/// Tab pill width clamps (title-sized pills inside the track).
const TAB_PILL_MIN: f32 = 72.0;
const TAB_PILL_MAX: f32 = 220.0;
const TAB_TITLE_MAX: f32 = 140.0;
/// Title-bar icon glyphs (~7 px tall) in the 22 px hit target.
const BAR_ICON_DOT_PX: f32 = 22.0 / 7.0;
/// Right-hand pane slot id while Agent usage is open on Home (not a tab id).
pub(crate) const HOME_PANE_TAB: u64 = u64::MAX;
const TRACK_PAD: f32 = 3.0;
/// Windows-style caption buttons.
const WIN_BTN_W: f32 = 46.0;
/// Fixed slot at the right edge: stats icon (22 px), gap, 3 caption buttons.
const RIGHT_ICONS_W: f32 = 22.0 + 6.0 + 3.0 * WIN_BTN_W;
/// Notifications icon and its gap, left of the stats icon.
const INBOX_W: f32 = 22.0 + 6.0;
pub(crate) const TAB_BAR_H: f32 = ui_theme::BAR_H;
/// Caption close: always red glyph; hover red fill + `TEXT` X (see DESIGN.md).
/// Invisible grab zones on the window edges (the OS frame is gone).
const EDGE_GRAB: f32 = 4.0;
const CORNER_GRAB: f32 = 10.0;

#[derive(Clone, Default)]
struct TabBarEdit {
    id: Option<u64>,
    buf: String,
    just_started: bool,
    /// Tab that last took a primary click, so the second press renames instead of dragging.
    last_click: Option<u64>,
}

enum TitleField {
    Editing,
    Commit,
    Cancel,
}

fn tab_rename_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    rect: egui::Rect,
    buf: &mut String,
    just_started: &mut bool,
) -> TitleField {
    let resp = {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id)
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.add(
            egui::TextEdit::singleline(buf)
                .id(id)
                .desired_width(rect.width())
                .font(egui::TextStyle::Body),
        )
    };
    if *just_started {
        resp.request_focus();
        *just_started = false;
        return TitleField::Editing;
    }
    if !resp.lost_focus() {
        return TitleField::Editing;
    }
    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    let esc = ui.input(|i| i.key_pressed(Key::Escape));
    if enter && !esc {
        ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        TitleField::Commit
    } else {
        if esc {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }
        TitleField::Cancel
    }
}

pub(crate) fn draw_tab_bar(
    ui: &mut egui::Ui,
    workspace: &mut Workspace,
    sidebar: &mut SidebarState,
    show_menu: &mut bool,
    config: &Config,
    logos: &mut LogoAtlas,
    right: BarRight<'_>,
) -> BarClicks {
    let BarRight {
        changes,
        inbox_open,
        inbox_needs,
        updates,
    } = right;
    let bar_rect = ui.max_rect();
    // Registered first, so every control added later wins the pointer; what is left of the
    // bar is the window's drag handle (double click toggles maximize).
    window_drag_handle(ui, bar_rect, ui.scope_id().with("bar_drag"));
    let maximized = ui.input(|i| i.viewport().maximized).unwrap_or(false);
    let painter = ui.painter();
    // One continuous divider under the whole bar: nothing erases it under the active tab.
    painter.hline(
        bar_rect.x_range(),
        bar_rect.bottom() - 0.5,
        Stroke::new(1.0, ui_theme::CHROME_DIVIDER),
    );

    ui.set_min_height(TAB_BAR_H);
    ui.spacing_mut().item_spacing.x = 0.0;

    let mut switch_to = None;
    let mut close_idx = None;
    let mut home_clicked = false;
    let mut clicks = BarClicks::default();
    let active = workspace.active_tab;

    let slots = strip_slots(bar_rect);
    let content = slots.content;
    let changes_label = changes.map(|((added, removed), open)| (changes::bar_label(ui, added, removed), open));
    let changes_w = changes_label.as_ref().map_or(0.0, |(g, _)| g.size().x + 32.0 + 6.0);
    let pill_w = updates.pill_width(ui, config.language);
    // The right icons get their own slot; tabs shrink and are clipped to what is left, so
    // they can never slide under the icons and steal their hover.
    let right_rect = egui::Rect::from_min_max(
        egui::pos2(content.right() - RIGHT_ICONS_W - INBOX_W - changes_w - pill_w, content.top()),
        content.max,
    );
    let chrome_rect = egui::Rect::from_min_max(content.min, egui::pos2(slots.tabs_left, content.bottom()));
    let cluster_area = egui::Rect::from_min_max(
        egui::pos2(slots.tabs_left, content.top()),
        egui::pos2(right_rect.left(), content.bottom()),
    );

    let edit_store = egui::Id::unique("ankar_tab_title_edit");
    let mut bar_edit = ui
        .data(|d| d.get_temp::<TabBarEdit>(edit_store))
        .unwrap_or_default();
    if bar_edit.id.is_some_and(|id| !workspace.tabs.iter().any(|t| t.id == id)) {
        bar_edit = TabBarEdit::default();
    }

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(chrome_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.set_clip_rect(chrome_rect.intersect(ui.clip_rect()));
            dotmatrix::paint(
                ui.painter(),
                slots.logo.left_top(),
                "ANKAR",
                LOGO_DOT_PX,
                ui_theme::TEXT,
            );
            if crate::sidebar::sidebar_toggle(ui, slots.toggle, sidebar.show, config.language).clicked() {
                sidebar.show = !sidebar.show;
            }
        },
    );

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(cluster_area)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
        ui.set_clip_rect(cluster_area.intersect(ui.clip_rect()));
        ui.set_min_height(content.height());
        ui.spacing_mut().item_spacing.x = 0.0;

        let track_h = (content.height() - 8.0).max(24.0);
        let home_label = t(config.language, Msg::Home);
        let home_w = home_pill_width(ui, home_label);
        let pill_ws: Vec<f32> = workspace
            .tabs
            .iter()
            .map(|tab| session_pill_width(ui, tab.bar_title()))
            .collect();
        let plus_w = 26.0;
        let inner_w = home_w + pill_ws.iter().sum::<f32>() + plus_w;
        let cluster_w = inner_w + TRACK_PAD * 2.0;
        let lead = (ui.available_width() - cluster_w).max(0.0) * 0.5;
        ui.add_space(lead);
        let track = egui::Rect::from_center_size(
            egui::pos2(ui.min_rect().left() + cluster_w * 0.5, content.center().y),
            egui::vec2(cluster_w, track_h),
        );
        ui.painter().rect_filled(track, CornerRadius::same(ui_theme::RADIUS_PILL), ui_theme::SURFACE_1);

        let mut rects: Vec<egui::Rect> = Vec::new();
        let mut drag_from = None;
        let mut commit: Option<(u64, String)> = None;
        let double_delay = ui.ctx().options(|o| o.input_options.max_double_click_delay as f32);

        let (home_rect, _) = ui.allocate_exact_size(Vec2::new(home_w, track_h), Sense::hover());
        let home_resp = ui.interact(home_rect, ui.scope_id().with("home_tab"), Sense::click());
        let home_active = workspace.showing_home;
        let home_radius = CornerRadius::same(ui_theme::RADIUS_PILL);
        if home_active {
            ui.painter()
                .rect_filled(home_rect, home_radius, ui_theme::TAB_ACTIVE_BG);
        } else if home_resp.hovered() {
            ui.painter().rect_filled(home_rect, home_radius, ui_theme::HOVER);
        }
        ui.painter().text(
            home_rect.center(),
            egui::Align2::CENTER_CENTER,
            t(config.language, Msg::Home),
            egui::FontId::proportional(ui_theme::SIZE_UI),
            if home_active {
                ui_theme::TAB_ACTIVE_FG
            } else {
                ui_theme::TEXT
            },
        );
        if home_resp.clicked() {
            home_clicked = true;
        }

        for (i, tab) in workspace.tabs.iter().enumerate() {
            let pill_w = pill_ws[i];
            let selected = !workspace.showing_home && i == active;
            let (icon, color, logo_key) = crate::logos::agent_visual(tab, config);
            let logo_tex = logo_key.and_then(|k| logos.get(ui.ctx(), k, 16.0));
            let fill = if selected {
                ui_theme::TAB_ACTIVE_BG
            } else {
                Color32::TRANSPARENT
            };
            let pill_r = CornerRadius::same(ui_theme::RADIUS_PILL);

            // `content` stops above the divider, which runs unbroken under every tab.
            // Hover allocation, then a stable id so a drag follows the tab after it moves.
            let (rect, _) = ui.allocate_exact_size(Vec2::new(pill_w, track_h), Sense::hover());
            let editing = bar_edit.id == Some(tab.id);
            let resp = ui.interact(
                rect,
                ui.scope_id().with(("tab", tab.id)),
                if editing { Sense::hover() } else { Sense::click_and_drag() },
            );
            rects.push(rect);
            let body = rect;
            if fill != Color32::TRANSPARENT {
                ui.painter().rect_filled(body, pill_r, fill);
            }

            // Not `resp.hovered()`: that turns false while the pointer is on the close button.
            let tab_hovered = ui.rect_contains_pointer(rect);
            if tab_hovered && !selected {
                ui.painter().rect_filled(body, pill_r, ui_theme::HOVER);
            }
            let title_color = if selected {
                ui_theme::TAB_ACTIVE_FG
            } else {
                ui_theme::TEXT
            };
            let muted_title = if selected {
                ui_theme::TAB_ACTIVE_FG
            } else {
                ui_theme::TEXT_MUTED
            };

            // The X is painted on hover only (midterm), but its slot is always reserved:
            // titles stop before `close_rect`, so the X never lands on top of text.
            let show_close = tab_hovered && !tab.pinned;
            let close_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 14.0, rect.center().y),
                Vec2::splat(18.0),
            );
            let title_right = close_rect.left() - 4.0;

            let title = ellipsize_title(ui, tab.bar_title(), TAB_TITLE_MAX);

            if editing {
                let icon_x = rect.left() + 5.3;
                let icon_y = rect.center().y - 8.0;
                paint_tab_icon(
                    ui,
                    logo_tex.as_ref(),
                    icon,
                    color,
                    egui::pos2(icon_x + 8.0, icon_y + 8.0),
                    16.0,
                    tab.status,
                );
                let title_x = rect.left() + 26.7;
                let edit_rect = egui::Rect::from_min_max(
                    egui::pos2(title_x, rect.top() + 6.0),
                    egui::pos2(title_right, rect.bottom() - 6.0),
                );
                match tab_rename_field(
                    ui,
                    ui.scope_id().with(("tab_rename", tab.id)),
                    edit_rect,
                    &mut bar_edit.buf,
                    &mut bar_edit.just_started,
                ) {
                    TitleField::Commit => {
                        commit = Some((tab.id, bar_edit.buf.clone()));
                        bar_edit.id = None;
                    }
                    TitleField::Cancel => {
                        bar_edit.id = None;
                        bar_edit.buf.clear();
                    }
                    TitleField::Editing => {}
                }
            } else if selected {
                // Left-aligned: icon at x+5.3, title at x+26.7, fade last 20%.
                let icon_x = rect.left() + 5.3;
                let icon_y = rect.center().y - 8.0;
                paint_tab_icon(
                    ui,
                    logo_tex.as_ref(),
                    icon,
                    color,
                    egui::pos2(icon_x + 8.0, icon_y + 8.0),
                    16.0,
                    tab.status,
                );
                let title_x = rect.left() + 26.7;
                paint_tab_title_fade(
                    ui,
                    &title,
                    egui::pos2(title_x, rect.center().y),
                    title_right - title_x,
                    title_color,
                    ui_theme::TAB_ACTIVE_BG,
                );
            } else {
                // Centered: icon + 1px gap + title.
                let font = egui::FontId::proportional(ui_theme::SIZE_UI);
                let galley = ui.fonts_mut(|f| f.layout_no_wrap(title.clone(), font.clone(), muted_title));
                let content_w = 16.0 + 1.0 + galley.size().x;
                // A title that does not fit between the left edge and the X slot is
                // left-aligned and faded out instead of centered under the X.
                let fits = content_w <= title_right - (rect.left() + 8.0);
                let start_x = if fits {
                    rect.center().x - content_w * 0.5
                } else {
                    rect.left() + 8.0
                };
                paint_tab_icon(
                    ui,
                    logo_tex.as_ref(),
                    icon,
                    color,
                    egui::pos2(start_x + 8.0, rect.center().y),
                    16.0,
                    tab.status,
                );
                if fits {
                    ui.painter().galley(
                        egui::pos2(start_x + 17.0, title_baseline_center(rect, &galley)),
                        galley,
                        muted_title,
                    );
                } else {
                    let fade_to = if tab_hovered {
                        ui_theme::HOVER
                    } else {
                        ui_theme::SURFACE_1
                    };
                    paint_tab_title_fade(
                        ui,
                        &title,
                        egui::pos2(start_x + 17.0, rect.center().y),
                        title_right - (start_x + 17.0),
                        muted_title,
                        fade_to,
                    );
                }
            }

            let close_id = ui.scope_id().with("tab_close").with(tab.id);
            let close_resp = ui.interact(close_rect, close_id, Sense::click());
            if show_close {
                if close_resp.hovered() {
                    ui.painter().rect_filled(
                        close_rect,
                        CornerRadius::same(ui_theme::RADIUS_KBD),
                        ui_theme::PRESSED,
                    );
                }
                ui.painter().text(
                    close_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    Icon::X.codepoint().to_string(),
                    egui::FontId::new(
                        12.0,
                        egui::FontFamily::Name(ui_theme::FONT_ICONS.into()),
                    ),
                    ui_theme::TEXT_MUTED,
                );
            }
            // Pinned tabs ignore the X. Middle-click still goes through close_tab, which refuses.
            let close_click = resp.middle_clicked() || (!tab.pinned && close_resp.clicked());
            // Second press of a double-click is still inside egui's double-click window.
            let second_press = bar_edit.last_click == Some(tab.id)
                && ui.input(|i| i.pointer.time_since_last_click()) < double_delay;
            if close_click {
                close_idx = Some(i);
            } else if resp.double_clicked() && !close_resp.hovered() {
                bar_edit.last_click = Some(tab.id);
                bar_edit.id = Some(tab.id);
                bar_edit.buf = tab.bar_title().to_string();
                bar_edit.just_started = true;
                switch_to = Some(i);
            } else if resp.clicked() && (tab.pinned || !close_resp.hovered()) {
                bar_edit.last_click = Some(tab.id);
                switch_to = Some(i);
            }
            if !editing && resp.dragged() && !second_press && !resp.double_clicked() {
                drag_from = Some(i);
            }
        }

        if let Some(from) = drag_from {
            if let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) {
                let raw = rects
                    .iter()
                    .position(|r| pointer.x < r.right())
                    .unwrap_or(rects.len().saturating_sub(1));
                let pins: Vec<bool> = workspace.tabs.iter().map(|t| t.pinned).collect();
                let to = crate::layout::reorder_tab(&pins, from, raw);
                if let Some(rect) = rects.get(to) {
                    ui.painter().vline(
                        rect.left(),
                        rect.y_range(),
                        Stroke::new(2.0, ui_theme::TEXT),
                    );
                }
                workspace.reorder_tabs(from, to);
            }
        }
        if let Some((id, text)) = commit {
            let next = {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            };
            let mut changed = false;
            if let Some(tab) = workspace.tabs.iter_mut().find(|t| t.id == id) {
                if tab.custom_title != next {
                    tab.custom_title = next;
                    changed = true;
                }
            }
            if changed {
                workspace.mark_dirty();
            }
        }

        let plus = plus_in_track(ui, track_h, t(config.language, Msg::NewTabChord));
        if plus.clicked() {
            let profile = workspace.profile_by_id(&config.default_shell);
            let cwd = workspace.active_tab().and_then(|t| t.cwd.clone());
            let _ = workspace.open_tab(ui.ctx(), &profile, cwd);
        }
        if plus.secondary_clicked() {
            *show_menu = !*show_menu;
        }
        },
    );

    ui.data_mut(|d| d.insert_temp(edit_store, bar_edit));

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // RTL: the first thing added sits at the window edge.
            let ctx = ui.ctx().clone();
            let cmd = |c| ctx.send_viewport_cmd(c);
            if window_button(ui, WinButton::Close, t(config.language, Msg::Close)).clicked() {
                cmd(egui::ViewportCommand::Close);
            }
            let max_kind = if maximized { WinButton::Restore } else { WinButton::Maximize };
            let max_tip = if maximized {
                t(config.language, Msg::Restore)
            } else {
                t(config.language, Msg::Maximize)
            };
            if window_button(ui, max_kind, max_tip).clicked() {
                cmd(egui::ViewportCommand::Maximized(!maximized));
            }
            if window_button(ui, WinButton::Minimize, t(config.language, Msg::Minimize)).clicked() {
                cmd(egui::ViewportCommand::Minimized(true));
            }
            ui.add_space(6.0);
            if bar_dot_icon(ui, ICON_GEAR, t(config.language, Msg::SettingsChord)).clicked() {
                clicks.settings = true;
            }
            ui.add_space(6.0);
            if bar_dot_icon(ui, ICON_CHART, t(config.language, Msg::AgentUsageChord)).clicked() {
                clicks.stats = true;
            }
            ui.add_space(6.0);
            let inbox_resp = bar_dot_icon(ui, ICON_INBOX, t(config.language, Msg::Notifications));
            clicks.inbox = inbox_resp.clicked();
            clicks.inbox_rect = inbox_resp.rect;
            if inbox_needs && !inbox_open {
                ui.painter().circle_filled(
                    inbox_resp.rect.right_top() + egui::vec2(-4.0, 4.0),
                    3.0,
                    ui_theme::NEEDS,
                );
            }
            if let Some((galley, open)) = changes_label {
                ui.add_space(6.0);
                clicks.changes = changes::bar_button(ui, galley, open).clicked();
            }
            #[cfg(debug_assertions)]
            {
                ui.add_space(6.0);
                let dev = ui.allocate_exact_size(Vec2::new(30.0, 22.0), Sense::hover()).0;
                let dev_pitch = 10.0 / 7.0;
                dotmatrix::paint(
                    ui.painter(),
                    egui::pos2(dev.left(), dev.center().y - 5.0 * dev_pitch),
                    "DEV",
                    dev_pitch,
                    ui_theme::TEXT_MUTED,
                );
            }
            updates.draw_bar_pill(ui, config.language);
        },
    );

    if home_clicked {
        workspace.showing_home = true;
    } else if let Some(i) = switch_to {
        workspace.active_tab = i;
        workspace.showing_home = false;
    }
    if let Some(i) = close_idx {
        workspace.close_tab(i);
    }
    clicks
}

/// State of the right-hand tab-bar buttons: the repo's (+N, -N) and whether the changes pane
/// shows here (`None` outside a git repo), and whether the inbox is open.
pub(crate) struct BarRight<'a> {
    pub(crate) changes: Option<((u32, u32), bool)>,
    pub(crate) inbox_open: bool,
    pub(crate) inbox_needs: bool,
    pub(crate) updates: &'a mut crate::update::UpdateState,
}

/// Right-hand tab-bar buttons clicked this frame.
pub(crate) struct BarClicks {
    pub(crate) stats: bool,
    pub(crate) settings: bool,
    pub(crate) changes: bool,
    pub(crate) inbox: bool,
    /// Where the inbox icon sits, to hang its panel under it.
    pub(crate) inbox_rect: egui::Rect,
}

impl Default for BarClicks {
    fn default() -> Self {
        Self {
            stats: false,
            settings: false,
            changes: false,
            inbox: false,
            inbox_rect: egui::Rect::NOTHING,
        }
    }
}

/// Where the tab bar's left controls go.
pub(crate) struct StripSlots {
    /// The bar above its 1 px bottom divider: everything centres on this.
    pub(crate) content: egui::Rect,
    /// Dot-matrix title at the window's top-left.
    pub(crate) logo: egui::Rect,
    pub(crate) toggle: egui::Rect,
    /// x where the first tab starts.
    pub(crate) tabs_left: f32,
}

pub(crate) fn strip_slots(bar: egui::Rect) -> StripSlots {
    let content = egui::Rect::from_min_max(bar.min, egui::pos2(bar.right(), bar.bottom() - 1.0));
    let logo_size = dotmatrix::measure("ANKAR", LOGO_DOT_PX);
    let logo = egui::Rect::from_min_size(
        egui::pos2(content.left() + 10.0, content.center().y - logo_size.y * 0.5),
        logo_size,
    );
    let toggle = egui::Rect::from_center_size(
        egui::pos2(logo.right() + 6.0 + 14.0, content.center().y),
        Vec2::splat(28.0),
    );
    StripSlots {
        content,
        logo,
        toggle,
        tabs_left: toggle.right() + 6.0,
    }
}

/// 1 px outline around the chromeless window, the same gray as the dividers it meets.
pub(crate) fn paint_window_outline(ctx: &Context) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("window_outline")));
    painter.rect_stroke(
        ctx.content_rect(),
        CornerRadius::ZERO,
        Stroke::new(1.0, ui_theme::CHROME_DIVIDER),
        egui::StrokeKind::Inside,
    );
}

fn title_baseline_center(rect: egui::Rect, galley: &egui::Galley) -> f32 {
    rect.center().y - galley.size().y * 0.5
}

fn paint_tab_icon(
    ui: &egui::Ui,
    logo: Option<&egui::TextureHandle>,
    icon: Icon,
    color: Color32,
    center: egui::Pos2,
    size: f32,
    status: SessionStatus,
) {
    if let Some(tex) = logo {
        let img = egui::Rect::from_center_size(center, Vec2::splat(size));
        ui.painter().image(
            tex.id(),
            img,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        ui.painter().text(
            center,
            egui::Align2::CENTER_CENTER,
            icon.codepoint().to_string(),
            egui::FontId::new(size, egui::FontFamily::Name(ui_theme::FONT_ICONS.into())),
            color,
        );
    }
    // Small status badge on the icon (Done green / Waiting amber / Working spinner).
    let badge = egui::pos2(center.x + size * 0.35, center.y - size * 0.35);
    match status {
        SessionStatus::Idle => {}
        SessionStatus::Finished => {
            ui.painter()
                .circle_filled(badge, 3.0, ui_theme::STATUS_DOT_OK);
        }
        SessionStatus::Waiting => {
            ui.painter().circle_filled(badge, 3.0, ui_theme::WAITING);
        }
        SessionStatus::Active => {
            let time = ui.input(|i| i.time) as f32;
            ui.painter()
                .circle_filled(badge, 4.5, ui_theme::BG);
            const N: u32 = 8;
            let rot = time * 1.8;
            for i in 0..N {
                let a = rot + i as f32 * (std::f32::consts::TAU / N as f32);
                let t = 1.0 - (i as f32 / N as f32);
                let alpha = (0.18 + 0.82 * t).clamp(0.15, 1.0);
                let [r, g, b, _] = ui_theme::WORKING_RING.to_array();
                let c = Color32::from_rgba_unmultiplied(r, g, b, (alpha * 255.0) as u8);
                let p = badge + Vec2::new(a.cos(), a.sin()) * 3.0;
                ui.painter().circle_filled(p, 1.0, c);
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

/// Paint title with a transparent→bg fade over the last 20% (no ellipsis), centred on `left_center.y`.
fn paint_tab_title_fade(
    ui: &egui::Ui,
    title: &str,
    left_center: egui::Pos2,
    max_w: f32,
    color: Color32,
    fade_to: Color32,
) {
    if max_w <= 1.0 {
        return;
    }
    let font = egui::FontId::proportional(ui_theme::SIZE_UI);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(title.to_owned(), font, color));
    let pos = egui::pos2(left_center.x, left_center.y - galley.size().y * 0.5);
    let clip = egui::Rect::from_min_size(pos, Vec2::new(max_w, galley.size().y));
    let painter = ui.painter().with_clip_rect(clip);
    painter.galley(pos, galley, color);
    let fade_w = (max_w * 0.20).max(8.0);
    let fade_rect = egui::Rect::from_min_max(
        egui::pos2(clip.right() - fade_w, clip.top()),
        clip.max,
    );
    let [r, g, b, _] = fade_to.to_array();
    painter.rect_filled(
        fade_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(r, g, b, 220),
    );
}

/// Hit-test strip on a panel edge. Returns the interact response (check `dragged`).
pub(crate) fn drag_resize_edge(
    ui: &mut egui::Ui,
    id: egui::Id,
    edge_x: f32,
    y_range: egui::Rangef,
) -> egui::Response {
    let grab = 6.0;
    let handle = egui::Rect::from_x_y_ranges((edge_x - grab)..=(edge_x + grab), y_range);
    // Allocate on the foreground layer so terminal/content doesn't eat the drag.
    let resp = ui.interact(handle, id, Sense::click_and_drag());
    if resp.dragged() || resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        let stroke = if resp.dragged() {
            ui.style().visuals.widgets.active.fg_stroke
        } else {
            ui.style().visuals.widgets.hovered.fg_stroke
        };
        // The card is inset; a full-height rule sits in the gutter beside the pane.
        let inset = ui_theme::CHROME_INSET;
        let y = if y_range.max - y_range.min > inset * 2.0 + 4.0 {
            egui::Rangef::new(y_range.min + inset, y_range.max - inset)
        } else {
            y_range
        };
        ui.painter().vline(edge_x, y, stroke);
    }
    resp
}

/// Empty bar space is the window's handle: drag moves it, double click toggles maximize.
/// Register before the controls on top of it so they win the pointer.
pub(crate) fn window_drag_handle(ui: &egui::Ui, rect: egui::Rect, id: egui::Id) {
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let maximized = ui.input(|i| i.viewport().maximized).unwrap_or(false);
    if resp.double_clicked() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
    } else if resp.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

/// Which window edge or corner a point at `pos` grabs (None inside, or when maximized).
pub(crate) fn edge_at(pos: egui::Pos2, win: egui::Rect) -> Option<egui::viewport::ResizeDirection> {
    use egui::viewport::ResizeDirection::*;
    let near = |v: f32, edge: f32, grab: f32| (v - edge).abs() <= grab;
    let (l, r) = (near(pos.x, win.left(), CORNER_GRAB), near(pos.x, win.right(), CORNER_GRAB));
    let (t, b) = (near(pos.y, win.top(), CORNER_GRAB), near(pos.y, win.bottom(), CORNER_GRAB));
    match (l, r, t, b) {
        (true, _, true, _) => return Some(NorthWest),
        (_, true, true, _) => return Some(NorthEast),
        (true, _, _, true) => return Some(SouthWest),
        (_, true, _, true) => return Some(SouthEast),
        _ => {}
    }
    if near(pos.x, win.left(), EDGE_GRAB) {
        Some(West)
    } else if near(pos.x, win.right(), EDGE_GRAB) {
        Some(East)
    } else if near(pos.y, win.top(), EDGE_GRAB) {
        Some(North)
    } else if near(pos.y, win.bottom(), EDGE_GRAB) {
        Some(South)
    } else {
        None
    }
}

/// Without the OS frame nothing resizes the window: grab zones on the edges do.
pub(crate) fn window_edge_resize(ctx: &Context) {
    use egui::viewport::ResizeDirection::*;
    let (pos, pressed, win, maximized) = ctx.input(|i| {
        (
            i.pointer.hover_pos(),
            i.pointer.button_pressed(egui::PointerButton::Primary),
            i.content_rect(),
            i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false),
        )
    });
    let Some(dir) = pos.filter(|_| !maximized).and_then(|p| edge_at(p, win)) else {
        return;
    };
    ctx.set_cursor_icon(match dir {
        North | South => egui::CursorIcon::ResizeVertical,
        East | West => egui::CursorIcon::ResizeHorizontal,
        NorthWest | SouthEast => egui::CursorIcon::ResizeNwSe,
        NorthEast | SouthWest => egui::CursorIcon::ResizeNeSw,
    });
    if pressed {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum WinButton {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// A 46 px caption button with a hairline glyph; close is always `NEEDS`, hover fill + `TEXT` X.
fn window_button(ui: &mut egui::Ui, kind: WinButton, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(WIN_BTN_W, TAB_BAR_H - 1.0), Sense::click());
    let close = kind == WinButton::Close;
    let hot = resp.hovered();
    if hot {
        let fill = if close { ui_theme::NEEDS } else { ui_theme::SURFACE_SEL };
        ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
    }
    let color = if close {
        if hot {
            ui_theme::TEXT
        } else {
            ui_theme::NEEDS
        }
    } else if hot {
        Color32::WHITE
    } else {
        ui_theme::TEXT
    };
    let stroke = Stroke::new(1.0, color);
    let ppp = ui.ctx().pixels_per_point();
    // Half-pixel centre keeps 1 px strokes crisp.
    let c = egui::pos2(
        (rect.center().x * ppp).floor() / ppp + 0.5 / ppp,
        (rect.center().y * ppp).floor() / ppp + 0.5 / ppp,
    );
    let p = ui.painter();
    match kind {
        WinButton::Minimize => {
            p.hline(c.x - 5.0..=c.x + 5.0, c.y, stroke);
        }
        WinButton::Maximize => {
            p.rect_stroke(
                egui::Rect::from_center_size(c, Vec2::splat(10.0)),
                CornerRadius::ZERO,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        WinButton::Restore => {
            let front = egui::Rect::from_center_size(c + Vec2::new(-1.0, 1.0), Vec2::splat(8.0));
            p.rect_stroke(front, CornerRadius::ZERO, stroke, egui::StrokeKind::Inside);
            // Back window: only the part that peeks out above and to the right.
            let (l, t, r) = (front.left() + 2.0, front.top() - 2.0, front.right() + 2.0);
            p.line_segment([egui::pos2(l, t), egui::pos2(r, t)], stroke);
            p.line_segment([egui::pos2(r, t), egui::pos2(r, t + 8.0)], stroke);
            p.line_segment([egui::pos2(l, t), egui::pos2(l, front.top())], stroke);
            p.line_segment([egui::pos2(front.right(), t + 8.0), egui::pos2(r, t + 8.0)], stroke);
        }
        WinButton::Close => {
            p.line_segment([c + Vec2::new(-5.0, -5.0), c + Vec2::new(5.0, 5.0)], stroke);
            p.line_segment([c + Vec2::new(-5.0, 5.0), c + Vec2::new(5.0, -5.0)], stroke);
        }
    }
    resp.on_hover_text(tip)
}

/// 5×7 title-bar icons (gear, chart, inbox).
const ICON_GEAR: [u8; 7] = [
    0b00100, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0b00100,
];
const ICON_CHART: [u8; 7] = [
    0b00100, 0b00100, 0b01110, 0b01110, 0b10101, 0b10101, 0b11111,
];
const ICON_INBOX: [u8; 7] = [
    0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110, 0b00000,
];

fn bar_dot_icon(ui: &mut egui::Ui, bitmap: [u8; 7], tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let color = if resp.hovered() {
        ui_theme::TEXT
    } else {
        ui_theme::TEXT_MUTED
    };
    dotmatrix::paint_bitmap(ui.painter(), rect.center(), bitmap, BAR_ICON_DOT_PX, color);
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    resp.on_hover_text(tip)
}

fn plus_in_track(ui: &mut egui::Ui, track_h: f32, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(26.0, track_h), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_PILL), ui_theme::HOVER);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        Icon::Plus.codepoint().to_string(),
        egui::FontId::new(14.0, egui::FontFamily::Name(ui_theme::FONT_ICONS.into())),
        ui_theme::TEXT_MUTED,
    );
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    resp.on_hover_text(tip)
}

fn ellipsize_title(ui: &egui::Ui, title: &str, max_w: f32) -> String {
    let font = egui::FontId::proportional(ui_theme::SIZE_UI);
    let fits = |s: &str| {
        let galley = ui.fonts_mut(|f| f.layout_no_wrap(s.to_owned(), font.clone(), ui_theme::TEXT));
        galley.size().x <= max_w
    };
    if fits(title) {
        return title.to_owned();
    }
    let mut s = title.to_owned();
    while s.len() > 1 {
        s.pop();
        let candidate = format!("{s}…");
        if fits(&candidate) {
            return candidate;
        }
    }
    "…".to_owned()
}

fn home_pill_width(ui: &egui::Ui, label: &str) -> f32 {
    let font = egui::FontId::proportional(ui_theme::SIZE_UI);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(label.to_owned(), font, ui_theme::TEXT));
    (12.0 + galley.size().x + 12.0).clamp(52.0, TAB_PILL_MAX)
}

fn session_pill_width(ui: &egui::Ui, title: &str) -> f32 {
    let display = ellipsize_title(ui, title, TAB_TITLE_MAX);
    let font = egui::FontId::proportional(ui_theme::SIZE_UI);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(display, font, ui_theme::TEXT));
    (8.0 + 16.0 + 4.0 + galley.size().x + 22.0).clamp(TAB_PILL_MIN, TAB_PILL_MAX)
}
