//! Sidebar rows: projects, sessions, archived, inline rename and the session context menu.

use super::*;

/// Archived rows on the black column, above the launchers. No card and no header.
pub(super) fn draw_archived_inline(
    ui: &mut Ui,
    rect: Rect,
    sidebar: &mut SidebarState,
    config: &Config,
    logos: &mut LogoAtlas,
    restore: &mut Option<usize>,
    forget: &mut Option<usize>,
) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(rect);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.set_width(rect.width());
        let n = sidebar.archived.len();
        if n == 0 {
            let font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
            let max_w = (rect.width() - SHELL_PAD * 2.0).max(0.0);
            let shown = ellipsize(ui, t(config.language, Key::NoArchivedSessions), font.clone(), max_w);
            ui.painter().text(
                egui::pos2(rect.left() + SHELL_PAD, rect.center().y),
                Align2::LEFT_CENTER,
                shown,
                font,
                ui_theme::TEXT_MUTED,
            );
            return;
        }
        let mut list = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for i in 0..n {
                draw_archived_row(ui, sidebar, config, logos, i, restore, forget);
            }
        };
        if n as f32 * ROW_H <= rect.height() + 0.5 {
            list(ui);
        } else {
            egui::ScrollArea::vertical()
                .id_salt("sidebar_archived")
                .max_height(rect.height())
                .auto_shrink([false, false])
                .show(ui, list);
        }
    });
}

pub(super) fn draw_archived_row(
    ui: &mut Ui,
    sidebar: &mut SidebarState,
    config: &Config,
    logos: &mut LogoAtlas,
    idx: usize,
    restore: &mut Option<usize>,
    forget: &mut Option<usize>,
) {
    let name = {
        let Some(arch) = sidebar.archived.get(idx) else {
            return;
        };
        arch.name.clone()
    };
    let (agent_icon, agent_color, logo_key) = crate::logos::agent_visual_named(&name, config);
    let logo_tex = logo_key.and_then(|k| logos.get(ui.ctx(), k, LOGO_PX));
    let full = ui.available_rect_before_wrap();
    let row_rect = Rect::from_min_size(full.min, Vec2::new(full.width(), ROW_H));
    ui.advance_cursor_after_rect(row_rect);
    let resp = ui.interact(row_rect, archived_row_id(idx), Sense::hover());
    let row_hovered = ui.rect_contains_pointer(row_rect);
    let title_font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let l = row_layout(row_rect);
    let title_y = l.icon_y;
    let text_left = row_rect.left() + SHELL_PAD + LOGO_PX + 8.0;
    let title_end = if row_hovered {
        l.pin_x - ACTION_HALF - 4.0
    } else {
        row_rect.right() - SHELL_PAD
    };
    let text_w = (title_end - text_left).max(0.0);
    let restore_r = Rect::from_center_size(egui::pos2(l.archive_x, l.icon_y), Vec2::splat(18.0));
    let trash_r = Rect::from_center_size(egui::pos2(l.pin_x, l.icon_y), Vec2::splat(18.0));
    let glyph_rect = Rect::from_center_size(
        egui::pos2(row_rect.left() + SHELL_PAD + LOGO_PX * 0.5, l.icon_y),
        Vec2::splat(LOGO_PX),
    );

    {
        let painter = ui.painter();
        let bg = Rect::from_min_max(
            egui::pos2(row_rect.left() + 4.0, row_rect.top() + 1.0),
            egui::pos2(row_rect.right() - 4.0, row_rect.bottom() - 1.0),
        );
        let fade = ui_theme::hover_fade(ui.ctx(), ui.scope_id().with(("arch_row_hover", idx)), row_hovered);
        if fade > 0.01 {
            painter.rect_filled(
                bg,
                CornerRadius::same(ui_theme::RADIUS_ROW),
                ui_theme::ROW_HOVER.gamma_multiply(fade),
            );
        }
        if let Some(tex) = logo_tex.as_ref() {
            painter.image(
                tex.id(),
                glyph_rect,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::from_white_alpha(130),
            );
        } else {
            painter.text(
                glyph_rect.center(),
                Align2::CENTER_CENTER,
                agent_icon.codepoint().to_string(),
                FontId::new(16.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                agent_color.gamma_multiply(0.55),
            );
        }
        let title = ellipsize(ui, &name, title_font.clone(), text_w);
        painter.text(
            egui::pos2(text_left, title_y),
            Align2::LEFT_CENTER,
            title,
            title_font,
            ui_theme::TEXT_MUTED,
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
        let sid = archived_row_id(idx);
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
pub(super) fn set_project_expanded(
    sidebar: &mut SidebarState,
    workspace: &mut Workspace,
    key: &str,
    expanded: bool,
) {
    if expanded {
        if !sidebar.expanded_projects.iter().any(|g| super::same_project_group(g, key)) {
            sidebar.expanded_projects.push(key.to_string());
        }
    } else {
        sidebar.expanded_projects.retain(|g| !super::same_project_group(g, key));
    }
    workspace.mark_dirty();
}

pub(super) fn project_cwd(workspace: &Workspace, indices: &[usize]) -> Option<PathBuf> {
    indices.iter().find_map(|&i| {
        let tab = workspace.tabs.get(i)?;
        tab.cwd.clone().or_else(|| {
            let pk = tab.project_key.as_str();
            if pk != "(no project)" && !pk.is_empty() {
                Some(PathBuf::from(pk))
            } else {
                None
            }
        })
    })
}

pub(super) fn draw_projects_section_header(
    ui: &mut Ui,
    lang: crate::i18n::Language,
    add_folder: &mut bool,
) {
    let row = ui.available_rect_before_wrap();
    let (hdr_rect, _) = ui.allocate_exact_size(Vec2::new(row.width(), GROUP_H), Sense::hover());
    let painter = ui.painter();
    let font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
    let y = hdr_rect.center().y;
    let x = hdr_rect.left() + ui_theme::CHROME_INSET;
    let title = t(lang, Key::Projects).to_uppercase();
    let plus_r = Rect::from_center_size(
        egui::pos2(hdr_rect.right() - ui_theme::CHROME_INSET - 7.0, y),
        Vec2::splat(18.0),
    );
    let max_w = (plus_r.left() - 6.0 - x).max(0.0);
    let shown = ellipsize(ui, &title, font.clone(), max_w);
    painter.text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        shown,
        font,
        ui_theme::TEXT_MUTED,
    );
    let plus = ui
        .interact(
            plus_r,
            ui.scope_id().with("projects_add_folder"),
            Sense::click(),
        )
        .on_hover_text(t(lang, Key::NewSessionInFolder));
    paint_plus(painter, plus_r.center(), ui_theme::TEXT_MUTED);
    ui_theme::paint_focus_if_keyboard(ui.painter(), &plus);
    if plus.clicked() {
        *add_folder = true;
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_project_row(
    ui: &mut Ui,
    lang: crate::i18n::Language,
    name: &str,
    _expanded: bool,
    open_t: f32,
    force_hover: bool,
    toggled: &mut bool,
    spawn_here: &mut bool,
) {
    let row = ui.available_rect_before_wrap();
    let (row_rect, resp) =
        ui.allocate_exact_size(Vec2::new(row.width(), PROJECT_ROW_H), Sense::click());
    let row_hovered = force_hover || ui.rect_contains_pointer(row_rect);
    let painter = ui.painter();
    let y = row_rect.center().y;
    let mut x = row_rect.left() + ui_theme::CHROME_INSET;
    let icon_font = FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into()));
    let slot = 14.0;
    if row_hovered {
        paint_chevron(
            painter,
            egui::pos2(x + slot * 0.5, y),
            open_t,
            ui_theme::TEXT_MUTED,
        );
    } else {
        painter.text(
            egui::pos2(x + slot * 0.5, y),
            Align2::CENTER_CENTER,
            Icon::Folder.codepoint().to_string(),
            icon_font,
            ui_theme::TEXT_MUTED,
        );
    }
    x += slot + 6.0;
    let plus_r = Rect::from_center_size(
        egui::pos2(row_rect.right() - ui_theme::CHROME_INSET - 7.0, y),
        Vec2::splat(18.0),
    );
    let name_font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let max_w = (plus_r.left() - 6.0 - x).max(0.0);
    let shown = ellipsize(ui, name, name_font.clone(), max_w);
    painter.text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        shown,
        name_font,
        ui_theme::TEXT,
    );
    let plus = ui
        .interact(
            plus_r,
            ui.scope_id().with(("proj_plus", name)),
            Sense::click(),
        )
        .on_hover_text(t(lang, Key::NewSession));
    if row_hovered {
        paint_plus(painter, plus_r.center(), ui_theme::TEXT_MUTED);
        ui_theme::paint_focus_if_keyboard(ui.painter(), &plus);
    }
    if plus.clicked() {
        *spawn_here = true;
    } else if resp.clicked() {
        *toggled = true;
    }
}

pub(super) fn draw_group_header(
    ui: &mut Ui,
    name: &str,
    open_t: f32,
    interactive: bool,
    mut on_toggle: impl FnMut(),
) {
    let row = ui.available_rect_before_wrap();
    let (hdr_rect, resp) = ui.allocate_exact_size(Vec2::new(row.width(), GROUP_H), Sense::click());
    let painter = ui.painter();
    let font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
    let y = hdr_rect.center().y;
    let mut x = hdr_rect.left() + ui_theme::CHROME_INSET;
    if interactive {
        let slot = 14.0;
        paint_chevron(
            painter,
            egui::pos2(x + slot * 0.5, y),
            open_t,
            ui_theme::TEXT_MUTED,
        );
        x += slot + 6.0;
    }
    let max_w = (hdr_rect.right() - ui_theme::CHROME_INSET - x).max(0.0);
    let shown = ellipsize(ui, &name.to_uppercase(), font.clone(), max_w);
    painter.text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        shown,
        font,
        ui_theme::TEXT_MUTED,
    );
    // Press frame, so the section starts closing before the button goes up.
    let (pressed, released) = ui.input(|i| (i.pointer.any_pressed(), i.pointer.any_released()));
    let act = if pressed && released {
        resp.clicked()
    } else {
        pressed && resp.is_pointer_button_down_on()
    };
    if interactive && act {
        on_toggle();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionMenuItem {
    Rename,
    Pin,
    Unpin,
    Archive,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionMenuAction {
    Rename,
    TogglePin,
    Archive,
    Close,
}

/// Pin and Unpin are one action: flip the session's pin and move it.
pub(super) fn session_menu_action(item: SessionMenuItem) -> SessionMenuAction {
    match item {
        SessionMenuItem::Rename => SessionMenuAction::Rename,
        SessionMenuItem::Pin | SessionMenuItem::Unpin => SessionMenuAction::TogglePin,
        SessionMenuItem::Archive => SessionMenuAction::Archive,
        SessionMenuItem::Close => SessionMenuAction::Close,
    }
}

pub(super) fn session_menu_label(item: SessionMenuItem, lang: crate::i18n::Language) -> &'static str {
    match item {
        SessionMenuItem::Rename => t(lang, Key::Rename),
        SessionMenuItem::Pin => t(lang, Key::Pin),
        SessionMenuItem::Unpin => t(lang, Key::Unpin),
        SessionMenuItem::Archive => t(lang, Key::Archive),
        SessionMenuItem::Close => t(lang, Key::Close),
    }
}

pub(super) fn session_menu_icon(item: SessionMenuItem) -> Icon {
    match item {
        SessionMenuItem::Rename => Icon::SquarePen,
        SessionMenuItem::Pin => Icon::Pin,
        SessionMenuItem::Unpin => Icon::PinOff,
        SessionMenuItem::Archive => Icon::Archive,
        SessionMenuItem::Close => Icon::X,
    }
}

pub(super) fn archived_bar_id() -> egui::Id {
    egui::Id::unique("sidebar_archived_bar")
}

pub(super) fn archived_row_id(idx: usize) -> egui::Id {
    egui::Id::unique(("sidebar_arch_row", idx))
}

/// Context menu that stays open until the item is chosen.
/// `Response::context_menu` closes on the parent row's click before the button runs.
pub(crate) fn open_session_menu(
    resp: &egui::Response,
    pinned: bool,
    lang: crate::i18n::Language,
) -> Option<SessionMenuAction> {
    session_context_menu(resp, pinned, lang, false).map(session_menu_action)
}

pub(crate) fn run_session_menu(
    ctx: &egui::Context,
    workspace: &mut Workspace,
    config: &mut Config,
    sidebar: &mut SidebarState,
    index: usize,
    action: SessionMenuAction,
    allow_config_save: bool,
) {
    match action {
        SessionMenuAction::Rename => {
            let Some(tab) = workspace.tabs.get(index) else { return };
            sidebar.show = true;
            sidebar.view = SidebarView::Sessions;
            sidebar.rename_idx = Some(index);
            sidebar.rename_buf = tab.session_name.clone();
            sidebar.rename_just_started = true;
            sidebar.rename_finished = None;
        }
        SessionMenuAction::TogglePin => {
            workspace.toggle_pin(index, &mut config.pinned_sessions);
            if allow_config_save {
                let _ = config.save();
            }
        }
        SessionMenuAction::Archive => {
            if let Some(tab_id) = workspace.tabs.get(index).map(|t| t.id) {
                archive_tab_by_id(ctx, workspace, sidebar, tab_id);
            }
        }
        SessionMenuAction::Close => {
            if workspace.close_tab(index) {
                ctx.request_repaint();
            }
        }
    }
}

/// Archives the tab with `tab_id` and persists the workspace immediately.
pub fn archive_tab_by_id(
    ctx: &egui::Context,
    workspace: &mut Workspace,
    sidebar: &mut SidebarState,
    tab_id: u64,
) {
    let Some(index) = workspace.tabs.iter().position(|t| t.id == tab_id) else {
        return;
    };
    let tab = workspace.tabs.remove(index);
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
    } else if index < workspace.active_tab {
        workspace.active_tab = workspace.active_tab.saturating_sub(1);
    }
    workspace.focus_home_if_no_tabs();
    workspace.mark_dirty();
    let _ = persist::save_workspace(workspace, &sidebar.archived, &sidebar.expanded_projects);
    workspace.dirty = false;
    workspace.skip_save_until_dirty = false;
    ctx.request_repaint();
}

pub(super) fn session_context_menu(
    resp: &egui::Response,
    pinned: bool,
    lang: crate::i18n::Language,
    force_open: bool,
) -> Option<SessionMenuItem> {
    let mut picked = None;
    let items = [
        SessionMenuItem::Rename,
        if pinned { SessionMenuItem::Unpin } else { SessionMenuItem::Pin },
        SessionMenuItem::Archive,
        SessionMenuItem::Close,
    ];
    let menu_id = resp.id.with("session_menu");
    let open = force_open
        || resp.secondary_clicked()
        || (resp.ctx.input(|i| i.pointer.secondary_clicked())
            && resp
                .ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| resp.rect.contains(p)));
    // Fixed width: a sizing pass otherwise grows the menu to the whole window,
    // so the first frame is not a menu and the click never hits a row.
    egui::Popup::from_response(resp)
        .kind(egui::PopupKind::Menu)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .style(ui_theme::ankar_menu_style)
        .frame(ui_theme::popup_chrome_frame())
        .width(180.0)
        .gap(4.0)
        .align(egui::RectAlign::BOTTOM_START)
        .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
        .at_pointer_fixed()
        .show(|ui| {
            ui_theme::apply_popup_open_anim(ui, menu_id);
            ui.set_width(180.0);
            ui.set_min_width(180.0);
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            for item in items {
                let row = ui_theme::menu_row(
                    ui,
                    Some(session_menu_icon(item)),
                    session_menu_label(item, lang),
                    None,
                    ui_theme::TEXT,
                );
                let hit = row.clicked()
                    || (row.hovered() && ui.input(|i| i.pointer.primary_clicked()));
                if hit {
                    picked = Some(item);
                    ui.close();
                }
            }
        });
    let popup_id = resp.id.with("popup");
    if egui::Popup::is_id_open(&resp.ctx, popup_id)
        && resp.ctx.input(|i| i.key_pressed(egui::Key::Escape))
    {
        resp.ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
        });
    }
    picked
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_session_row(
    ui: &mut Ui,
    workspace: &Workspace,
    config: &Config,
    sidebar: &mut SidebarState,
    logos: &mut LogoAtlas,
    now: Instant,
    idx: usize,
    activate: &mut Option<usize>,
    archive_idx: &mut Option<usize>,
    close_idx: &mut Option<usize>,
    toggle_pin: &mut Option<usize>,
    start_rename: &mut Option<usize>,
    force_menu: bool,
    tree_indent: f32,
    tree_row: bool,
) {
    let Some(tab) = workspace.tabs.get(idx) else {
        return;
    };
    let selected = idx == workspace.active_tab;
    let (agent_icon, agent_color, logo_key) = crate::logos::agent_visual(tab, config);
    let tree_has_agent = tree_row
        && (tab.agent.is_some()
            || tab.detected.is_some()
            || (tab.command.is_some() && logo_key.is_some()));
    let logo_tex = if tree_row {
        if tree_has_agent {
            logo_key.and_then(|k| logos.get(ui.ctx(), k, 14.0))
        } else {
            None
        }
    } else {
        logo_key.and_then(|k| logos.get(ui.ctx(), k, LOGO_PX))
    };
    let age_d = now.saturating_duration_since(tab.status_changed_at);
    sidebar.min_age = Some(sidebar.min_age.map_or(age_d, |m| m.min(age_d)));
    let sub = row_subtitle(tab, config.language, now);
    let age = if tab.status == SessionStatus::Waiting {
        tab.last_turn
            .and_then(crate::status::format_turn_duration)
            .unwrap_or_else(|| relative_time(now.saturating_duration_since(tab.status_changed_at)))
    } else {
        relative_time(now.saturating_duration_since(tab.status_changed_at))
    };

    let full = ui.available_rect_before_wrap();
    // Stable id: auto ids shift when a row above adds a hover widget, so the
    // context menu would close before its item could see the click.
    let (_, row_rect) = ui.allocate_space(Vec2::new(full.width(), ROW_H));
    let resp = ui.interact(
        row_rect,
        egui::Id::unique(("session_row", tab.id)),
        Sense::click(),
    );
    // Not `resp.hovered()`: that turns false while the pointer is on the pin/archive buttons.
    let row_hovered = ui.rect_contains_pointer(resp.rect);

    let title_font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let sub_font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
    let age_font = sub_font.clone();
    let l = row_layout(row_rect);
    // Hover puts pin + archive where the status glyph sits, on the same centre line.
    let archive_x = l.status_center.x;
    let pin_x = archive_x - ACTION_HALF - STATUS_GAP - ACTION_HALF;
    let indent = SHELL_PAD + tree_indent;
    let status_center = if tree_row {
        egui::pos2(row_rect.left() + indent + STATUS_HALF, l.icon_y)
    } else {
        l.status_center
    };
    let glyph_rect = Rect::from_center_size(
        egui::pos2(row_rect.left() + indent + LOGO_PX * 0.5, l.icon_y),
        Vec2::splat(LOGO_PX),
    );
    let (title_y, sub_y) = if tree_row {
        (l.icon_y, l.icon_y)
    } else {
        (l.title_y, l.sub_y)
    };
    let tree_logo_px = 14.0;
    let tree_logo_rect = Rect::from_center_size(
        egui::pos2(status_center.x + STATUS_HALF + 5.0 + tree_logo_px * 0.5, l.icon_y),
        Vec2::splat(tree_logo_px),
    );
    let text_left = if tree_row {
        if tree_has_agent {
            tree_logo_rect.right() + 5.0
        } else {
            row_rect.left() + indent + STATUS_HALF * 2.0 + 6.0
        }
    } else {
        row_rect.left() + SHELL_PAD + LOGO_PX + 8.0
    };
    // Tree rows put the status on the left; end title at the age/actions on the right.
    let text_end = if row_hovered {
        pin_x - ACTION_HALF - 4.0
    } else if tree_row {
        row_rect.right() - STATUS_INSET
    } else {
        l.time_right
    };
    let text_w = (text_end - text_left).max(0.0);
    let sub_w = text_w;
    let archive_r = Rect::from_center_size(egui::pos2(archive_x, l.icon_y), Vec2::splat(18.0));
    let pin_r = Rect::from_center_size(egui::pos2(pin_x, l.icon_y), Vec2::splat(18.0));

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
        let bg = Rect::from_min_max(
            egui::pos2(row_rect.left() + 4.0, row_rect.top() + 1.0),
            egui::pos2(row_rect.right() - 4.0, row_rect.bottom() - 1.0),
        );
        if selected {
            painter.rect_filled(bg, CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::ROW_SELECTED);
            painter.rect_stroke(
                bg,
                CornerRadius::same(ui_theme::RADIUS_ROW),
                Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
                egui::StrokeKind::Inside,
            );
        } else {
            let fade = ui_theme::hover_fade(ui.ctx(), egui::Id::unique(("row_hover", tab.id)), row_hovered);
            if fade > 0.01 {
                painter.rect_filled(
                    bg,
                    CornerRadius::same(ui_theme::RADIUS_ROW),
                    ui_theme::ROW_HOVER.gamma_multiply(fade),
                );
            }
        }
        let title_color = if selected || tab.unseen {
            ui_theme::TEXT
        } else {
            ui_theme::TEXT_MUTED
        };

        if tree_row {
            if !row_hovered && config.show_status_glyphs {
                paint_status_change(
                    ui,
                    status_center,
                    tab.status_change(now),
                    tab.needs_you_now(),
                    tab.unseen,
                );
            }
            if tree_has_agent {
                if let Some(tex) = logo_tex.as_ref() {
                    painter.image(
                        tex.id(),
                        tree_logo_rect,
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    painter.text(
                        tree_logo_rect.center(),
                        Align2::CENTER_CENTER,
                        agent_icon.codepoint().to_string(),
                        FontId::new(13.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                        agent_color,
                    );
                }
            }
        } else if let Some(tex) = logo_tex.as_ref() {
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
                FontId::new(16.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                agent_color,
            );
        }
        if !tree_row && !row_hovered && config.show_status_glyphs {
            paint_status_change(
                ui,
                l.status_center,
                tab.status_change(now),
                tab.needs_you_now(),
                tab.unseen,
            );
        }

        if sidebar.rename_idx != Some(idx) {
            let pin_reserve = if !tree_row && tab.pinned { 16.0 } else { 0.0 };
            let age_w = if tree_row && !row_hovered {
                painter
                    .layout_no_wrap(age.clone(), age_font.clone(), ui_theme::TEXT_MUTED)
                    .size()
                    .x
                    + 4.0
            } else {
                0.0
            };
            let title = ellipsize(
                ui,
                tab.shown_name(),
                title_font.clone(),
                (text_w - pin_reserve - age_w).max(0.0),
            );
            painter.text(
                egui::pos2(text_left, title_y),
                Align2::LEFT_CENTER,
                title.clone(),
                title_font.clone(),
                title_color,
            );
            if !tree_row && tab.pinned {
                let tw = painter
                    .layout_no_wrap(title, title_font.clone(), ui_theme::TEXT)
                    .size()
                    .x;
                painter.text(
                    egui::pos2(text_left + tw + 4.0, title_y),
                    Align2::LEFT_CENTER,
                    Icon::Pin.codepoint().to_string(),
                    FontId::new(11.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                    ui_theme::TEXT_MUTED,
                );
            }
            if tree_row && !row_hovered {
                painter.text(
                    egui::pos2(row_rect.right() - STATUS_INSET, title_y),
                    Align2::RIGHT_CENTER,
                    age,
                    age_font,
                    ui_theme::TEXT_MUTED,
                );
            }
        }
        if !tree_row {
            let sub_text = ellipsize(ui, &sub, sub_font.clone(), sub_w);
            painter.text(
                egui::pos2(text_left, sub_y),
                Align2::LEFT_CENTER,
                sub_text,
                sub_font,
                ui_theme::TEXT_MUTED,
            );
        }

        if row_hovered {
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

    if resp.double_clicked() {
        *start_rename = Some(idx);
    }
    let picked = session_context_menu(&resp, tab.pinned, config.language, force_menu);
    if let Some(item) = picked {
        match session_menu_action(item) {
            SessionMenuAction::Rename => *start_rename = Some(idx),
            SessionMenuAction::TogglePin => *toggle_pin = Some(idx),
            SessionMenuAction::Archive => *archive_idx = Some(idx),
            SessionMenuAction::Close => *close_idx = Some(idx),
        }
    } else if resp.clicked() {
        *activate = Some(idx);
    }

}

/// Muted "Previous" / "Anteriores" toggle row inside an expanded project tree.
pub(super) fn draw_history_header_row(
    ui: &mut Ui,
    lang: crate::i18n::Language,
    expanded: bool,
    tree_indent: f32,
) -> bool {
    let full = ui.available_rect_before_wrap();
    let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(full.width(), ROW_H), Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter();
    let bg = Rect::from_min_max(
        egui::pos2(row_rect.left() + 4.0, row_rect.top() + 1.0),
        egui::pos2(row_rect.right() - 4.0, row_rect.bottom() - 1.0),
    );
    if hovered {
        painter.rect_filled(bg, CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::HOVER);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui_theme::paint_focus_if_keyboard(painter, &resp);
    let y = row_rect.center().y;
    let x = row_rect.left() + SHELL_PAD + tree_indent;
    let open_t = if expanded { 1.0 } else { 0.0 };
    paint_chevron(painter, egui::pos2(x + 5.0, y), open_t, ui_theme::TEXT_MUTED);
    let font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
    let label = t(lang, Key::PreviousSessions);
    let color = if hovered { ui_theme::TEXT } else { ui_theme::TEXT_MUTED };
    painter.text(egui::pos2(x + 15.0, y), Align2::LEFT_CENTER, label, font, color);
    resp.clicked()
}

pub(super) fn draw_history_status_row(ui: &mut Ui, text: &str, tree_indent: f32) {
    let full = ui.available_rect_before_wrap();
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(full.width(), ROW_H), Sense::hover());
    let x = row_rect.left() + SHELL_PAD + tree_indent + 15.0;
    ui.painter().text(
        egui::pos2(x, row_rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional),
        ui_theme::TEXT_MUTED,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_history_session_row(
    ui: &mut Ui,
    config: &Config,
    logos: &mut LogoAtlas,
    session: &crate::agent_history::AgentSession,
    now_ms: i64,
    tree_indent: f32,
) -> bool {
    let full = ui.available_rect_before_wrap();
    let (_, row_rect) = ui.allocate_space(Vec2::new(full.width(), ROW_H));
    if !ui.is_rect_visible(row_rect) {
        return false;
    }
    let resp = ui.interact(
        row_rect,
        egui::Id::unique(("history_row", session.agent.as_str(), session.id.as_str())),
        Sense::click(),
    );
    let hovered = resp.hovered();
    let bg = Rect::from_min_max(
        egui::pos2(row_rect.left() + 4.0, row_rect.top() + 1.0),
        egui::pos2(row_rect.right() - 4.0, row_rect.bottom() - 1.0),
    );
    if hovered {
        ui.painter()
            .rect_filled(bg, CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::HOVER);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);

    let y = row_rect.center().y;
    let logo_sz = 14.0;
    let logo_x = row_rect.left() + SHELL_PAD + tree_indent + 12.0;
    let logo_rect = Rect::from_center_size(egui::pos2(logo_x + logo_sz * 0.5, y), Vec2::splat(logo_sz));
    let (icon, icon_color, key) = crate::logos::agent_visual_named(session.agent.as_str(), config);
    match key.and_then(|k| logos.get(ui.ctx(), k, logo_sz)) {
        Some(tex) => {
            ui.painter().image(
                tex.id(),
                logo_rect,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            ui.painter().text(
                logo_rect.center(),
                Align2::CENTER_CENTER,
                icon.codepoint().to_string(),
                FontId::new(13.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                icon_color,
            );
        }
    }

    let age = format_history_age(now_ms, session.updated_ms);
    let age_font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
    let age_w = ui
        .painter()
        .layout_no_wrap(age.clone(), age_font.clone(), ui_theme::TEXT_MUTED)
        .size()
        .x;
    let right_x = row_rect.right() - STATUS_INSET;
    let text_left = logo_rect.right() + 6.0;
    let text_max = (right_x - age_w - 6.0 - text_left).max(0.0);
    let title_font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let title = ellipsize(ui, &session.title, title_font.clone(), text_max);
    let color = if hovered { ui_theme::TEXT } else { ui_theme::TEXT_MUTED };
    ui.painter()
        .text(egui::pos2(text_left, y), Align2::LEFT_CENTER, title, title_font, color);
    ui.painter()
        .text(egui::pos2(right_x, y), Align2::RIGHT_CENTER, age, age_font, ui_theme::TEXT_MUTED);
    resp.clicked()
}

pub(super) fn draw_history_toggle_row(ui: &mut Ui, label: &str, tree_indent: f32) -> bool {
    let full = ui.available_rect_before_wrap();
    let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(full.width(), ROW_H), Sense::click());
    let hovered = resp.hovered();
    let bg = Rect::from_min_max(
        egui::pos2(row_rect.left() + 4.0, row_rect.top() + 1.0),
        egui::pos2(row_rect.right() - 4.0, row_rect.bottom() - 1.0),
    );
    if hovered {
        ui.painter()
            .rect_filled(bg, CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::HOVER);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    let x = row_rect.left() + SHELL_PAD + tree_indent + 12.0;
    let color = if hovered { ui_theme::TEXT } else { ui_theme::TEXT_MUTED };
    ui.painter().text(
        egui::pos2(x, row_rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional),
        color,
    );
    resp.clicked()
}

fn format_history_age(now_ms: i64, updated_ms: i64) -> String {
    if updated_ms <= 0 || now_ms <= updated_ms {
        return "now".into();
    }
    let secs = (now_ms - updated_ms) as u64 / 1000;
    relative_time(Duration::from_secs(secs))
}
