//! Tab strip, caption buttons, and edge resize for the chromeless window.
//! Moved out of the frame loop; drawing is unchanged.

use crate::changes;
use crate::config::Config;
use crate::sidebar::{self, show_reopen_sidebar_button};
use crate::i18n::{t, Key as Msg};
use crate::layout::{SessionStatus, Workspace};
use crate::logos::LogoAtlas;
use crate::dotmatrix;
use crate::ui_theme::{self, Icon};
use egui::{Color32, Context, CornerRadius, Key, Modifiers, Sense, Stroke, Vec2};

/// Dot pitch so the title-bar logo is at least 16 px tall.
const LOGO_DOT_PX: f32 = 16.0 / 7.0;
const LOGO_EDGE_INSET: f32 = 18.0;
const LOGO_TOGGLE_GAP: f32 = 6.0;
const TOGGLE_TABS_GAP: f32 = 8.0;

/// Tab pill width clamps (title-sized pills inside the track).
const TAB_FONT: f32 = ui_theme::SIZE_UI + 1.0;
const TAB_STACK_TITLE_FONT: f32 = 11.5;
const TAB_PROJECT_FONT: f32 = 9.0;
const TAB_PILL_H: f32 = 31.0;
const TAB_PAD_X: f32 = 14.0;
const PROJECT_SEP_W: f32 = 5.0;
const TAB_PROJECT_INACTIVE: Color32 = Color32::from_rgb(0x68, 0x68, 0x68);
const TAB_PROJECT_ACTIVE: Color32 = ui_theme::TEXT_FAINT;
const PROJECT_SEP_COLOR: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x2E);
/// Logo + gaps + horizontal padding. Close X is not reserved until hover (see paint).
const TAB_PILL_CHROME: f32 = TAB_PAD_X * 2.0 + 16.0 + 4.0;
const TAB_PILL_MIN: f32 = 96.0;
const TAB_PILL_MAX: f32 = 220.0;
const TAB_RENAME_MIN: f32 = 172.0;
const BAR_ICON_STROKE: f32 = 1.5;
const BAR_ICON_HIT: f32 = 22.0;
/// Right-hand pane slot id while Agent usage is open on Home (not a tab id).
pub(crate) const HOME_PANE_TAB: u64 = u64::MAX;
const TRACK_PAD: f32 = 3.0;
/// Windows-style caption buttons.
const WIN_BTN_W: f32 = 46.0;
/// Fixed slot at the right edge: stats icon (22 px), gap, 3 caption buttons.
/// Settings, stats, inbox, gaps, then the three caption buttons.
const CAPTION_AND_TOOLS_W: f32 = 3.0 * WIN_BTN_W + 3.0 * (BAR_ICON_HIT + 6.0);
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
    color: Color32,
) -> TitleField {
    let font = egui::FontId::proportional(TAB_FONT);
    let field = rename_field_rect(rect, ui.fonts_mut(|f| f.row_height(&font)));
    let resp = {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id)
                .max_rect(field)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        // TextEdit is at least `interact_size.y` tall, which overflowed the row slot.
        child.spacing_mut().interact_size.y = field.height();
        // Frameless: the pill is the field, so no dark bubble on the white active pill.
        let visuals = child.visuals_mut();
        visuals.text_cursor.stroke.color = color;
        visuals.selection.bg_fill = color.gamma_multiply(0.25);
        visuals.selection.stroke.color = color;
        child.add(
            egui::TextEdit::singleline(buf)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .desired_width(field.width())
                .font(font)
                .text_color(color),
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

/// Right-hand tool icon pitch (22 px icon + 6 px gap).
pub(crate) const USAGE_ICON_PITCH: f32 = BAR_ICON_HIT + 6.0;

pub(crate) fn bar_usage_icon_count(count: usize, avail_w: f32) -> usize {
    if count == 0 || avail_w < USAGE_ICON_PITCH {
        return 0;
    }
    ((avail_w / USAGE_ICON_PITCH).floor() as usize).min(count)
}

pub(crate) fn draw_tab_bar(
    ui: &mut egui::Ui,
    workspace: &mut Workspace,
    show_menu: &mut bool,
    config: &Config,
    logos: &mut LogoAtlas,
    sidebar_show: bool,
    right: BarRight<'_>,
) -> BarClicks {
    let BarRight {
        changes,
        inbox_open,
        inbox_unread,
        inbox_needs,
        updates,
        usage,
        running_usage,
        active_voice_agent,
    } = right;
    let bar_rect = ui.max_rect();
    // Registered first, so every control added later wins the pointer; what is left of the
    // bar is the window's drag handle (double click toggles maximize).
    window_drag_handle(ui, bar_rect, ui.scope_id().with("bar_drag"));
    let maximized = ui.input(|i| i.viewport().maximized).unwrap_or(false);

    ui.set_min_height(TAB_BAR_H);
    ui.spacing_mut().item_spacing.x = 0.0;

    let mut switch_to = None;
    let mut close_idx = None;
    let mut home_clicked = false;
    let mut clicks = BarClicks::default();
    let active = workspace.active_tab;

    let show_reopen = show_reopen_sidebar_button(sidebar_show);
    let slots = strip_slots(bar_rect, show_reopen);
    let content = slots.content;
    let changes_label = changes.map(|((added, removed), open)| (changes::bar_label(ui, added, removed), open));
    let changes_w = changes_label.as_ref().map_or(0.0, |(g, _)| g.size().x + 32.0 + 6.0);
    let pill_w = updates.pill_width(ui, config.language);
    let dev_w = if cfg!(debug_assertions) { 36.0 } else { 0.0 };
    let fixed_right_w = CAPTION_AND_TOOLS_W + changes_w + pill_w + dev_w;
    let avail_for_usage = (content.right() - fixed_right_w - slots.tabs_left).max(0.0);
    let usage_n = bar_usage_icon_count(running_usage.len(), avail_for_usage);
    let usage_w = usage_n as f32 * USAGE_ICON_PITCH;
    let voice_want = active_voice_agent.map_or(0, |a| a.button_count());
    let avail_for_voice = (avail_for_usage - usage_w).max(0.0);
    let voice_n = bar_usage_icon_count(voice_want, avail_for_voice);
    let voice_w = voice_n as f32 * USAGE_ICON_PITCH;
    // The right icons get their own slot; tabs shrink and are clipped to what is left, so
    // they can never slide under the icons and steal their hover.
    let right_rect = egui::Rect::from_min_max(
        egui::pos2(content.right() - fixed_right_w - usage_w - voice_w, content.top()),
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
            if show_reopen {
                let toggle = title_bar_reopen_toggle(slots.logo, content);
                if sidebar::sidebar_toggle(ui, toggle, false, config.language, "title_bar_sidebar_toggle").clicked()
                {
                    clicks.reopen_sidebar = true;
                }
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

        let track_h = TAB_PILL_H.min(content.height() - 4.0);
        let home_label = t(config.language, Msg::Home);
        let home_w = if config.show_home_tab {
            home_pill_width(ui, home_label)
        } else {
            0.0
        };
        let tab_projects: Vec<Option<String>> = workspace
            .tabs
            .iter()
            .map(tab_project_subtitle)
            .collect();
        let pill_ws: Vec<f32> = workspace
            .tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| {
                if bar_edit.id == Some(tab.id) {
                    rename_pill_width(session_pill_width(ui, &bar_edit.buf, None))
                } else {
                    session_pill_width(ui, tab.bar_title(), tab_projects[i].as_deref())
                }
            })
            .collect();
        let sep_count = (1..workspace.tabs.len())
            .filter(|&i| tab_project_boundary(&workspace.tabs, i))
            .count();
        let plus_w = 26.0;
        let inner_w = home_w + pill_ws.iter().sum::<f32>() + sep_count as f32 * PROJECT_SEP_W + plus_w;
        let cluster_w = inner_w + TRACK_PAD * 2.0;
        let lead = (ui.available_width() - cluster_w).max(0.0) * 0.5;
        ui.add_space(lead);
        let track_left = ui.cursor().left();
        let track = egui::Rect::from_min_max(
            egui::pos2(track_left, content.center().y - track_h * 0.5),
            egui::pos2(track_left + cluster_w, content.center().y + track_h * 0.5),
        );
        ui.painter().rect_filled(track, CornerRadius::same(ui_theme::RADIUS_PILL), ui_theme::SURFACE_1);
        let pill_slot = ui.painter().add(egui::Shape::Noop);
        let mut active_pill: Option<(Option<u64>, egui::Rect)> = None;
        let drag_lead_left = if show_reopen {
            slots.logo.right() + LOGO_TOGGLE_GAP + sidebar::TOGGLE_SIDE
        } else {
            slots.logo.right()
        };
        let drag_lead = egui::Rect::from_min_max(
            egui::pos2(drag_lead_left, content.top()),
            egui::pos2(track.left(), content.bottom()),
        );
        if drag_lead.width() > 0.5 {
            window_drag_handle(ui, drag_lead, ui.scope_id().with("bar_drag_lead"));
        }

        let mut rects: Vec<egui::Rect> = Vec::new();
        let mut drag_from = None;
        let mut commit: Option<(u64, String)> = None;
        let double_delay = ui.ctx().options(|o| o.input_options.max_double_click_delay as f32);

        if config.show_home_tab {
            let (home_rect, _) = ui.allocate_exact_size(Vec2::new(home_w, track_h), Sense::hover());
            let home_resp = ui.interact(
                home_rect,
                ui.scope_id().with("home_tab"),
                Sense::click().union(Sense::focusable_noninteractive()),
            );
            ui_theme::paint_focus_if_tab_nav(ui.painter(), &home_resp);
            let home_active = workspace.showing_home;
            let home_radius = CornerRadius::same(ui_theme::RADIUS_PILL);
            if home_active {
                active_pill = Some((None, home_rect));
            }
            let fade = ui_theme::hover_fade(ui.ctx(), home_resp.id.with("hover"), !home_active && home_resp.hovered());
            if fade > 0.01 {
                ui.painter().rect_filled(home_rect, home_radius, ui_theme::HOVER.gamma_multiply(fade));
            }
            ui.painter().text(
                home_rect.center(),
                egui::Align2::CENTER_CENTER,
                t(config.language, Msg::Home),
                egui::FontId::proportional(TAB_FONT),
                if home_active {
                    ui_theme::TAB_ACTIVE_FG
                } else {
                    ui_theme::TEXT
                },
            );
            if home_resp.clicked() {
                home_clicked = true;
            }
        }

        for (i, tab) in workspace.tabs.iter().enumerate() {
            if tab_project_boundary(&workspace.tabs, i) {
                let (sep_rect, _) = ui.allocate_exact_size(Vec2::new(PROJECT_SEP_W, track_h), Sense::hover());
                let neighbors_active = !workspace.showing_home && (active == i || active + 1 == i);
                if !neighbors_active {
                    ui.painter().vline(
                        sep_rect.center().x,
                        (sep_rect.top() + 7.0)..=(sep_rect.bottom() - 7.0),
                        Stroke::new(1.0, PROJECT_SEP_COLOR),
                    );
                }
            }
            let pill_w = pill_ws[i];
            let selected = !workspace.showing_home && i == active;
            let (icon, color, logo_key) = crate::logos::agent_visual(tab, config);
            let logo_tex = logo_key.and_then(|k| logos.get(ui.ctx(), k, 16.0));
            let pill_r = CornerRadius::same(ui_theme::RADIUS_PILL);

            // Hover allocation, then a stable id so a drag follows the tab after it moves.
            let (rect, _) = ui.allocate_exact_size(Vec2::new(pill_w, track_h), Sense::hover());
            let editing = bar_edit.id == Some(tab.id);
            let resp = ui.interact(
                rect,
                ui.scope_id().with(("tab", tab.id)),
                if editing {
                    Sense::hover()
                } else {
                    Sense::click_and_drag().union(Sense::focusable_noninteractive())
                },
            );
            rects.push(rect);
            let body = rect;
            if selected {
                active_pill = Some((Some(tab.id), body));
            }

            // Not `resp.hovered()`: that turns false while the pointer is on the close button.
            let tab_hovered = ui.rect_contains_pointer(rect);
            let fade = ui_theme::hover_fade(ui.ctx(), resp.id.with("hover"), tab_hovered && !selected);
            if fade > 0.01 {
                ui.painter().rect_filled(body, pill_r, ui_theme::HOVER.gamma_multiply(fade));
            }
            let title_color = if selected {
                ui_theme::TAB_ACTIVE_FG
            } else {
                ui_theme::TEXT
            };
            let muted_title = if selected {
                ui_theme::TAB_ACTIVE_FG
            } else if tab.unseen {
                ui_theme::TEXT
            } else {
                ui_theme::TEXT_MUTED
            };

            // X only on hover (pinned never). Don't reserve the slot while idle — that made
            // short titles like "Matias" ellipsize inside a min-width pill.
            let show_close = tab_hovered && !tab.pinned && !editing;
            let close_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - TAB_PAD_X, rect.center().y),
                Vec2::splat(18.0),
            );
            let title_right = if show_close {
                close_rect.left() - 4.0
            } else {
                rect.right() - TAB_PAD_X
            };
            let full_title = tab.bar_title();

            if editing {
                let icon_cx = rect.left() + TAB_PAD_X + 8.0;
                paint_tab_icon(
                    ui,
                    logo_tex.as_ref(),
                    logo_key,
                    icon,
                    color,
                    selected,
                    egui::pos2(icon_cx, rect.center().y),
                    16.0,
                    tab.status,
                    tab.needs_you_now(),
                    tab.unseen,
                );
                let title_x = rect.left() + TAB_PAD_X + 16.0 + 4.0;
                let edit_rect = egui::Rect::from_min_max(
                    egui::pos2(title_x, rect.top()),
                    egui::pos2(title_right, rect.bottom()),
                );
                match tab_rename_field(
                    ui,
                    ui.scope_id().with(("tab_rename", tab.id)),
                    edit_rect,
                    &mut bar_edit.buf,
                    &mut bar_edit.just_started,
                    title_color,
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
            } else {
                // Left-align always. Centering in a min-width pill ate the close slot and
                // truncated short titles like "Matias" even when the hug width was enough.
                let icon_center_x = rect.left() + TAB_PAD_X + 8.0;
                paint_tab_icon(
                    ui,
                    logo_tex.as_ref(),
                    logo_key,
                    icon,
                    color,
                    selected,
                    egui::pos2(icon_center_x, rect.center().y),
                    16.0,
                    tab.status,
                    tab.needs_you_now(),
                    tab.unseen,
                );
                let title_x = icon_center_x + 8.0 + 4.0;
                let title_color_use = if selected { title_color } else { muted_title };
                let proj_color = if selected {
                    TAB_PROJECT_ACTIVE
                } else {
                    TAB_PROJECT_INACTIVE
                };
                paint_tab_title(
                    ui,
                    full_title,
                    tab_projects[i].as_deref(),
                    rect,
                    title_x,
                    title_right,
                    title_color_use,
                    proj_color,
                    tab_hovered,
                    tab.id,
                );
            }

            ui_theme::paint_focus_if_tab_nav(ui.painter(), &resp);
            let close_id = ui.scope_id().with("tab_close").with(tab.id);
            let close_resp = ui.interact(
                close_rect,
                close_id,
                Sense::click().union(Sense::focusable_noninteractive()),
            );
            ui_theme::paint_focus_if_tab_nav(ui.painter(), &close_resp);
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
            let (pressed, released) = ui.input(|i| (i.pointer.any_pressed(), i.pointer.any_released()));
            let close_press = if pressed && released {
                close_resp.clicked()
            } else {
                pressed && close_resp.is_pointer_button_down_on()
            };
            let close_click = resp.middle_clicked() || (!tab.pinned && close_press);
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

        let pill_id = ui.scope_id().with("active_pill");
        match active_pill {
            Some((key, target)) => {
                let now = ui.input(|i| i.time);
                let prev = ui.data(|d| d.get_temp::<PillAnim>(pill_id));
                let (anim, running) = pill_step(prev, key, target, now, ui_theme::motion::reduced_motion());
                ui.data_mut(|d| d.insert_temp(pill_id, anim));
                ui.painter().set(
                    pill_slot,
                    egui::Shape::rect_filled(anim.shown, CornerRadius::same(ui_theme::RADIUS_PILL), ui_theme::TAB_ACTIVE_BG),
                );
                if running && ui.input(|i| i.focused) {
                    ui.ctx().request_repaint();
                }
            }
            None => ui.data_mut(|d| d.remove::<PillAnim>(pill_id)),
        }

        let plus = plus_in_track(ui, track_h, t(config.language, Msg::NewTabChord));
        if plus.clicked() {
            let profile = workspace.runnable_profile(&config.default_shell);
            workspace.new_session(ui.ctx(), &profile, config);
        }
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("ankar_plus_anchor"), plus.rect));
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
            if bar_tool_icon(ui, paint_settings_icon, t(config.language, Msg::SettingsChord)).clicked() {
                clicks.settings = true;
            }
            ui.add_space(6.0);
            if bar_tool_icon(ui, paint_stats_icon, t(config.language, Msg::AgentUsageChord)).clicked() {
                clicks.stats = true;
            }
            ui.add_space(6.0);
            let inbox_resp = bar_tool_icon(ui, paint_inbox_icon, t(config.language, Msg::Notifications));
            clicks.inbox = inbox_resp.clicked();
            clicks.inbox_rect = inbox_resp.rect;
            if inbox_unread && !inbox_open {
                ui.painter().circle_filled(
                    inbox_resp.rect.right_top() + egui::vec2(-4.0, 4.0),
                    3.0,
                    if inbox_needs { ui_theme::NEEDS } else { ui_theme::TEXT_MUTED },
                );
            }
            if let Some((galley, open)) = changes_label {
                ui.add_space(6.0);
                clicks.changes = changes::bar_button(ui, galley, open).clicked();
            }
            for &agent in running_usage[..usage_n].iter().rev() {
                ui.add_space(6.0);
                let (slot, resp) =
                    ui.allocate_exact_size(Vec2::splat(BAR_ICON_HIT), Sense::click_and_drag());
                let is_open = usage.open_agent == Some(agent);
                if is_open {
                    usage.open_anchor = slot;
                }
                if resp.hovered() || is_open {
                    ui.painter().rect_filled(
                        slot,
                        CornerRadius::same(ui_theme::RADIUS_ROW),
                        ui_theme::HOVER,
                    );
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
                let logo_rect = egui::Rect::from_center_size(slot.center(), Vec2::splat(14.0));
                let (icon, icon_color, key) = crate::logos::agent_visual_named(agent.as_str(), config);
                match key.and_then(|k| logos.get(ui.ctx(), k, 14.0)) {
                    Some(tex) => {
                        ui.painter().image(
                            tex.id(),
                            logo_rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    None => {
                        ui.painter().text(
                            logo_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            icon.codepoint().to_string(),
                            egui::FontId::new(13.0, egui::FontFamily::Name(ui_theme::FONT_ICONS.into())),
                            icon_color,
                        );
                    }
                }
                let entry = usage.get(agent);
                let dot_color = entry
                    .map(|e| e.dot_color())
                    .unwrap_or(crate::usage_limits::COLOR_GREY);
                let dot_center = egui::pos2(logo_rect.right() - 0.5, logo_rect.bottom() - 0.5);
                ui.painter().circle_filled(dot_center, 3.5, ui_theme::BG);
                ui.painter().circle_filled(dot_center, 2.5, dot_color);
                let tip = crate::usage_limits::usage_tooltip(agent, entry, config.language);
                resp.clone().on_hover_text(tip);
                if resp.clicked() {
                    usage.open_anchor = slot;
                    usage.toggle_popover(ui.ctx(), agent, config);
                }
            }
            if let Some(agent) = active_voice_agent {
                let caps = agent.capabilities();
                if voice_n >= 2 && caps.voice_chat {
                    ui.add_space(6.0);
                    let tip = crate::voice_controls::tooltip(
                        agent,
                        crate::voice_controls::VoiceAction::VoiceChat,
                        config.language,
                    );
                    if bar_tool_icon(ui, crate::voice_controls::paint_headset_icon, tip).clicked() {
                        clicks.voice_action = Some(crate::voice_controls::VoiceAction::VoiceChat);
                    }
                }
                if voice_n >= 1 && caps.record_prompt {
                    ui.add_space(6.0);
                    let tip = crate::voice_controls::tooltip(
                        agent,
                        crate::voice_controls::VoiceAction::RecordPrompt,
                        config.language,
                    );
                    if bar_tool_icon(ui, crate::voice_controls::paint_mic_icon, tip).clicked() {
                        clicks.voice_action =
                            Some(crate::voice_controls::VoiceAction::RecordPrompt);
                    }
                }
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
        clicks.tab = true;
    } else if let Some(i) = switch_to {
        workspace.active_tab = i;
        workspace.showing_home = false;
        clicks.tab = true;
    }
    if let Some(i) = close_idx {
        clicks.close_tab = workspace.tabs.get(i).map(|t| t.id);
    }
    clicks
}

/// State of the right-hand tab-bar buttons: the repo's (+N, -N) and whether the changes pane
/// shows here (`None` outside a git repo), and whether the inbox is open.
pub(crate) struct BarRight<'a> {
    pub(crate) changes: Option<((u32, u32), bool)>,
    pub(crate) inbox_open: bool,
    pub(crate) inbox_unread: bool,
    pub(crate) inbox_needs: bool,
    pub(crate) updates: &'a mut crate::update::UpdateState,
    pub(crate) usage: &'a mut crate::usage_limits::UsageLimits,
    pub(crate) running_usage: &'a [crate::agent_history::HistoryAgent],
    pub(crate) active_voice_agent: Option<crate::voice_controls::VoiceAgent>,
}

/// Right-hand tab-bar buttons clicked this frame.
pub(crate) struct BarClicks {
    pub(crate) reopen_sidebar: bool,
    pub(crate) stats: bool,
    pub(crate) settings: bool,
    pub(crate) changes: bool,
    pub(crate) inbox: bool,
    /// Home or a session tab was clicked. Settings must close.
    pub(crate) tab: bool,
    /// Where the inbox icon sits, to hang its panel under it.
    pub(crate) inbox_rect: egui::Rect,
    /// Tab id requested to close from X or middle-click.
    pub(crate) close_tab: Option<u64>,
    /// Native voice action clicked for the active Antigravity/Claude tab.
    pub(crate) voice_action: Option<crate::voice_controls::VoiceAction>,
}

impl Default for BarClicks {
    fn default() -> Self {
        Self {
            reopen_sidebar: false,
            stats: false,
            settings: false,
            changes: false,
            inbox: false,
            tab: false,
            inbox_rect: egui::Rect::NOTHING,
            close_tab: None,
            voice_action: None,
        }
    }
}

/// Where the tab bar's left controls go.
pub(crate) struct StripSlots {
    /// Full title-bar rect. Controls centre on this.
    pub(crate) content: egui::Rect,
    /// Dot-matrix title at the window's top-left.
    pub(crate) logo: egui::Rect,
    /// x where the first tab starts.
    pub(crate) tabs_left: f32,
}

pub(crate) fn strip_slots(bar: egui::Rect, show_reopen: bool) -> StripSlots {
    let content = bar;
    let logo_size = dotmatrix::measure("ANKAR", LOGO_DOT_PX);
    let logo = egui::Rect::from_min_size(
        egui::pos2(
            content.left() + LOGO_EDGE_INSET,
            content.center().y - logo_size.y * 0.5,
        ),
        logo_size,
    );
    let tabs_left = if show_reopen {
        logo.right() + LOGO_TOGGLE_GAP + sidebar::TOGGLE_SIDE + TOGGLE_TABS_GAP
    } else {
        logo.right() + 12.0
    };
    StripSlots {
        content,
        logo,
        tabs_left,
    }
}

fn title_bar_reopen_toggle(logo: egui::Rect, content: egui::Rect) -> egui::Rect {
    egui::Rect::from_center_size(
        egui::pos2(
            logo.right() + LOGO_TOGGLE_GAP + sidebar::TOGGLE_SIDE * 0.5,
            content.center().y,
        ),
        egui::Vec2::splat(sidebar::TOGGLE_SIDE),
    )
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

#[allow(clippy::too_many_arguments)]
fn paint_tab_icon(
    ui: &egui::Ui,
    logo: Option<&egui::TextureHandle>,
    logo_key: Option<&str>,
    icon: Icon,
    color: Color32,
    selected: bool,
    center: egui::Pos2,
    size: f32,
    status: SessionStatus,
    needs_you: bool,
    unseen: bool,
) {
    if let Some(tex) = logo {
        let img = egui::Rect::from_center_size(center, Vec2::splat(size));
        let tint = if selected && logo_key.is_some_and(crate::logos::logo_needs_dark_on_light_pill) {
            ui_theme::rgb(0x26, 0x26, 0x26)
        } else {
            Color32::WHITE
        };
        ui.painter().image(
            tex.id(),
            img,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            tint,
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
    // Small status badge on the icon (needs-you red / done muted / Working spinner).
    let badge = egui::pos2(center.x + size * 0.35, center.y - size * 0.35);
    match status {
        SessionStatus::Idle => {}
        SessionStatus::Finished => {
            ui.painter()
                .circle_filled(badge, 3.0, ui_theme::STATUS_DOT_OK);
        }
        SessionStatus::Waiting => {
            ui.painter()
                .circle_filled(badge, 3.0, waiting_badge_color(needs_you, unseen));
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
            if ui.input(|i| i.focused) && !crate::ui_theme::motion::reduced_motion() {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }
}

fn waiting_badge_color(needs_you: bool, unseen: bool) -> Color32 {
    if needs_you {
        ui_theme::WAITING
    } else if unseen {
        ui_theme::TEXT
    } else {
        ui_theme::TEXT_MUTED
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabTitleLayout {
    Fit,
    Truncate,
}

pub(crate) fn tab_title_layout(text_w: f32, max_w: f32) -> TabTitleLayout {
    if text_w <= max_w {
        TabTitleLayout::Fit
    } else {
        TabTitleLayout::Truncate
    }
}

/// Title text width inside a pill of the given outer width (idle, no close X).
#[cfg(test)]
pub(crate) fn tab_title_visible_width(pill_w: f32) -> f32 {
    (pill_w - TAB_PILL_CHROME).max(0.0)
}

/// Horizontal scroll offset for a marquee title (`t` in seconds). Zero when the text fits.
pub(crate) fn marquee_offset(t: f32, text_w: f32, visible_w: f32) -> f32 {
    let overflow = (text_w - visible_w).max(0.0);
    if overflow <= f32::EPSILON {
        return 0.0;
    }
    const PAUSE: f32 = 1.0;
    const SPEED: f32 = 30.0;
    let scroll = overflow / SPEED;
    let cycle = (PAUSE + scroll) * 2.0;
    let m = t % cycle;
    if m < PAUSE {
        0.0
    } else if m < PAUSE + scroll {
        -((m - PAUSE) * SPEED)
    } else if m < PAUSE * 2.0 + scroll {
        -overflow
    } else {
        -overflow + (m - PAUSE * 2.0 - scroll) * SPEED
    }
}

pub(crate) fn tab_project_subtitle(tab: &crate::layout::Tab) -> Option<String> {
    let proj = sidebar::project_group_key(&tab.project_key);
    if sidebar::same_project_group(tab.bar_title(), &proj) {
        None
    } else {
        Some(proj)
    }
}

pub(crate) fn tab_project_boundary(tabs: &[crate::layout::Tab], index: usize) -> bool {
    if index == 0 || index >= tabs.len() {
        return false;
    }
    let prev = sidebar::project_group_key(&tabs[index - 1].project_key);
    let curr = sidebar::project_group_key(&tabs[index].project_key);
    !sidebar::same_project_group(&prev, &curr)
}

pub(crate) fn stacked_line_tops(pill: egui::Rect, title_h: f32, proj_h: f32) -> (f32, f32) {
    let room = pill.height() - title_h - proj_h;
    let gap = if room >= 2.0 {
        1.0
    } else if room >= 1.0 {
        0.5
    } else {
        0.0
    };
    let total = title_h + gap + proj_h;
    let title_y = pill.center().y - total * 0.5;
    let proj_y = title_y + title_h + gap;
    (title_y, proj_y)
}

#[allow(clippy::too_many_arguments)]
fn paint_tab_title(
    ui: &egui::Ui,
    title: &str,
    project: Option<&str>,
    pill: egui::Rect,
    title_x: f32,
    title_right: f32,
    color: Color32,
    project_color: Color32,
    hovered: bool,
    tab_id: u64,
) {
    let visible_w = (title_right - title_x).max(0.0);
    if visible_w <= 0.0 {
        return;
    }
    if let Some(proj) = project {
        let title_font = egui::FontId::proportional(TAB_STACK_TITLE_FONT);
        let proj_font = egui::FontId::proportional(TAB_PROJECT_FONT);
        let full_galley = ui.fonts_mut(|f| f.layout_no_wrap(title.to_owned(), title_font.clone(), color));
        let shown_proj = ellipsize_with_font(ui, proj, proj_font.clone(), visible_w);
        let proj_galley = ui.fonts_mut(|f| f.layout_no_wrap(shown_proj, proj_font, project_color));
        let (title_y, proj_y) = stacked_line_tops(pill, full_galley.size().y, proj_galley.size().y);
        let text_w = full_galley.size().x;
        let title_clip = egui::Rect::from_min_max(
            egui::pos2(title_x, pill.top() + 1.0),
            egui::pos2(title_right, proj_y),
        );
        let title_painter = ui.painter().with_clip_rect(title_clip);
        match tab_title_layout(text_w, visible_w) {
            TabTitleLayout::Fit => {
                title_painter.galley(egui::pos2(title_x, title_y), full_galley, color);
            }
            TabTitleLayout::Truncate if hovered => {
                let hover_id = ui.scope_id().with(("tab_marquee", tab_id));
                let now = ui.input(|i| i.time);
                let elapsed = ui.data_mut(|d| {
                    let start: &mut Option<f64> = d.get_temp_mut_or_default(hover_id);
                    if start.is_none() {
                        *start = Some(now);
                    }
                    (now - start.unwrap()) as f32
                });
                let offset = marquee_offset(elapsed, text_w, visible_w);
                title_painter.galley(egui::pos2(title_x + offset, title_y), full_galley, color);
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(32));
            }
            TabTitleLayout::Truncate => {
                ui.data_mut(|d| d.remove::<Option<f64>>(ui.scope_id().with(("tab_marquee", tab_id))));
                let shown = ellipsize_with_font(ui, title, title_font.clone(), visible_w);
                let galley = ui.fonts_mut(|f| f.layout_no_wrap(shown, title_font, color));
                title_painter.galley(egui::pos2(title_x, title_y), galley, color);
            }
        }
        let proj_clip = egui::Rect::from_min_max(
            egui::pos2(title_x, proj_y),
            egui::pos2(title_right, pill.bottom() - 1.0),
        );
        ui.painter()
            .with_clip_rect(proj_clip)
            .galley(egui::pos2(title_x, proj_y), proj_galley, project_color);
        return;
    }

    let font = egui::FontId::proportional(TAB_FONT);
    let full_galley = ui.fonts_mut(|f| f.layout_no_wrap(title.to_owned(), font.clone(), color));
    let text_w = full_galley.size().x;
    let clip = egui::Rect::from_min_max(
        egui::pos2(title_x, pill.top() + 2.0),
        egui::pos2(title_right, pill.bottom() - 2.0),
    );
    let painter = ui.painter().with_clip_rect(clip);
    match tab_title_layout(text_w, visible_w) {
        TabTitleLayout::Fit => {
            let y = title_baseline_center(pill, &full_galley);
            painter.galley(egui::pos2(title_x, y), full_galley, color);
        }
        TabTitleLayout::Truncate if hovered => {
            let hover_id = ui.scope_id().with(("tab_marquee", tab_id));
            let now = ui.input(|i| i.time);
            let elapsed = ui.data_mut(|d| {
                let start: &mut Option<f64> = d.get_temp_mut_or_default(hover_id);
                if start.is_none() {
                    *start = Some(now);
                }
                (now - start.unwrap()) as f32
            });
            let offset = marquee_offset(elapsed, text_w, visible_w);
            let y = title_baseline_center(pill, &full_galley);
            painter.galley(egui::pos2(title_x + offset, y), full_galley, color);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(32));
        }
        TabTitleLayout::Truncate => {
            ui.data_mut(|d| d.remove::<Option<f64>>(ui.scope_id().with(("tab_marquee", tab_id))));
            let shown = ellipsize_with_font(ui, title, font.clone(), visible_w);
            let galley = ui.fonts_mut(|f| f.layout_no_wrap(shown, font, color));
            let y = title_baseline_center(pill, &galley);
            painter.galley(egui::pos2(title_x, y), galley, color);
        }
    }
}

/// 16 px inner boxes for settings, stats, and inbox (left → right).
#[cfg(test)]
pub(crate) fn title_bar_tool_icon_boxes(bar: egui::Rect) -> [egui::Rect; 3] {
    let content = strip_slots(bar, false).content;
    let mut right = content.right() - 3.0 * WIN_BTN_W - 6.0;
    let mut boxes = [egui::Rect::NOTHING; 3];
    for slot in &mut boxes {
        right -= BAR_ICON_HIT;
        let hit = egui::Rect::from_min_size(egui::pos2(right, content.top()), Vec2::new(BAR_ICON_HIT, content.height()));
        *slot = egui::Rect::from_center_size(hit.center(), Vec2::splat(16.0));
        right -= 6.0;
    }
    boxes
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
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(WIN_BTN_W, TAB_BAR_H), Sense::click());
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

fn bar_tool_icon(
    ui: &mut egui::Ui,
    paint: fn(&egui::Painter, egui::Pos2, Color32),
    tip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BAR_ICON_HIT), Sense::click());
    let fade = ui_theme::hover_fade(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let color = ui_theme::mix_color(ui_theme::TEXT_MUTED, ui_theme::TEXT, fade);
    paint(ui.painter(), rect.center(), color);
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    resp.on_hover_text(tip)
}

fn paint_settings_icon(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let stroke = Stroke::new(BAR_ICON_STROKE, color);
    let teeth = 8;
    let body_r = 4.75;
    let tooth_half = 1.1;
    let tooth_depth = 2.0;
    for i in 0..teeth {
        let a = TAU * i as f32 / teeth as f32 - FRAC_PI_2;
        let (s, c) = a.sin_cos();
        let radial = egui::vec2(c, s);
        let tangent = egui::vec2(-s, c);
        let mid = center + radial * (body_r + tooth_depth * 0.35);
        let corners = [
            mid + tangent * tooth_half - radial * tooth_depth * 0.5,
            mid + tangent * tooth_half + radial * tooth_depth * 0.5,
            mid - tangent * tooth_half + radial * tooth_depth * 0.5,
            mid - tangent * tooth_half - radial * tooth_depth * 0.5,
        ];
        painter.add(egui::Shape::convex_polygon(corners.to_vec(), color, Stroke::NONE));
    }
    painter.circle_stroke(center, body_r, stroke);
    painter.circle_stroke(center, 2.2, stroke);
}

fn paint_stats_icon(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let dot = BAR_ICON_STROKE * 0.5;
    for (dx, count) in [(-4.5_f32, 2_u32), (0.0, 3), (4.5, 1)] {
        for row in 0..count {
            let y = center.y + 5.0 - row as f32 * 3.0;
            painter.circle_filled(egui::pos2(center.x + dx, y), dot, color);
        }
    }
}

fn paint_inbox_icon(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let stroke = Stroke::new(BAR_ICON_STROKE, color);
    let apex = center + egui::vec2(0.0, -6.0);
    let shoulder_l = center + egui::vec2(-4.0, -1.5);
    let shoulder_r = center + egui::vec2(4.0, -1.5);
    let neck_l = center + egui::vec2(-4.5, 2.0);
    let neck_r = center + egui::vec2(4.5, 2.0);
    let flare_l = center + egui::vec2(-6.0, 4.5);
    let flare_r = center + egui::vec2(6.0, 4.5);
    painter.line_segment([shoulder_l, apex], stroke);
    painter.line_segment([apex, shoulder_r], stroke);
    painter.line_segment([shoulder_l, neck_l], stroke);
    painter.line_segment([shoulder_r, neck_r], stroke);
    painter.line_segment([neck_l, flare_l], stroke);
    painter.line_segment([neck_r, flare_r], stroke);
    painter.line_segment([flare_l, flare_r], stroke);
    painter.circle_filled(center + egui::vec2(0.0, 3.5), 1.0, color);
}

const PILL_SLIDE_SECS: f32 = 0.16;

/// Active pill: `shown` slides from `from` toward the active tab's rect after a switch.
#[derive(Clone, Copy, Debug)]
struct PillAnim {
    key: Option<u64>,
    from: egui::Rect,
    shown: egui::Rect,
    start: f64,
}

/// Next pill state and whether it still slides. No previous pill (first frame): snap.
/// Same active tab: follows its rect directly (window resize, reorder) without sliding.
fn pill_step(prev: Option<PillAnim>, key: Option<u64>, target: egui::Rect, now: f64, reduced: bool) -> (PillAnim, bool) {
    let mut a = match prev {
        Some(p) if p.key != key => PillAnim { key, from: p.shown, shown: p.shown, start: now },
        Some(p) => p,
        None => PillAnim { key, from: target, shown: target, start: now },
    };
    let (e, running) = ui_theme::motion::sample_with((now - a.start) as f32, PILL_SLIDE_SECS, reduced);
    if !running {
        a.from = target;
    }
    a.shown = ui_theme::motion::lerp_rect(a.from, target, e);
    (a, running && a.from != target)
}

fn plus_in_track(ui: &mut egui::Ui, track_h: f32, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(26.0, track_h), Sense::click());
    let fade = ui_theme::hover_fade(ui.ctx(), resp.id.with("hover"), resp.hovered());
    if fade > 0.01 {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_PILL), ui_theme::HOVER.gamma_multiply(fade));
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

fn ellipsize_with_font(ui: &egui::Ui, text: &str, font: egui::FontId, max_w: f32) -> String {
    let fits = |s: &str| {
        let galley = ui.fonts_mut(|f| f.layout_no_wrap(s.to_owned(), font.clone(), ui_theme::TEXT));
        galley.size().x <= max_w
    };
    if fits(text) {
        return text.to_owned();
    }
    let mut s = text.to_owned();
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
    let font = egui::FontId::proportional(TAB_FONT);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(label.to_owned(), font, ui_theme::TEXT));
    (TAB_PAD_X + galley.size().x + TAB_PAD_X).clamp(52.0, TAB_PILL_MAX)
}

fn session_pill_width(ui: &egui::Ui, title: &str, project: Option<&str>) -> f32 {
    let text_w = if let Some(proj) = project {
        let title_font = egui::FontId::proportional(TAB_STACK_TITLE_FONT);
        let proj_font = egui::FontId::proportional(TAB_PROJECT_FONT);
        let title_w = ui
            .fonts_mut(|f| f.layout_no_wrap(title.to_owned(), title_font, ui_theme::TEXT))
            .size()
            .x;
        let proj_w = ui
            .fonts_mut(|f| f.layout_no_wrap(proj.to_owned(), proj_font, ui_theme::TEXT))
            .size()
            .x;
        title_w.max(proj_w)
    } else {
        let font = egui::FontId::proportional(TAB_FONT);
        ui.fonts_mut(|f| f.layout_no_wrap(title.to_owned(), font, ui_theme::TEXT))
            .size()
            .x
    };
    (TAB_PILL_CHROME + text_w).clamp(TAB_PILL_MIN, TAB_PILL_MAX)
}

/// Pill width while renaming: roomy enough that the field never scrolls the first letters away.
fn rename_pill_width(hug: f32) -> f32 {
    hug.clamp(TAB_RENAME_MIN, TAB_PILL_MAX)
}

/// One text row centred on the pill, so the caret lines up with the normal title.
fn rename_field_rect(pill: egui::Rect, row_h: f32) -> egui::Rect {
    let h = row_h.min(pill.height());
    egui::Rect::from_x_y_ranges(pill.x_range(), pill.center().y - h * 0.5..=pill.center().y + h * 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_tab_badge_is_red_only_when_it_needs_you() {
        assert_eq!(waiting_badge_color(true, false), ui_theme::WAITING);
        assert_eq!(waiting_badge_color(true, true), ui_theme::WAITING);
        assert_eq!(waiting_badge_color(false, false), ui_theme::TEXT_MUTED);
        assert_eq!(waiting_badge_color(false, true), ui_theme::TEXT);
    }

    #[test]
    fn tab_project_subtitle_hides_when_same_as_title() {
        let mut ws = crate::layout::tests::bare(&[("antigravity", false), ("Terminal", false)]);
        ws.tabs[0].project_key = r"C:\Programacion\terminal".into();
        ws.tabs[1].project_key = r"C:\Programacion\terminal".into();
        assert_eq!(tab_project_subtitle(&ws.tabs[0]).as_deref(), Some("terminal"));
        assert_eq!(tab_project_subtitle(&ws.tabs[1]), None);
    }

    #[test]
    fn tab_project_boundary_detects_project_changes() {
        let mut ws = crate::layout::tests::bare(&[("a", false), ("b", false), ("c", false)]);
        ws.tabs[0].project_key = r"C:\Programacion\terminal".into();
        ws.tabs[1].project_key = "c:/programacion/Terminal".into();
        ws.tabs[2].project_key = r"C:\Work\PlataformaJuegos".into();
        assert!(!tab_project_boundary(&ws.tabs, 0));
        assert!(!tab_project_boundary(&ws.tabs, 1));
        assert!(tab_project_boundary(&ws.tabs, 2));
        assert!(!tab_project_boundary(&ws.tabs, 3));
    }

    #[test]
    fn stacked_line_tops_stay_inside_pill_without_overlap() {
        let pill = egui::Rect::from_min_size(egui::pos2(0.0, 3.0), Vec2::new(140.0, TAB_PILL_H));
        let title_h = 14.0;
        let proj_h = 11.0;
        let (title_y, proj_y) = stacked_line_tops(pill, title_h, proj_h);
        assert!(title_y >= pill.top(), "title top {title_y} above pill {}", pill.top());
        assert!(proj_y >= title_y + title_h, "lines overlap: title ends {} proj starts {proj_y}", title_y + title_h);
        assert!(proj_y + proj_h <= pill.bottom(), "project bottom {} past pill {}", proj_y + proj_h, pill.bottom());
    }

    #[test]
    fn rename_field_sits_centred_inside_the_pill() {
        let ctx = egui::Context::default();
        let pill = egui::Rect::from_min_size(egui::pos2(40.0, 6.0), Vec2::new(160.0, TAB_PILL_H));
        let id = egui::Id::unique("rename_test");
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 60.0))),
            ..Default::default()
        };
        let mut buf = "Matias".to_string();
        for _ in 0..2 {
            let mut started = false;
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                tab_rename_field(ui, id, pill, &mut buf, &mut started, Color32::BLACK);
            });
            out.textures_delta.clear();
        }
        let field = ctx.read_response(id).expect("rename field drawn").rect;
        assert!(pill.contains_rect(field), "{field:?} pokes out of {pill:?}");
        assert!((field.center().y - pill.center().y).abs() < 0.5, "{field:?} not centred in {pill:?}");
        assert!(field.height() < pill.height());
    }

    #[test]
    fn rename_pill_is_roomy_but_capped() {
        assert_eq!(rename_pill_width(TAB_PILL_MIN), TAB_RENAME_MIN);
        assert_eq!(rename_pill_width(200.0), 200.0);
        assert_eq!(rename_pill_width(400.0), TAB_PILL_MAX);
    }

    #[test]
    fn active_pill_snaps_first_then_slides_and_settles() {
        let home = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(60.0, 28.0));
        let tab = egui::Rect::from_min_size(egui::pos2(100.0, 0.0), Vec2::new(120.0, 28.0));
        let (a, running) = pill_step(None, None, home, 0.0, false);
        assert_eq!(a.shown, home, "first frame snaps");
        assert!(!running);
        let (a, running) = pill_step(Some(a), Some(7), tab, 1.0, false);
        assert_eq!(a.shown, home, "switch starts from the old pill");
        assert!(running);
        let (mid, running) = pill_step(Some(a), Some(7), tab, 1.08, false);
        assert!(running && mid.shown.left() > 0.0 && mid.shown.left() < 100.0);
        let (end, running) = pill_step(Some(mid), Some(7), tab, 1.16, false);
        assert_eq!(end.shown, tab);
        assert!(!running, "settled: no more repaints");
        let moved = tab.translate(Vec2::new(30.0, 0.0));
        let (follow, running) = pill_step(Some(end), Some(7), moved, 5.0, false);
        assert_eq!(follow.shown, moved, "same tab follows a resize without sliding");
        assert!(!running);
        let (snap, running) = pill_step(Some(end), None, home, 6.0, true);
        assert_eq!(snap.shown, home, "reduced motion snaps");
        assert!(!running);
    }

    #[test]
    fn tab_title_layout_fit_and_truncate() {
        let max = tab_title_visible_width(TAB_PILL_MAX);
        assert_eq!(tab_title_layout(max, max), TabTitleLayout::Fit);
        assert_eq!(tab_title_layout(max - 0.5, max), TabTitleLayout::Fit);
        assert_eq!(tab_title_layout(max + 0.5, max), TabTitleLayout::Truncate);
        assert_eq!(tab_title_layout(40.0, 40.0), TabTitleLayout::Fit);
        assert_eq!(tab_title_layout(41.0, 40.0), TabTitleLayout::Truncate);
    }

    #[test]
    fn tab_pill_min_hugs_short_title_and_fits_opencode() {
        assert!((TAB_PILL_MIN - 96.0).abs() < f32::EPSILON);
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        ctx.begin_pass(raw);
        let font = egui::FontId::proportional(TAB_FONT);
        let measure = |s: &str| {
            ctx.fonts_mut(|f| {
                f.layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE)
                    .size()
                    .x
            })
        };
        for name in ["Matias", "junie", "opencode", "medicitas-estudio-defensa"] {
            let text_w = measure(name);
            let pill = (TAB_PILL_CHROME + text_w).clamp(TAB_PILL_MIN, TAB_PILL_MAX);
            let visible = tab_title_visible_width(pill);
            if text_w <= tab_title_visible_width(TAB_PILL_MAX) {
                assert_eq!(
                    tab_title_layout(text_w, visible),
                    TabTitleLayout::Fit,
                    "{name} ({text_w}) must fit in pill {pill} (visible {visible})"
                );
            } else {
                assert_eq!(
                    tab_title_layout(text_w, visible),
                    TabTitleLayout::Truncate,
                    "{name} should ellipsize only past max"
                );
                assert!((pill - TAB_PILL_MAX).abs() < f32::EPSILON);
            }
        }
        let junie = measure("junie");
        assert!(
            TAB_PILL_CHROME + junie < TAB_PILL_MIN + 0.5,
            "short title junie should hug below min width"
        );
        let opencode = measure("opencode");
        let opencode_pill = (TAB_PILL_CHROME + opencode).clamp(TAB_PILL_MIN, TAB_PILL_MAX);
        assert!(
            opencode_pill > TAB_PILL_MIN + 0.5,
            "opencode pill should grow past the hugged minimum"
        );
        let matias = measure("Matias");
        let matias_pill = (TAB_PILL_CHROME + matias).clamp(TAB_PILL_MIN, TAB_PILL_MAX);
        assert!(
            tab_title_layout(matias, tab_title_visible_width(matias_pill)) == TabTitleLayout::Fit,
            "Matias must not ellipsize"
        );
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
    }

    #[test]
    fn marquee_pauses_at_ends_and_stays_within_overflow() {
        let visible = 50.0;
        let text = 110.0;
        let overflow = text - visible;
        assert_eq!(marquee_offset(0.0, text, visible), 0.0);
        assert_eq!(marquee_offset(0.5, text, visible), 0.0);
        let mid = 1.0 + overflow / 60.0;
        let at_mid = marquee_offset(mid, text, visible);
        assert!(at_mid <= 0.0 && at_mid >= -overflow);
        let end_pause = 1.0 + overflow / 30.0;
        assert_eq!(marquee_offset(end_pause, text, visible), -overflow);
        for step in 0..40 {
            let t = step as f32 * 0.2;
            let off = marquee_offset(t, text, visible);
            assert!(off <= 0.0 && off >= -overflow - 0.01, "t={t} off={off}");
        }
        assert_eq!(marquee_offset(100.0, 40.0, 50.0), 0.0);
    }

    #[test]
    fn bar_usage_icons_hide_before_window_buttons_when_narrow() {
        assert_eq!(bar_usage_icon_count(0, 200.0), 0);
        assert_eq!(bar_usage_icon_count(3, 10.0), 0);
        assert_eq!(bar_usage_icon_count(3, USAGE_ICON_PITCH), 1);
        assert_eq!(bar_usage_icon_count(3, USAGE_ICON_PITCH * 2.0), 2);
        assert_eq!(bar_usage_icon_count(3, 200.0), 3);
    }

    #[test]
    fn usage_icons_render_with_fullscreen_agent_and_leave_no_gap_without() {
        use crate::agent_history::HistoryAgent;
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut ws = crate::layout::tests::bare(&[("agy", false)]);
        ws.tabs[0].command = Some("agy".into());
        let config = Config::default();
        let mut logos = LogoAtlas::new(&ctx, Vec::new());
        let mut updates = crate::update::UpdateState::load();
        let stats = std::sync::Arc::new(std::sync::Mutex::new(crate::stats::AnkarStatsStore::default()));
        let mut usage = crate::usage_limits::UsageLimits::new(stats);
        usage.load_sample();
        let mut show_menu = false;
        let bar = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1100.0, TAB_BAR_H));
        let running = [HistoryAgent::Antigravity, HistoryAgent::Copilot];

        let mut out_with = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bar),
                ..Default::default()
            },
            |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
                    let _ = draw_tab_bar(
                        ui,
                        &mut ws,
                        &mut show_menu,
                        &config,
                        &mut logos,
                        true,
                        BarRight {
                            changes: Some(((0, 0), false)),
                            inbox_open: false,
                            inbox_unread: false,
                            inbox_needs: false,
                            updates: &mut updates,
                            usage: &mut usage,
                            running_usage: &running,
                            active_voice_agent: None,
                        },
                    );
                });
            },
        );
        out_with.textures_delta.clear();
        let anchor_with = usage.open_anchor;
        assert!(anchor_with.is_positive(), "usage icon should be laid out with fullscreen agent");
        assert!((anchor_with.center().y - bar.center().y).abs() < 1.0);

        // Clicking and double-clicking the usage icon must not emit StartDrag or Maximized.
        let click_pos = anchor_with.center();
        let evs = vec![
            egui::Event::PointerMoved(click_pos),
            egui::Event::PointerButton { pos: click_pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
            egui::Event::PointerButton { pos: click_pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
            egui::Event::PointerButton { pos: click_pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
            egui::Event::PointerButton { pos: click_pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
        ];
        let mut out_click = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bar),
                events: evs,
                ..Default::default()
            },
            |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
                    let _ = draw_tab_bar(
                        ui,
                        &mut ws,
                        &mut show_menu,
                        &config,
                        &mut logos,
                        true,
                        BarRight {
                            changes: Some(((0, 0), false)),
                            inbox_open: false,
                            inbox_unread: false,
                            inbox_needs: false,
                            updates: &mut updates,
                            usage: &mut usage,
                            running_usage: &running,
                            active_voice_agent: None,
                        },
                    );
                });
            },
        );
        out_click.textures_delta.clear();
        let cmds = out_click.viewport_output.values().flat_map(|v| &v.commands);
        for cmd in cmds {
            assert!(
                !matches!(cmd, egui::ViewportCommand::StartDrag | egui::ViewportCommand::Maximized(_)),
                "unexpected viewport command from usage icon click: {cmd:?}"
            );
        }

        // Without running agents, usage icons reserve zero width (no gap).
        usage.open_anchor = egui::Rect::NOTHING;
        let mut out_empty = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bar),
                ..Default::default()
            },
            |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
                    let _ = draw_tab_bar(
                        ui,
                        &mut ws,
                        &mut show_menu,
                        &config,
                        &mut logos,
                        true,
                        BarRight {
                            changes: Some(((0, 0), false)),
                            inbox_open: false,
                            inbox_unread: false,
                            inbox_needs: false,
                            updates: &mut updates,
                            usage: &mut usage,
                            running_usage: &[],
                            active_voice_agent: None,
                        },
                    );
                });
            },
        );
        out_empty.textures_delta.clear();
        assert!(!usage.open_anchor.is_positive(), "no icon should be laid out without agents");
    }

    #[test]
    fn tab_bar_voice_buttons_render_for_antigravity_and_report_clicks() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut ws = crate::layout::tests::bare(&[("Antigravity", false)]);
        let config = Config::default();
        let mut logos = LogoAtlas::new(&ctx, Vec::new());
        let mut updates = crate::update::UpdateState::load();
        let mut usage = crate::usage_limits::UsageLimits::new(std::sync::Arc::new(
            std::sync::Mutex::new(crate::stats::AnkarStatsStore::default()),
        ));
        let mut show_menu = false;
        let bar = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1100.0, TAB_BAR_H));

        let mut out_none = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bar),
                ..Default::default()
            },
            |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
                    let clicks = draw_tab_bar(
                        ui,
                        &mut ws,
                        &mut show_menu,
                        &config,
                        &mut logos,
                        true,
                        BarRight {
                            changes: None,
                            inbox_open: false,
                            inbox_unread: false,
                            inbox_needs: false,
                            updates: &mut updates,
                            usage: &mut usage,
                            running_usage: &[],
                            active_voice_agent: None,
                        },
                    );
                    assert!(clicks.voice_action.is_none());
                });
            },
        );
        out_none.textures_delta.clear();

        let mut out_agy = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bar),
                ..Default::default()
            },
            |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
                    let clicks = draw_tab_bar(
                        ui,
                        &mut ws,
                        &mut show_menu,
                        &config,
                        &mut logos,
                        true,
                        BarRight {
                            changes: None,
                            inbox_open: false,
                            inbox_unread: false,
                            inbox_needs: false,
                            updates: &mut updates,
                            usage: &mut usage,
                            running_usage: &[],
                            active_voice_agent: Some(crate::voice_controls::VoiceAgent::Antigravity),
                        },
                    );
                    assert!(clicks.voice_action.is_none());
                });
            },
        );
        out_agy.textures_delta.clear();
        assert!(
            out_agy.shapes.len() > out_none.shapes.len(),
            "Antigravity voice buttons should paint icons in the tab bar"
        );
    }
}
