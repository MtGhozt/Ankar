//! Split-tree painting for a tab: panes, zoom, dividers and file-drop highlight.

use crate::dotmatrix;
use crate::layout::{LayoutNode, SplitDir};
use crate::terminal::{HintState, TermSearch, TerminalView};
use crate::ui_theme;
use egui::{Align2, CornerRadius, FontId, Frame, Sense, Shape, Stroke};
use std::path::PathBuf;

/// Subtle "ZOOM" chip on a zoomed pane; click to unzoom.
fn paint_pane_zoom_chip(ui: &egui::Ui, pane_rect: egui::Rect) -> bool {
    const CHIP_H: f32 = 18.0;
    let galley = ui.painter().layout_no_wrap(
        "ZOOM".to_string(),
        FontId::proportional(11.0),
        ui_theme::TEXT_MUTED,
    );
    let w = galley.size().x + 16.0;
    let rect = egui::Rect::from_min_size(
        egui::pos2(pane_rect.right() - w - 8.0, pane_rect.top() + 8.0),
        egui::vec2(w, CHIP_H),
    );
    let resp = ui.interact(rect, ui.scope_id().with("pane_zoom_chip"), Sense::click());
    let fill = if resp.hovered() {
        ui_theme::SURFACE_SEL
    } else {
        ui_theme::BG
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_PILL), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(ui_theme::RADIUS_PILL),
        Stroke::new(1.0, ui_theme::CHIP_BORDER),
        egui::StrokeKind::Inside,
    );
    let text_pos = egui::pos2(
        rect.left() + 8.0,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(text_pos, galley, ui_theme::TEXT_MUTED);
    resp.clicked()
}

const PANE_DIVIDER_HIT: f32 = 5.0;

fn split_pane_child_rects(
    rect: egui::Rect,
    direction: SplitDir,
    ratio: f32,
) -> (egui::Rect, egui::Rect) {
    match direction {
        SplitDir::Vertical => {
            let split_x = rect.min.x + rect.width() * ratio;
            let first = egui::Rect::from_min_max(
                rect.min,
                egui::pos2(split_x - PANE_DIVIDER_HIT * 0.5, rect.max.y),
            );
            let second = egui::Rect::from_min_max(
                egui::pos2(split_x + PANE_DIVIDER_HIT * 0.5, rect.min.y),
                rect.max,
            );
            (first, second)
        }
        SplitDir::Horizontal => {
            let split_y = rect.min.y + rect.height() * ratio;
            let first = egui::Rect::from_min_max(
                rect.min,
                egui::pos2(rect.max.x, split_y - PANE_DIVIDER_HIT * 0.5),
            );
            let second = egui::Rect::from_min_max(
                egui::pos2(rect.min.x, split_y + PANE_DIVIDER_HIT * 0.5),
                rect.max,
            );
            (first, second)
        }
    }
}

fn pane_under_pointer(
    node: &LayoutNode,
    rect: egui::Rect,
    pos: egui::Pos2,
    zoom: Option<u64>,
) -> Option<(u64, egui::Rect)> {
    if let Some(zoom_id) = zoom {
        return rect.contains(pos).then_some((zoom_id, rect));
    }
    if !rect.contains(pos) {
        return None;
    }
    match node {
        LayoutNode::Leaf(id) => Some((*id, rect)),
        LayoutNode::Split {
            direction,
            ratio,
            first,
            second,
        } => {
            let (first_rect, second_rect) = split_pane_child_rects(rect, *direction, *ratio);
            pane_under_pointer(first, first_rect, pos, None)
                .or_else(|| pane_under_pointer(second, second_rect, pos, None))
        }
    }
}

fn paint_terminal_drop_highlight(ui: &egui::Ui, rect: egui::Rect, file_count: usize) {
    const DROP_DOT_PX: f32 = 16.0 / 7.0;
    const OVERLAY_ALPHA: u8 = 178; // ~70 % black scrim
    const DASH: f32 = 3.0;
    const GAP: f32 = 4.0;

    let painter = ui.painter();
    let fill = egui::Color32::from_black_alpha(OVERLAY_ALPHA);
    painter.rect_filled(rect, CornerRadius::ZERO, fill);

    let border = Stroke::new(ui_theme::STROKE, ui_theme::TEXT.gamma_multiply(0.55));
    let tl = rect.left_top();
    let tr = rect.right_top();
    let br = rect.right_bottom();
    let bl = rect.left_bottom();
    for segment in [
        [tl, tr],
        [tr, br],
        [br, bl],
        [bl, tl],
    ] {
        for shape in Shape::dashed_line(&segment, border, DASH, GAP) {
            painter.add(shape);
        }
    }

    let drop_size = dotmatrix::measure("DROP", DROP_DOT_PX);
    let sub = if file_count <= 1 {
        "Paste path".to_owned()
    } else {
        format!("Paste {file_count} paths")
    };
    let sub_font = FontId::proportional(ui_theme::SIZE_SUB);
    let sub_h = ui_theme::SIZE_SUB;
    let gap = 8.0;
    let block_h = drop_size.y + gap + sub_h;
    let drop_pos = egui::pos2(
        rect.center().x - drop_size.x * 0.5,
        rect.center().y - block_h * 0.5,
    );
    dotmatrix::paint(painter, drop_pos, "DROP", DROP_DOT_PX, ui_theme::TEXT);
    painter.text(
        egui::pos2(rect.center().x, drop_pos.y + drop_size.y + gap),
        Align2::CENTER_TOP,
        sub,
        sub_font,
        ui_theme::TEXT_MUTED,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_layout(
    ui: &mut egui::Ui,
    tab: &mut crate::layout::Tab,
    font_size: f32,
    dim_inactive: bool,
    focus_on_hover: bool,
    search: &mut TermSearch,
    hints: &mut Option<HintState>,
    hints_block_keys: bool,
    open_file: &mut Option<(PathBuf, Option<u32>)>,
    lang: crate::i18n::Language,
    config: &mut crate::config::Config,
    can_save_config: bool,
    tab_id: u64,
    viewer: &mut crate::files::FileViewer,
) -> bool {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, egui::Sense::hover());
    let focused = tab.focused_pane;
    let zoom = tab.zoomed_pane;

    let (file_drag_active, pointer, dropped_paths, hover_file_count) = ui.ctx().input(|i| {
        let hover_file_count = i.raw.hovered_files.len();
        let active = hover_file_count > 0;
        let pos = i.pointer.interact_pos();
        let paths = i
            .raw
            .dropped_files
            .iter()
            .map(|f| f.path().to_string_lossy().into_owned())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>();
        (active, pos, paths, hover_file_count)
    });

    let pane_hit =
        |pos: egui::Pos2| pane_under_pointer(&tab.layout, rect, pos, zoom);

    let target_pane = pointer
        .and_then(pane_hit)
        .map(|(id, _)| id)
        .unwrap_or(focused);

    if !dropped_paths.is_empty() && !crate::close_confirm::is_open(ui.ctx()) {
        tab.focused_pane = target_pane;
        if let Some(session) = tab.sessions.get_mut(&target_pane) {
            TerminalView::paste_file_paths(
                ui,
                session,
                &dropped_paths,
                config.confirm_multiline_paste,
            );
        }
    }

    let drop_highlight = file_drag_active
        .then(|| pointer.and_then(pane_hit).map(|(_, r)| (r, hover_file_count)))
        .flatten();

    let mut dirty = false;
    if crate::layout::collect_leaves(&tab.layout).len() <= 1 {
        tab.zoomed_pane = None;
    }
    if let Some(zoom_id) = tab.zoomed_pane {
        render_node_zoomed(
            ui,
            &mut tab.layout,
            &mut tab.sessions,
            &tab.pending_panes,
            &tab.pane_launch,
            tab.agent.as_deref(),
            tab.detected.as_deref(),
            &mut tab.focused_pane,
            focused,
            zoom_id,
            rect,
            font_size,
            dim_inactive,
            focus_on_hover,
            search,
            hints,
            hints_block_keys,
            open_file,
            lang,
            config,
            can_save_config,
            tab_id,
            viewer,
        );
        if paint_pane_zoom_chip(ui, rect) {
            tab.zoomed_pane = None;
        }
    } else {
        let crate::layout::Tab {
            layout,
            sessions,
            pending_panes,
            pane_launch,
            agent,
            detected,
            focused_pane,
            zoomed_pane,
            ..
        } = tab;
        render_node(
            ui,
            layout,
            sessions,
            pending_panes,
            pane_launch,
            agent.as_deref(),
            detected.as_deref(),
            focused_pane,
            focused,
            rect,
            &[],
            font_size,
            dim_inactive,
            focus_on_hover,
            &mut dirty,
            search,
            hints,
            hints_block_keys,
            open_file,
            zoomed_pane,
            lang,
            config,
            can_save_config,
            tab_id,
            viewer,
        );
    }
    if let Some((hl, count)) = drop_highlight {
        paint_terminal_drop_highlight(ui, hl, count);
    }
    dirty
}

fn paint_pending_pane(
    ui: &mut egui::Ui,
    term_rect: egui::Rect,
    state: Option<&crate::layout::PaneSpawnState>,
    lang: crate::i18n::Language,
) -> egui::Response {
    let response = ui.interact(
        term_rect,
        ui.scope_id().with(("pending_pane", term_rect.min.x.to_bits(), term_rect.min.y.to_bits())),
        egui::Sense::click(),
    );
    ui.painter().rect_filled(term_rect, CornerRadius::ZERO, ui_theme::BG);
    match state {
        Some(crate::layout::PaneSpawnState::Failed(msg)) => {
            let title = crate::i18n::t(lang, crate::i18n::Key::ShellStartFailed);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(term_rect.shrink(16.0)));
            child.vertical_centered(|ui| {
                ui.add_space((term_rect.height() * 0.5 - 32.0).max(0.0));
                ui.label(
                    egui::RichText::new(title)
                        .size(ui_theme::SIZE_UI)
                        .color(ui_theme::TEXT),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(msg)
                        .size(ui_theme::SIZE_UI_SMALL)
                        .color(ui_theme::TEXT_MUTED),
                );
            });
        }
        Some(crate::layout::PaneSpawnState::Starting) | None => {
            ui.painter().text(
                term_rect.center(),
                egui::Align2::CENTER_CENTER,
                crate::i18n::t(lang, crate::i18n::Key::StartingShell),
                egui::FontId::proportional(ui_theme::SIZE_UI),
                ui_theme::TEXT_MUTED,
            );
        }
    }
    response
}

#[allow(clippy::too_many_arguments)]
fn render_node_zoomed(
    ui: &mut egui::Ui,
    node: &mut LayoutNode,
    sessions: &mut std::collections::HashMap<u64, crate::terminal::TerminalSession>,
    pending_panes: &std::collections::HashMap<u64, crate::layout::PaneSpawnState>,
    pane_launch: &std::collections::HashMap<u64, crate::layout::PaneLaunch>,
    tab_agent: Option<&str>,
    tab_detected: Option<&str>,
    focused_pane: &mut u64,
    focused: u64,
    zoom_id: u64,
    outer_rect: egui::Rect,
    font_size: f32,
    dim_inactive: bool,
    focus_on_hover: bool,
    search: &mut TermSearch,
    hints: &mut Option<HintState>,
    hints_block_keys: bool,
    open_file: &mut Option<(PathBuf, Option<u32>)>,
    lang: crate::i18n::Language,
    config: &mut crate::config::Config,
    can_save_config: bool,
    tab_id: u64,
    viewer: &mut crate::files::FileViewer,
) {
    match node {
        LayoutNode::Leaf(id) => {
            if *id != zoom_id {
                return;
            }
            let is_focused = *id == focused;
            let hosts_viewer = viewer.pane_open && viewer.host == Some((tab_id, *id));
            let (term_rect, divider, viewer_rect) = if hosts_viewer {
                crate::files::pane_split(outer_rect, viewer.pane_ratio, viewer.maximized)
            } else {
                (Some(outer_rect), egui::Rect::NOTHING, egui::Rect::NOTHING)
            };
            if let Some(term_rect) = term_rect {
                if let Some(session) = sessions.get_mut(id) {
                    let term_focused = is_focused && !(hosts_viewer && viewer.pane_focused);
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(term_rect)
                            .layout(*ui.layout()),
                    );
                    Frame::NONE.fill(ui_theme::BG).show(&mut child, |ui| {
                        let allow_tab_fallback = pane_launch
                            .get(id)
                            .map(|l| l.profile_id == "command")
                            .unwrap_or(true);
                        let voice_agent = crate::voice_controls::detect_for_pane(
                            session.agent().agent_name.as_deref(),
                            tab_agent,
                            tab_detected,
                            allow_tab_fallback,
                        );
                        let response = TerminalView::show(
                            ui,
                            session,
                            term_focused,
                            font_size,
                            if term_focused { Some(search) } else { None },
                            if term_focused { Some(hints) } else { None },
                            term_focused && hints_block_keys,
                            open_file,
                            lang,
                            config,
                            can_save_config,
                            voice_agent,
                        );
                        if response.clicked() || (focus_on_hover && response.hovered()) {
                            viewer.pane_focused = false;
                        }
                        if response.clicked() || (focus_on_hover && response.hovered()) {
                            *focused_pane = *id;
                        }
                    });
                } else {
                    let response = paint_pending_pane(ui, term_rect, pending_panes.get(id), lang);
                    if response.clicked() || (focus_on_hover && response.hovered()) {
                        viewer.pane_focused = false;
                        *focused_pane = *id;
                    }
                }
                if dim_inactive && !is_focused {
                    ui.painter().rect_filled(term_rect, CornerRadius::ZERO, ui_theme::PANE_DIM);
                }
            }
            if hosts_viewer {
                draw_viewer_in_leaf(ui, viewer, *id, outer_rect, divider, viewer_rect);
            }
        }
        LayoutNode::Split { first, second, .. } => {
            render_node_zoomed(
                ui,
                first,
                sessions,
                pending_panes,
                pane_launch,
                tab_agent,
                tab_detected,
                focused_pane,
                focused,
                zoom_id,
                outer_rect,
                font_size,
                dim_inactive,
                focus_on_hover,
                search,
                hints,
                hints_block_keys,
                open_file,
                lang,
                config,
                can_save_config,
                tab_id,
                viewer,
            );
            render_node_zoomed(
                ui,
                second,
                sessions,
                pending_panes,
                pane_launch,
                tab_agent,
                tab_detected,
                focused_pane,
                focused,
                zoom_id,
                outer_rect,
                font_size,
                dim_inactive,
                focus_on_hover,
                search,
                hints,
                hints_block_keys,
                open_file,
                lang,
                config,
                can_save_config,
                tab_id,
                viewer,
            );
        }
    }
}

fn draw_viewer_in_leaf(
    ui: &mut egui::Ui,
    viewer: &mut crate::files::FileViewer,
    host_pane: u64,
    area: egui::Rect,
    divider: egui::Rect,
    viewer_rect: egui::Rect,
) {
    if !viewer.maximized {
        let response = ui.interact(
            divider,
            ui.scope_id().with(("file_viewer_divider", host_pane)),
            egui::Sense::drag(),
        );
        let vertical = crate::files::pane_split_is_vertical(area);
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(if vertical {
                egui::CursorIcon::ResizeVertical
            } else {
                egui::CursorIcon::ResizeHorizontal
            });
        }
        if let Some(pos) = response.interact_pointer_pos().filter(|_| response.dragged()) {
            let axis_len = if vertical { area.height() } else { area.width() };
            let ratio = if vertical {
                (pos.y - area.top()) / axis_len
            } else {
                (pos.x - area.left()) / axis_len
            };
            viewer.pane_ratio = crate::files::clamp_pane_ratio(ratio, axis_len);
        }
        let color = if response.hovered() || response.dragged() {
            ui_theme::DIVIDER_ACTIVE
        } else {
            ui_theme::BORDER
        };
        if vertical {
            ui.painter()
                .hline(divider.x_range(), divider.center().y, egui::Stroke::new(1.0, color));
        } else {
            ui.painter()
                .vline(divider.center().x, divider.y_range(), egui::Stroke::new(1.0, color));
        }
    }
    if viewer.draw_pane(ui, viewer_rect) == crate::files::PaneAction::Close {
        viewer.close_pane_with_ctx(ui.ctx());
    }
}

#[allow(clippy::too_many_arguments)]
fn render_node(
    ui: &mut egui::Ui,
    node: &mut LayoutNode,
    sessions: &mut std::collections::HashMap<u64, crate::terminal::TerminalSession>,
    pending_panes: &std::collections::HashMap<u64, crate::layout::PaneSpawnState>,
    pane_launch: &std::collections::HashMap<u64, crate::layout::PaneLaunch>,
    tab_agent: Option<&str>,
    tab_detected: Option<&str>,
    focused_pane: &mut u64,
    focused: u64,
    rect: egui::Rect,
    path: &[u8],
    font_size: f32,
    dim_inactive: bool,
    focus_on_hover: bool,
    dirty: &mut bool,
    search: &mut TermSearch,
    hints: &mut Option<HintState>,
    hints_block_keys: bool,
    open_file: &mut Option<(PathBuf, Option<u32>)>,
    zoomed_pane: &mut Option<u64>,
    lang: crate::i18n::Language,
    config: &mut crate::config::Config,
    can_save_config: bool,
    tab_id: u64,
    viewer: &mut crate::files::FileViewer,
) {
    match node {
        LayoutNode::Leaf(id) => {
            let is_focused = *id == focused;
            let hosts_viewer = viewer.pane_open && viewer.host == Some((tab_id, *id));
            let (term_rect, divider, viewer_rect) = if hosts_viewer {
                crate::files::pane_split(rect, viewer.pane_ratio, viewer.maximized)
            } else {
                (Some(rect), egui::Rect::NOTHING, egui::Rect::NOTHING)
            };
            if let Some(term_rect) = term_rect {
                if let Some(session) = sessions.get_mut(id) {
                    let term_focused = is_focused && !(hosts_viewer && viewer.pane_focused);
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(term_rect)
                            .layout(*ui.layout()),
                    );
                    // Edge-to-edge: padding created a visible black frame around TUIs.
                    Frame::NONE.fill(ui_theme::BG).show(&mut child, |ui| {
                        let allow_tab_fallback = pane_launch
                            .get(id)
                            .map(|l| l.profile_id == "command")
                            .unwrap_or(true);
                        let voice_agent = crate::voice_controls::detect_for_pane(
                            session.agent().agent_name.as_deref(),
                            tab_agent,
                            tab_detected,
                            allow_tab_fallback,
                        );
                        let response = TerminalView::show(
                            ui,
                            session,
                            term_focused,
                            font_size,
                            if term_focused { Some(search) } else { None },
                            if term_focused { Some(hints) } else { None },
                            term_focused && hints_block_keys,
                            open_file,
                            lang,
                            config,
                            can_save_config,
                            voice_agent,
                        );
                        if response.clicked() || (focus_on_hover && response.hovered()) {
                            viewer.pane_focused = false;
                        }
                        if response.clicked() || (focus_on_hover && response.hovered()) {
                            let old = *focused_pane;
                            *focused_pane = *id;
                            if old != *id {
                                *zoomed_pane =
                                    crate::layout::pane_zoom_after_focus_change(*zoomed_pane, old, *id);
                            }
                        }
                    });
                } else {
                    let response = paint_pending_pane(ui, term_rect, pending_panes.get(id), lang);
                    if response.clicked() || (focus_on_hover && response.hovered()) {
                        viewer.pane_focused = false;
                        let old = *focused_pane;
                        *focused_pane = *id;
                        if old != *id {
                            *zoomed_pane =
                                crate::layout::pane_zoom_after_focus_change(*zoomed_pane, old, *id);
                        }
                    }
                }
                if dim_inactive && !is_focused {
                    // Midterm: black @ alpha 0.4 (measured brightness ×0.6).
                    ui.painter().rect_filled(term_rect, CornerRadius::ZERO, ui_theme::PANE_DIM);
                }
            }
            if hosts_viewer {
                draw_viewer_in_leaf(ui, viewer, *id, rect, divider, viewer_rect);
            }
        }
        LayoutNode::Split {
            direction,
            ratio,
            first,
            second,
        } => {
            let (first_rect, second_rect) = split_pane_child_rects(rect, *direction, *ratio);
            let divider_rect = match *direction {
                SplitDir::Vertical => {
                    let split_x = rect.min.x + rect.width() * *ratio;
                    egui::Rect::from_min_max(
                        egui::pos2(split_x - PANE_DIVIDER_HIT * 0.5, rect.min.y),
                        egui::pos2(split_x + PANE_DIVIDER_HIT * 0.5, rect.max.y),
                    )
                }
                SplitDir::Horizontal => {
                    let split_y = rect.min.y + rect.height() * *ratio;
                    egui::Rect::from_min_max(
                        egui::pos2(rect.min.x, split_y - PANE_DIVIDER_HIT * 0.5),
                        egui::pos2(rect.max.x, split_y + PANE_DIVIDER_HIT * 0.5),
                    )
                }
            };

            let id = ui.scope_id().with(("split_div", path));
            let response = ui.interact(divider_rect, id, egui::Sense::click_and_drag());
            let hovering = response.hovered() || response.dragged();
            if hovering {
                let icon = match *direction {
                    SplitDir::Vertical => egui::CursorIcon::ResizeHorizontal,
                    SplitDir::Horizontal => egui::CursorIcon::ResizeVertical,
                };
                ui.ctx().set_cursor_icon(icon);
            }
            if response.dragged() {
                if let Some(pos) = response.interact_pointer_pos() {
                    let new_ratio = match *direction {
                        SplitDir::Vertical => {
                            ((pos.x - rect.min.x) / rect.width()).clamp(0.1, 0.9)
                        }
                        SplitDir::Horizontal => {
                            ((pos.y - rect.min.y) / rect.height()).clamp(0.1, 0.9)
                        }
                    };
                    if (new_ratio - *ratio).abs() > f32::EPSILON {
                        *ratio = new_ratio;
                        *dirty = true;
                    }
                }
            }
            if response.double_clicked() {
                *ratio = 0.5;
                *dirty = true;
            }
            let div_color = if hovering {
                ui_theme::DIVIDER_ACTIVE
            } else {
                ui_theme::BORDER // pane divider #1C1C1C
            };
            let mid = match *direction {
                SplitDir::Vertical => {
                    let x = divider_rect.center().x;
                    egui::Rect::from_min_max(
                        egui::pos2(x, divider_rect.min.y),
                        egui::pos2(x + 1.0, divider_rect.max.y),
                    )
                }
                SplitDir::Horizontal => {
                    let y = divider_rect.center().y;
                    egui::Rect::from_min_max(
                        egui::pos2(divider_rect.min.x, y),
                        egui::pos2(divider_rect.max.x, y + 1.0),
                    )
                }
            };
            ui.painter().rect_filled(mid, 0.0, div_color);

            let mut path_first = path.to_vec();
            path_first.push(0);
            render_node(
                ui,
                first,
                sessions,
                pending_panes,
                pane_launch,
                tab_agent,
                tab_detected,
                focused_pane,
                focused,
                first_rect,
                &path_first,
                font_size,
                dim_inactive,
                focus_on_hover,
                dirty,
                search,
                hints,
                hints_block_keys,
                open_file,
                zoomed_pane,
                lang,
                config,
                can_save_config,
                tab_id,
                viewer,
            );
            let mut path_second = path.to_vec();
            path_second.push(1);
            render_node(
                ui,
                second,
                sessions,
                pending_panes,
                pane_launch,
                tab_agent,
                tab_detected,
                focused_pane,
                focused,
                second_rect,
                &path_second,
                font_size,
                dim_inactive,
                focus_on_hover,
                dirty,
                search,
                hints,
                hints_block_keys,
                open_file,
                zoomed_pane,
                lang,
                config,
                can_save_config,
                tab_id,
                viewer,
            );
    }
}
}
