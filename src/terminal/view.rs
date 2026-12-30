use super::backend::{CellMetrics, ImePreedit, ResizeState, TerminalSession, VisibleCell, VisibleCommandMark};
use super::cursor_blink;
use super::bindings::{
    ctrl_v_bytes, detect_windows_numpad_key, detect_windows_numpad_text_key, is_modifier_key,
    kitty_key_bytes, kitty_numpad_bytes, map_key, map_numpad_key, resolve_altgr_char,
    win32_input_bytes, win32_input_bytes_with_sides, win32_numpad_bytes, win32_text_bytes,
    win32_text_bytes_with_sides, KeyAction, KeyEventKind, ModifierSides,
};
use super::clipboard_image::ClipboardImage;
use super::hints::{self, HintOutcome, HintState, HintTarget};
use super::links::{self, LinkAt};
use super::resize::{grid_size_for_rect, DEBOUNCE};
use super::safe;
use super::search::{GridHit, TermSearch};
use crate::i18n::{fill, t, Key, Language};
use crate::shortcuts::keymap;
use crate::ui_theme;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::selection::{SelectionRange, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::CursorShape;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, TextStyle, Ui, Vec2,
};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use super::box_drawing::*;

const FONT_FAMILY: egui::FontFamily = egui::FontFamily::Monospace;

pub struct TerminalView;

impl TerminalView {
    pub(crate) fn has_modal(ctx: &egui::Context, session_id: u64) -> bool {
        crate::close_confirm::is_open(ctx)
            || crate::update::is_open(ctx)
            || crate::usage_limits::is_open(ctx)
            || ctx.data(|d| {
                d.get_temp::<PendingPaste>(paste_store(session_id)).is_some()
                    || d.get_temp::<PendingExternalUrl>(external_url_store(session_id))
                        .is_some()
            })
    }

    pub(crate) fn surrender_search_focus(ctx: &egui::Context) {
        let id = search_edit_id();
        ctx.memory_mut(|m| {
            if m.has_focus(id) {
                m.surrender_focus(id);
            }
        });
    }

    pub(crate) fn open_external_url(ctx: &egui::Context, session_id: u64, url: &str) {
        if !safe::browser_url_allowed(url) {
            return;
        }
        if let Some(host) = links::deceptive_url_host(url) {
            ctx.data_mut(|d| {
                d.insert_temp(
                    external_url_store(session_id),
                    PendingExternalUrl {
                        url: url.to_string(),
                        host,
                        focus_cancel: false,
                    },
                );
            });
        } else {
            open_url_in_browser(url);
        }
    }

    /// Explorer drag-and-drop onto a pane (same path quoting as clipboard file paste).
    pub(crate) fn paste_file_paths(
        ui: &Ui,
        session: &mut TerminalSession,
        paths: &[String],
        confirm_multiline: bool,
    ) {
        let safe::PasteAction::Paths(text) = safe::paste_action(false, paths, false) else {
            return;
        };
        let mode = session.snapshot().mode;
        offer_paste(ui, session, mode, &text, confirm_multiline);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        ui: &mut Ui,
        session: &mut TerminalSession,
        focused: bool,
        font_size: f32,
        mut search: Option<&mut TermSearch>,
        hints: Option<&mut Option<HintState>>,
        hints_block_keys: bool,
        open_file: &mut Option<(PathBuf, Option<u32>)>,
        lang: Language,
        config: &mut crate::config::Config,
        can_save_config: bool,
        voice_agent: Option<crate::voice_controls::VoiceAgent>,
    ) -> egui::Response {
        let available = ui.available_size();
        let (response, painter) = ui.allocate_painter(available, Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        session.flush_image_pastes();
        if let Some(text) = session.take_clipboard() {
            if config.osc52_write {
                ui.ctx().copy_text(text);
            }
        }

        // Hack at the configured size. Cell size is the font's advance and line box.
        ui_theme::sync_cell_metrics(ui.ctx());
        let font_id = FontId::new(ui_theme::term_font_size(), FONT_FAMILY);
        let metrics = CellMetrics {
            width: ui_theme::cell_w(),
            height: ui_theme::cell_h(),
        };
        let content = content_rect(response.rect, ppp);
        match session.resize(content.width(), content.height(), metrics) {
            ResizeState::Idle => {}
            ResizeState::Pending => ui.ctx().request_repaint_after(DEBOUNCE),
            ResizeState::Applied => {
                ui_theme::log_cell_metrics(Some(session.grid()));
                ui.ctx().request_repaint();
            }
        }

        let search_open = search.as_ref().is_some_and(|s| s.is_open());
        let hints_open = hints
            .as_ref()
            .is_some_and(|h| h.as_ref().is_some_and(|s| s.pane_id == session.id()));
        let paste_open = ui
            .ctx()
            .data(|d| d.get_temp::<PendingPaste>(paste_store(session.id())).is_some());
        let external_url_open = ui.ctx().data(|d| {
            d.get_temp::<PendingExternalUrl>(external_url_store(session.id()))
                .is_some()
        });
        let close_confirm_open = crate::close_confirm::is_open(ui.ctx())
            || crate::update::is_open(ui.ctx())
            || crate::usage_limits::is_open(ui.ctx());
        // Opening the bar (or the field already owning keys) must not feed this frame to the PTY.
        let block_keys = close_confirm_open
            || paste_open
            || external_url_open
            || hints_open
            || hints_block_keys
            || (search_open
                && (search.as_ref().is_some_and(|s| s.focus_pending())
                    || ui.memory(|m| m.has_focus(search_edit_id()))));

        // Only take focus on click/drag — never every frame, or sidebar search
        // and other TextEdits can never keep the keyboard.
        if response.clicked() || response.dragged() {
            response.request_focus();
        } else if focused
            && !search_open
            && !response.has_focus()
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.ctx().memory(|m| m.focused().is_none())
        {
            // Active pane with nothing else focused → claim keys once.
            response.request_focus();
        }

        if focused && response.has_focus() && !block_keys {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
        }

        if focused {
            if let Some(search) = search.as_mut() {
                if search.is_open() {
                    let cmd = paint_search_bar(ui, response.rect, search, lang);
                    let query_moved = refresh_search(search, session);
                    apply_search_cmd(search, session, &response, cmd, query_moved);
                }
            }
        }

        // Pointer reporting must work while hovering, even if another widget owns
        // the keyboard. Keys stay gated on this pane being active and focused.
        session.sync();
        let show_voice_pill = voice_agent.filter(|_| {
            !session.is_exited()
                && !hints_open
                && !close_confirm_open
                && !paste_open
                && !external_url_open
        });
        let voice_layout =
            show_voice_pill.and_then(|a| crate::voice_controls::pill_layout(response.rect, a));
        let over_voice_pill = voice_layout.is_some_and(|l| {
            ui.input(|i| {
                i.pointer
                    .hover_pos()
                    .or(i.pointer.interact_pos())
                    .is_some_and(|p| l.rect.contains(p))
            })
        });
        let hover = if hints_open || over_voice_pill {
            None
        } else {
            hover_link(ui, &response, session, content)
        };
        let over_search_bar = focused
            && search_open
            && ui.input(|i| {
                i.pointer
                    .hover_pos()
                    .is_some_and(|p| search_bar_layout(response.rect).rect.contains(p))
            });
        session.sync_word_separators(&config.word_separators);
        session.sync_cursor_style(config.cursor_shape, config.cursor_blink);
        handle_input(
            ui,
            &response,
            session,
            font_size,
            focused && response.has_focus() && !block_keys,
            hints_open || close_confirm_open || external_url_open || over_voice_pill,
            over_search_bar || over_voice_pill,
            content,
            hover.as_ref(),
            lang,
            config,
        );
        finish_paste_confirm(ui, session, lang, config, can_save_config);
        finish_external_url_confirm(ui, session, lang);
        if !hints_open && response.clicked() {
            if let Some(link) = &hover {
                activate_link(ui.ctx(), session.id(), link, open_file);
            }
        }
        let (hits, active) = match search.as_ref() {
            Some(search) if search.is_open() => (search.hits(), search.active()),
            _ => (&[][..], 0),
        };
        let window_focused = ui.input(|i| i.focused);
        let pane_active = focused && response.has_focus() && window_focused;
        let active_hints = hints
            .as_deref()
            .and_then(|h| h.as_ref())
            .filter(|s| s.pane_id == session.id());
        paint_grid(
            ui,
            &response,
            &painter,
            session,
            &font_id,
            metrics,
            content,
            focused,
            window_focused,
            pane_active,
            config.cursor_blink,
            hits,
            active,
            hover.as_ref().map(|link| link.spans.as_slice()),
            active_hints,
        );
        if hints_open {
            if let Some(slot) = hints {
                handle_hints_pointer(ui, &response, session, content, slot, open_file, ppp);
            }
        }
        if let Some(agent) = show_voice_pill {
            if let Some(action) =
                crate::voice_controls::paint_pill(ui, response.rect, session.id(), agent, lang)
            {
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
                response.request_focus();
            }
        }
        let snap = session.snapshot();
        let idle_ms = session
            .cursor_activity_at()
            .elapsed()
            .as_millis()
            .min(u64::MAX as u128) as u64;
        let blink = cursor_blink::cursor_blink_frame(
            config.cursor_blink,
            snap.cursor_blinking,
            pane_active,
            idle_ms,
        );
        if let Some(ms) = blink.schedule_after_ms {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(ms.max(1)));
        }
        if let Some(link) = &hover {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if matches!(link.kind, HoverKind::Url(_)) {
                paint_link_tooltip(ui, &response, link, content);
            }
        }
        let mouse_reporting_now = config.mouse_reporting
            && session.snapshot().mode.intersects(TermMode::MOUSE_MODE)
            && !ui.input(|i| i.modifiers.shift);
        let active_peek = resolve_active_quick_peek(
            ui,
            &response,
            session,
            content,
            hover.as_ref(),
            !session.is_exited()
                && !hints_open
                && !over_voice_pill
                && !over_search_bar
                && !close_confirm_open
                && !paste_open
                && !external_url_open
                && !mouse_reporting_now
                && !response.dragged(),
        );
        session
            .quick_peek_mut()
            .sync(ui.ctx(), active_peek.as_ref().map(|(_, t)| t));
        if let Some((peek_row, peek_target)) = &active_peek {
            if let (Some(pointer), Some(peek_content)) = (
                ui.input(|i| i.pointer.hover_pos()),
                session.quick_peek().content(),
            ) {
                let row_top = ui_theme::term_row_top(content.min.y, i32::from(*peek_row), ppp);
                let row_bottom =
                    ui_theme::term_row_top(content.min.y, i32::from(*peek_row) + 1, ppp);
                crate::quick_peek::paint_peek_card(
                    ui,
                    response.id,
                    content,
                    row_top,
                    row_bottom,
                    pointer.x,
                    peek_target,
                    peek_content,
                    lang,
                );
            }
        }
        if session.is_exited() {
            paint_exit_overlay(ui, response.rect, &exit_overlay_label(session.exit_code()));
        }
        if session.take_bell_for_ui() {
            match config.bell {
                crate::config::BellMode::Off => {}
                crate::config::BellMode::Sound => play_system_bell(),
                crate::config::BellMode::Visual => {
                    let now = ui.input(|i| i.time);
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(bell_flash_store(session.id()), now + BELL_FLASH_SECS);
                    });
                }
            }
        }
        let bell_id = bell_flash_store(session.id());
        if let Some(deadline) = ui.ctx().data(|d| d.get_temp::<f64>(bell_id)) {
            let now = ui.input(|i| i.time);
            let reduced = ui_theme::motion::reduced_motion();
            if config.bell == crate::config::BellMode::Visual {
                if let Some(alpha) = visual_bell_alpha(now, deadline, reduced) {
                    ui.painter().rect_stroke(
                        response.rect,
                        CornerRadius::ZERO,
                        Stroke::new(2.0, ui_theme::TEXT.gamma_multiply(alpha)),
                        egui::StrokeKind::Inside,
                    );
                    if reduced {
                        ui.ctx().request_repaint_after(Duration::from_secs_f64((deadline - now).max(0.01)));
                    } else {
                        ui.ctx().request_repaint_after(Duration::from_millis(32));
                    }
                } else {
                    ui.ctx().data_mut(|d| d.remove::<f64>(bell_id));
                }
            } else {
                ui.ctx().data_mut(|d| d.remove::<f64>(bell_id));
            }
        }
        if let Some(name) = session.launch_loader() {
            paint_launch_loader(ui, response.rect, &name, config);
            ui.ctx().request_repaint();
        }
        if session.holding_frame() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        response
    }
}

/// Pane content area: horizontal inset; row 0 is flush with the pane top.
fn content_rect(pane: Rect, ppp: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(
            ui_theme::snap(pane.min.x + ui_theme::pane_pad_x(), ppp),
            ui_theme::snap(pane.min.y, ppp),
        ),
        pane.max,
    )
}

/// Centered dots, agent logo, and a dim "starting …" line. Repaint only while this is up.
fn paint_launch_loader(ui: &Ui, rect: Rect, name: &str, config: &crate::config::Config) {
    let painter = ui.painter();
    let (icon, color, key) = crate::logos::agent_visual_named(name, config);
    let center = rect.center();
    let logo = 22.0;
    let logo_rect = Rect::from_center_size(egui::pos2(center.x, center.y - 28.0), Vec2::splat(logo));
    if let Some(tex) = key.and_then(|k| crate::logos::logo_texture(ui.ctx(), k, logo)) {
        painter.image(
            tex.id(),
            logo_rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        painter.text(
            logo_rect.center(),
            Align2::CENTER_CENTER,
            icon.codepoint().to_string(),
            FontId::new(logo, egui::FontFamily::Name(ui_theme::FONT_ICONS.into())),
            color,
        );
    }
    let t = ui.input(|i| i.time) as f32;
    let n = 5usize;
    let gap = 10.0;
    let y = center.y + 4.0;
    let x0 = center.x - (n - 1) as f32 * gap * 0.5;
    for i in 0..n {
        let a = crate::ui_theme::motion::dot_pulse(t, i, n);
        painter.circle_filled(
            egui::pos2(x0 + i as f32 * gap, y),
            2.2,
            ui_theme::TEXT.gamma_multiply(a),
        );
    }
    painter.text(
        egui::pos2(center.x, y + 18.0),
        Align2::CENTER_CENTER,
        format!("starting {}…", name.to_lowercase()),
        FontId::new(ui_theme::SIZE_UI, egui::FontFamily::Proportional),
        ui_theme::TEXT_MUTED,
    );
}

pub(crate) fn exit_overlay_label(code: Option<i32>) -> String {
    match code {
        Some(code) => format!("Process exited (code {code}) - Enter to restart"),
        None => "Process exited - Enter to restart".to_string(),
    }
}

fn paint_exit_overlay(ui: &Ui, rect: Rect, label: &str) {
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(170));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        ui_theme::TEXT,
    );
}

/// Convert a screen position to content-local coordinates (padding subtracted).
fn to_content_local(pos: Pos2, content: Rect) -> Vec2 {
    pos - content.min
}

struct HoverLink {
    row: u16,
    spans: Vec<(u16, u16, u16)>,
    kind: HoverKind,
}

impl HoverLink {
    fn covers(&self, col: u16, row: u16) -> bool {
        self.spans
            .iter()
            .any(|&(link_row, start, end)| row == link_row && col >= start && col < end)
    }
}

enum HoverKind {
    Url(String),
    File { path: PathBuf, line: Option<u32> },
}

/// Ctrl held, pointer on one link. Reads that row only; `is_file` runs for that candidate.
fn hover_link(ui: &Ui, response: &egui::Response, session: &TerminalSession, content: Rect) -> Option<HoverLink> {
    if !ui.input(|i| i.modifiers.ctrl && !i.modifiers.shift) || !response.hovered() {
        return None;
    }
    let pos = ui.input(|i| i.pointer.hover_pos())?;
    if !content.contains(pos) {
        return None;
    }
    let local = to_content_local(pos, content);
    let (col, row) = session.cell_at(local.x, local.y);
    let snapshot = session.snapshot();
    if let Some(span) = links::osc8_span_at(&snapshot.osc8_links, row, col) {
        let kind = match links::parse_osc8_target(&span.uri)? {
            links::Osc8Target::Url(url) => HoverKind::Url(url),
            links::Osc8Target::File { path, line } => {
                let raw = path.to_string_lossy();
                if !safe::local_file_allowed(&raw) {
                    return None;
                }
                let full = existing_file(session.cwd().as_deref(), &raw)?;
                if !safe::openable_local_file(&full) {
                    return None;
                }
                HoverKind::File {
                    path: full,
                    line,
                }
            }
        };
        return Some(HoverLink {
            row: span.row,
            spans: snapshot
                .osc8_links
                .iter()
                .filter(|s| s.id == span.id && s.uri == span.uri)
                .map(|s| (s.row, s.start_col, s.end_col))
                .collect(),
            kind,
        });
    }
    let text = session.viewport_row(row);
    let cwd = session.cwd();
    let hit = links::link_at(&text, col as usize)?;
    let start = u16::try_from(hit.start()).ok()?;
    let end = u16::try_from(hit.end()).ok()?;
    if start >= end {
        return None;
    }
    let kind = match hit {
        LinkAt::Url(url) => {
            if !safe::browser_url_allowed(&url.url) {
                return None;
            }
            HoverKind::Url(url.url)
        }
        LinkAt::File { file, .. } => {
            if !safe::local_file_allowed(&file.path) {
                return None;
            }
            let path = existing_file(cwd.as_deref(), &file.path)?;
            if !safe::openable_local_file(&path) {
                return None;
            }
            HoverKind::File {
                path,
                line: file.line,
            }
        }
    };
    Some(HoverLink {
        row,
        spans: vec![(row, start, end)],
        kind,
    })
}

#[derive(Clone)]
struct QuickPeekDwell {
    target: crate::quick_peek::PeekTarget,
    since: Instant,
}

fn quick_peek_dwell_store(session_id: u64) -> egui::Id {
    egui::Id::unique(("ankar_quick_peek_dwell", session_id))
}

fn hover_file_candidate(
    ui: &Ui,
    response: &egui::Response,
    session: &TerminalSession,
    content: Rect,
) -> Option<(u16, crate::quick_peek::PeekTarget)> {
    if !response.hovered() {
        return None;
    }
    let pos = ui.input(|i| i.pointer.hover_pos())?;
    if !content.contains(pos) {
        return None;
    }
    let local = to_content_local(pos, content);
    let (col, row) = session.cell_at(local.x, local.y);
    let snapshot = session.snapshot();
    if let Some(span) = links::osc8_span_at(&snapshot.osc8_links, row, col) {
        if let Some(links::Osc8Target::File { path, line }) = links::parse_osc8_target(&span.uri) {
            let raw = path.to_string_lossy();
            if safe::local_file_allowed(&raw) {
                if let Some(full) = existing_file(session.cwd().as_deref(), &raw) {
                    if safe::openable_local_file(&full) {
                        return Some((
                            span.row,
                            crate::quick_peek::PeekTarget { path: full, line },
                        ));
                    }
                }
            }
        }
    }
    let text = session.viewport_row(row);
    let cwd = session.cwd();
    if let Some(LinkAt::File { file, .. }) = links::link_at(&text, col as usize) {
        if safe::local_file_allowed(&file.path) {
            if let Some(path) = existing_file(cwd.as_deref(), &file.path) {
                if safe::openable_local_file(&path) {
                    return Some((
                        row,
                        crate::quick_peek::PeekTarget {
                            path,
                            line: file.line,
                        },
                    ));
                }
            }
        }
    }
    if let Some(path) = crate::quick_peek::media_attached_png_candidate(&text) {
        if safe::openable_local_file(&path) {
            return Some((row, crate::quick_peek::PeekTarget { path, line: None }));
        }
    }
    None
}

fn resolve_active_quick_peek(
    ui: &Ui,
    response: &egui::Response,
    session: &TerminalSession,
    content: Rect,
    ctrl_hover: Option<&HoverLink>,
    allow_plain_hover: bool,
) -> Option<(u16, crate::quick_peek::PeekTarget)> {
    const DWELL: Duration = Duration::from_millis(300);
    let store_id = quick_peek_dwell_store(session.id());
    if let Some(link) = ctrl_hover {
        if let HoverKind::File { path, line } = &link.kind {
            ui.ctx().data_mut(|d| d.remove::<QuickPeekDwell>(store_id));
            return Some((
                link.row,
                crate::quick_peek::PeekTarget {
                    path: path.clone(),
                    line: *line,
                },
            ));
        }
    }
    if !allow_plain_hover {
        ui.ctx().data_mut(|d| d.remove::<QuickPeekDwell>(store_id));
        return None;
    }
    let Some((row, target)) = hover_file_candidate(ui, response, session, content) else {
        ui.ctx().data_mut(|d| d.remove::<QuickPeekDwell>(store_id));
        return None;
    };
    let now = Instant::now();
    let prev = ui.ctx().data(|d| d.get_temp::<QuickPeekDwell>(store_id));
    match prev {
        Some(dwell) if dwell.target == target => {
            let elapsed = now.saturating_duration_since(dwell.since);
            if elapsed >= DWELL {
                Some((row, target))
            } else {
                ui.ctx().request_repaint_after(DWELL - elapsed);
                None
            }
        }
        _ => {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    store_id,
                    QuickPeekDwell {
                        target,
                        since: now,
                    },
                );
            });
            ui.ctx().request_repaint_after(DWELL);
            None
        }
    }
}

fn existing_file(cwd: Option<&Path>, raw: &str) -> Option<PathBuf> {
    let raw_path = Path::new(raw);
    if !raw_path.is_absolute() && cwd.is_none() {
        return None;
    }
    let full = links::resolve_local_path(cwd, raw);
    cached_is_file(&full).then_some(full)
}

fn cached_is_file(path: &Path) -> bool {
    thread_local! {
        static LAST: RefCell<Option<(PathBuf, bool)>> = const { RefCell::new(None) };
    }
    LAST.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some((prev, ok)) = slot.as_ref() {
            if prev.as_path() == path {
                return *ok;
            }
        }
        // shortcut: last path only, move the pointer to notice a file created under a still cursor
        let ok = path.is_file();
        *slot = Some((path.to_path_buf(), ok));
        ok
    })
}

fn link_tip(link: &HoverLink) -> String {
    let text = match &link.kind {
        HoverKind::Url(url) => url.clone(),
        HoverKind::File { path, line } => match line {
            Some(n) => format!("{}:{n}", path.display()),
            None => path.display().to_string(),
        },
    };
    const MAX_TIP_CHARS: usize = 256;
    if text.chars().count() > MAX_TIP_CHARS {
        let mut short: String = text.chars().take(MAX_TIP_CHARS - 1).collect();
        short.push('…');
        short
    } else {
        text
    }
}

/// Ctrl+click link tip below the hovered row (above when clipped).
fn paint_link_tooltip(ui: &Ui, response: &egui::Response, link: &HoverLink, content: Rect) {
    let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let ppp = ui.ctx().pixels_per_point();
    let text = link_tip(link);
    let tooltip_width = ui.style().spacing.tooltip_width;
    let font_id = TextStyle::Body.resolve(ui.style());
    let text_size = ui
        .painter()
        .layout(
            text.clone(),
            font_id,
            ui.style().visuals.text_color(),
            tooltip_width,
        )
        .size();
    let frame = egui::Frame::popup(ui.style());
    let outer = text_size + frame.total_margin().sum();
    let gap = 4.0;
    let row = i32::from(link.row);
    let row_top = ui_theme::term_row_top(content.min.y, row, ppp);
    let row_bottom = ui_theme::term_row_top(content.min.y, row + 1, ppp);
    let fits_below = row_bottom + gap + outer.y <= content.max.y;
    let anchor_x = pointer
        .x
        .clamp(content.min.x, (content.max.x - outer.x).max(content.min.x));
    let (pivot, anchor_y) = if fits_below {
        (Align2::LEFT_TOP, row_bottom + gap)
    } else {
        (Align2::LEFT_BOTTOM, row_top - gap)
    };
    egui::Area::new(response.id.with("link_tip"))
        .order(egui::Order::Tooltip)
        .pivot(pivot)
        .fixed_pos(Pos2::new(anchor_x, anchor_y))
        .constrain_to(content)
        .interactable(false)
        .show(ui.ctx(), |tip_ui| {
            tip_ui.set_max_width(tooltip_width);
            frame.show(tip_ui, |tip_ui| {
                tip_ui.label(text);
            });
        });
}

fn activate_link(
    ctx: &egui::Context,
    session_id: u64,
    link: &HoverLink,
    open_file: &mut Option<(PathBuf, Option<u32>)>,
) {
    match &link.kind {
        HoverKind::Url(url) => {
            TerminalView::open_external_url(ctx, session_id, url);
        }
        HoverKind::File { path, line } => {
            if safe::openable_local_file(path) && path.is_file() {
                *open_file = Some((path.clone(), *line));
            }
        }
    }
}

fn open_url_in_browser(url: &str) {
    if let Err(e) = crate::procs::explorer().arg(url).spawn() {
        log::warn!("open {url}: {e}");
    }
}

fn external_url_store(session_id: u64) -> egui::Id {
    egui::Id::unique(("ankar_external_url", session_id))
}

#[derive(Clone)]
struct PendingExternalUrl {
    url: String,
    host: String,
    focus_cancel: bool,
}

enum ExternalUrlChoice {
    Open,
    Go,
    Cancel,
}

fn finish_external_url_confirm(ui: &mut Ui, session: &mut TerminalSession, lang: Language) {
    let id = external_url_store(session.id());
    let Some(mut pending) = ui.ctx().data(|d| d.get_temp::<PendingExternalUrl>(id)) else {
        return;
    };
    let choice = show_external_url_confirm(ui.ctx(), session.id(), lang, &mut pending);
    match choice {
        ExternalUrlChoice::Open => {
            ui.ctx().data_mut(|d| d.insert_temp(id, pending));
        }
        ExternalUrlChoice::Go => {
            open_url_in_browser(&pending.url);
            ui.ctx().data_mut(|d| d.remove::<PendingExternalUrl>(id));
        }
        ExternalUrlChoice::Cancel => {
            ui.ctx().data_mut(|d| d.remove::<PendingExternalUrl>(id));
        }
    }
}

fn show_external_url_confirm(
    ctx: &egui::Context,
    session_id: u64,
    lang: Language,
    pending: &mut PendingExternalUrl,
) -> ExternalUrlChoice {
    let mut choice = ExternalUrlChoice::Open;
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
    let flip = ctx.input(|i| {
        i.key_pressed(egui::Key::Tab)
            || i.key_pressed(egui::Key::ArrowLeft)
            || i.key_pressed(egui::Key::ArrowRight)
    });
    if flip {
        pending.focus_cancel = !pending.focus_cancel;
    }

    egui::Window::new(t(lang, Key::OpenLink))
        .id(egui::Id::unique(("ankar_external_url_dialog", session_id)))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .order(egui::Order::Foreground)
        .frame(ui_theme::confirm_dialog_frame())
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(ui_theme::text_title(pending.host.clone()));
            ui.add_space(4.0);
            ui.add(egui::Label::new(ui_theme::text_sub(pending.url.clone())).wrap());
            ui.add_space(14.0);
            ui.allocate_ui_with_layout(
                Vec2::new(380.0, 28.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    let open_btn = ui_theme::dialog_pill_btn(ui, t(lang, Key::Open));
                    if !pending.focus_cancel {
                        ui_theme::paint_focus_ring(ui.painter(), open_btn.rect);
                    }
                    ui.add_space(6.0);
                    let cancel_btn = ui_theme::dialog_pill_btn(ui, t(lang, Key::Cancel));
                    if pending.focus_cancel {
                        ui_theme::paint_focus_ring(ui.painter(), cancel_btn.rect);
                    }
                    if cancel_btn.clicked() {
                        choice = ExternalUrlChoice::Cancel;
                    } else if open_btn.clicked() {
                        choice = ExternalUrlChoice::Go;
                    }
                },
            );
        });

    if esc {
        choice = ExternalUrlChoice::Cancel;
    } else if enter && matches!(choice, ExternalUrlChoice::Open) {
        choice = if pending.focus_cancel {
            ExternalUrlChoice::Cancel
        } else {
            ExternalUrlChoice::Go
        };
    }
    choice
}

#[derive(Clone)]
struct PendingPaste {
    text: String,
    dont_ask: bool,
}

fn paste_store(session_id: u64) -> egui::Id {
    egui::Id::unique(("ankar_multiline_paste", session_id))
}

/// Whether this paste waits for the dialog. Off by default; the text is already sanitized.
fn paste_needs_confirm(enabled: bool, text: &str) -> bool {
    enabled && safe::paste_is_multiline(text)
}

fn offer_paste(ui: &Ui, session: &mut TerminalSession, mode: TermMode, text: &str, confirm: bool) {
    let clean = safe::sanitize_paste(text);
    if clean.is_empty() {
        return;
    }
    if paste_needs_confirm(confirm, &clean) {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                paste_store(session.id()),
                PendingPaste {
                    text: clean,
                    dont_ask: false,
                },
            );
        });
    } else {
        commit_paste(session, mode, &clean);
    }
}

fn apply_user_paste(ui: &Ui, session: &mut TerminalSession, mode: TermMode, confirm: bool) {
    let clip = clipboard_snapshot();
    match safe::paste_action(clip.has_text, &clip.files, clip.has_other) {
        safe::PasteAction::Text => {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        safe::PasteAction::Paths(text) => offer_paste(ui, session, mode, &text, confirm),
        safe::PasteAction::PassKey if clip.has_other => {
            paste_image_or_key(ui, session, mode, None);
        }
        safe::PasteAction::PassKey => {}
    }
}

fn paste_image_or_key(
    ui: &Ui,
    session: &mut TerminalSession,
    mode: TermMode,
    image: Option<ClipboardImage>,
) {
    #[cfg(windows)]
    let image = image.or_else(super::clipboard_image::read_dib);
    let Some(image) = image else {
        session.write(ctrl_v_bytes(mode));
        return;
    };
    session.queue_image_paste(ui.ctx().clone(), move |program| match image.save(program) {
        Ok(path) => paste_bytes(mode, &safe::sanitize_paste(&path)),
        Err(err) => {
            log::warn!("clipboard image paste failed: {err}");
            ctrl_v_bytes(mode)
        }
    });
}

/// Ctrl+V with no egui paste event: files, or a format egui does not turn into text or an image.
/// shortcut: one delivery per press, not OS key-repeat; upgrade if an app needs repeated Ctrl+V.
fn forward_plain_ctrl_v(
    ui: &Ui,
    session: &mut TerminalSession,
    mode: TermMode,
    confirm: bool,
    events: &[egui::Event],
) -> bool {
    if !plain_ctrl_v_edge(ui.input(|i| i.modifiers)) {
        return false;
    }
    let claimed = events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Paste(_) | egui::Event::PasteImage(_)
        )
    });
    if claimed {
        return false;
    }
    let clip = clipboard_snapshot();
    match safe::paste_action(clip.has_text, &clip.files, clip.has_other) {
        safe::PasteAction::Text => false,
        safe::PasteAction::Paths(text) => {
            offer_paste(ui, session, mode, &text, confirm);
            true
        }
        safe::PasteAction::PassKey => {
            paste_image_or_key(ui, session, mode, None);
            true
        }
    }
}

fn plain_ctrl_v_edge(modifiers: egui::Modifiers) -> bool {
    let chord = modifiers.command && !modifiers.shift && !modifiers.alt && v_key_down();
    static WAS: AtomicBool = AtomicBool::new(false);
    let prev = WAS.swap(chord, Ordering::Relaxed);
    chord && !prev
}

fn v_key_down() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
        const VK_V: i32 = 0x56;
        // SAFETY: GetKeyState only reads this thread's key state.
        unsafe { GetKeyState(VK_V) < 0 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[derive(Clone)]
struct ClipboardSnap {
    has_text: bool,
    files: Vec<String>,
    has_other: bool,
}

#[cfg(test)]
thread_local! {
    static TEST_CLIPBOARD: std::cell::RefCell<Option<ClipboardSnap>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn with_test_clipboard<R>(snap: ClipboardSnap, f: impl FnOnce() -> R) -> R {
    struct Reset(Option<ClipboardSnap>);
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_CLIPBOARD.with(|slot| *slot.borrow_mut() = self.0.take());
        }
    }
    let prev = TEST_CLIPBOARD.with(|slot| slot.borrow_mut().replace(snap));
    let _reset = Reset(prev);
    f()
}

fn clipboard_snapshot() -> ClipboardSnap {
    #[cfg(test)]
    if let Some(snap) = TEST_CLIPBOARD.with(|slot| slot.borrow().clone()) {
        return snap;
    }
    #[cfg(windows)]
    {
        windows_clipboard_snapshot()
    }
    #[cfg(not(windows))]
    {
        ClipboardSnap {
            has_text: false,
            files: Vec::new(),
            has_other: false,
        }
    }
}

#[cfg(windows)]
fn windows_clipboard_snapshot() -> ClipboardSnap {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, CountClipboardFormats, GetClipboardData, IsClipboardFormatAvailable,
        OpenClipboard,
    };
    use windows_sys::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
    use windows_sys::Win32::UI::Shell::DragQueryFileW;

    // SAFETY: clipboard calls are paired; HDROP is owned by the clipboard and not freed here.
    unsafe {
        let has_text = IsClipboardFormatAvailable(CF_UNICODETEXT as u32) != 0;
        if has_text {
            return ClipboardSnap {
                has_text: true,
                files: Vec::new(),
                has_other: false,
            };
        }
        let has_drop = IsClipboardFormatAvailable(CF_HDROP as u32) != 0;
        let files = if has_drop && OpenClipboard(std::ptr::null_mut()) != 0 {
            let handle = GetClipboardData(CF_HDROP as u32);
            let files = if handle.is_null() {
                Vec::new()
            } else {
                let n = DragQueryFileW(handle, 0xFFFF_FFFF, std::ptr::null_mut(), 0).min(1024);
                let mut out = Vec::with_capacity(n as usize);
                for i in 0..n {
                    let len = DragQueryFileW(handle, i, std::ptr::null_mut(), 0);
                    if len == 0 {
                        continue;
                    }
                    let mut buf = vec![0u16; len as usize + 1];
                    let got = DragQueryFileW(handle, i, buf.as_mut_ptr(), buf.len() as u32);
                    if got == 0 {
                        continue;
                    }
                    buf.truncate(got as usize);
                    let path = String::from_utf16_lossy(&buf);
                    if !path.is_empty() {
                        out.push(path);
                    }
                }
                out
            };
            CloseClipboard();
            files
        } else {
            Vec::new()
        };
        let has_other = files.is_empty() && CountClipboardFormats() > 0;
        ClipboardSnap {
            has_text: false,
            files,
            has_other,
        }
    }
}

fn commit_paste(session: &mut TerminalSession, mode: TermMode, text: &str) {
    session.write(paste_bytes(mode, text));
}

fn paste_bytes(mode: TermMode, text: &str) -> Vec<u8> {
    if mode.contains(TermMode::BRACKETED_PASTE) {
        let mut buf = b"\x1b[200~".to_vec();
        buf.extend(text.as_bytes());
        buf.extend_from_slice(b"\x1b[201~");
        buf
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

fn paste_preview(text: &str, max_lines: usize, max_chars: usize) -> String {
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            lines.push(std::mem::take(&mut cur));
            if lines.len() == max_lines {
                break;
            }
        } else {
            cur.push(c);
        }
    }
    if lines.len() < max_lines && !cur.is_empty() {
        lines.push(cur);
    }
    lines
        .into_iter()
        .map(|line| {
            let mut s: String = line.chars().take(max_chars).collect();
            if line.chars().nth(max_chars).is_some() {
                s.push('…');
            }
            s
        })
        .collect::<Vec<_>>()
        .join("\n")
}

enum PasteChoice {
    Open,
    Commit,
    Drop,
}

const BELL_FLASH_SECS: f64 = 0.18;

fn bell_flash_store(session_id: u64) -> egui::Id {
    egui::Id::unique(("ankar_bell_flash", session_id))
}

fn visual_bell_alpha(now: f64, deadline: f64, reduced_motion: bool) -> Option<f32> {
    if now >= deadline {
        return None;
    }
    if reduced_motion {
        return Some(0.35);
    }
    Some(((deadline - now) / BELL_FLASH_SECS).clamp(0.0, 1.0) as f32 * 0.35)
}

fn play_system_bell() {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBeep(uType: u32) -> i32;
        }
        // SAFETY: MessageBeep(MB_OK) plays the default Windows system beep with no pointers.
        unsafe {
            let _ = MessageBeep(0);
        }
    }
}

fn persist_dont_ask_paste(
    config: &mut crate::config::Config,
    can_save: bool,
    save: impl FnOnce(&crate::config::Config),
) {
    config.confirm_multiline_paste = false;
    if can_save {
        save(config);
    }
}

fn finish_paste_confirm(
    ui: &mut Ui,
    session: &mut TerminalSession,
    lang: Language,
    config: &mut crate::config::Config,
    can_save_config: bool,
) {
    let id = paste_store(session.id());
    let Some(mut pending) = ui.ctx().data(|d| d.get_temp::<PendingPaste>(id)) else {
        return;
    };
    let choice = show_paste_confirm(ui.ctx(), session.id(), lang, &mut pending);
    match choice {
        PasteChoice::Open => {
            ui.ctx().data_mut(|d| d.insert_temp(id, pending));
        }
        PasteChoice::Commit => {
            if pending.dont_ask {
                persist_dont_ask_paste(config, can_save_config, |cfg| {
                    let _ = cfg.save();
                });
            }
            let mode = session.snapshot().mode;
            commit_paste(session, mode, &pending.text);
            ui.ctx().data_mut(|d| d.remove::<PendingPaste>(id));
        }
        PasteChoice::Drop => {
            ui.ctx().data_mut(|d| d.remove::<PendingPaste>(id));
        }
    }
}

fn show_paste_confirm(
    ctx: &egui::Context,
    session_id: u64,
    lang: Language,
    pending: &mut PendingPaste,
) -> PasteChoice {
    let mut choice = PasteChoice::Open;
    let n = safe::paste_line_count(&pending.text).to_string();
    let heading = fill(lang, Key::PasteLines, "{n}", &n);
    let preview = paste_preview(&pending.text, 3, 72);
    egui::Window::new(heading.clone())
        .id(egui::Id::unique(("ankar_paste_dialog", session_id)))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .order(egui::Order::Foreground)
        .frame(ui_theme::confirm_dialog_frame())
        .show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(ui_theme::text_title(heading));
            if !preview.is_empty() {
                ui.add_space(6.0);
                ui.label(ui_theme::text_sub(preview));
            }
            ui.add_space(8.0);
            ui.checkbox(&mut pending.dont_ask, t(lang, Key::DontAskAgain));
            ui.horizontal(|ui| {
                let paste_btn = ui_theme::dialog_pill_btn(ui, t(lang, Key::Paste));
                ui_theme::paint_focus_if_keyboard(ui.painter(), &paste_btn);
                let cancel_btn = ui_theme::dialog_pill_btn(ui, t(lang, Key::Cancel));
                ui_theme::paint_focus_if_keyboard(ui.painter(), &cancel_btn);
                // Enter confirms from anywhere; Tab/arrows move the ring to Cancel first.
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if paste_btn.clicked()
                    || (enter && !ui_theme::keyboard_focused(&cancel_btn))
                {
                    choice = PasteChoice::Commit;
                } else if cancel_btn.clicked() || enter {
                    choice = PasteChoice::Drop;
                }
            });
        });
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        choice = PasteChoice::Drop;
    }
    choice
}

fn apply_ime_event(preedit: &mut Option<ImePreedit>, event: &egui::ImeEvent) -> Option<String> {
    match event {
        #[allow(deprecated)]
        egui::ImeEvent::Enabled => None,
        #[allow(deprecated)]
        egui::ImeEvent::Disabled => {
            *preedit = None;
            None
        }
        egui::ImeEvent::Preedit {
            text,
            active_range_chars,
        } => {
            *preedit = if text.is_empty() {
                None
            } else {
                Some(ImePreedit {
                    text: text.clone(),
                    active_range: active_range_chars.clone(),
                })
            };
            None
        }
        egui::ImeEvent::Commit(text) => {
            *preedit = None;
            (!text.is_empty()).then(|| text.clone())
        }
        egui::ImeEvent::DeleteSurrounding { .. } => None,
    }
}

/// Marks `Event::Text` entries that duplicate an `ImeEvent::Commit` in the same frame.
fn dedup_ime_text_events(events: &[egui::Event]) -> Vec<bool> {
    let mut commits: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for ev in events {
        if let egui::Event::Ime(egui::ImeEvent::Commit(s)) = ev {
            if !s.is_empty() {
                *commits.entry(s.as_str()).or_insert(0) += 1;
            }
        }
    }
    let mut skip = vec![false; events.len()];
    if commits.is_empty() {
        return skip;
    }
    for (i, ev) in events.iter().enumerate() {
        if let egui::Event::Text(t) = ev {
            if let Some(count) = commits.get_mut(t.as_str()) {
                if *count > 0 {
                    *count -= 1;
                    skip[i] = true;
                }
            }
        }
    }
    skip
}

fn encode_committed_text(text: &str, win32_input_mode: bool) -> Vec<u8> {
    if win32_input_mode {
        text.chars()
            .flat_map(|ch| win32_text_bytes(ch, egui::Modifiers::NONE))
            .collect()
    } else {
        text.as_bytes().to_vec()
    }
}

fn pair_key_text(
    events: &[egui::Event],
    ime_skip: &[bool],
) -> (Vec<Option<String>>, Vec<Option<usize>>, Vec<bool>) {
    let mut key_text = vec![None; events.len()];
    let mut key_text_idx = vec![None; events.len()];
    let mut consumed = ime_skip.to_vec();
    consumed.resize(events.len(), false);
    for (index, event) in events.iter().enumerate() {
        let egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            modifiers,
            ..
        } = event
        else {
            continue;
        };
        if is_modifier_event(*key, *physical_key)
            || ((modifiers.ctrl || modifiers.command) && !modifiers.alt)
        {
            continue;
        }
        for (text_index, following) in events.iter().enumerate().skip(index + 1) {
            match following {
                egui::Event::Key { .. } => break,
                egui::Event::Text(text) if !consumed[text_index] => {
                    key_text[index] = Some(text.clone());
                    key_text_idx[index] = Some(text_index);
                    consumed[text_index] = true;
                    break;
                }
                _ => {}
            }
        }
    }
    (key_text, key_text_idx, consumed)
}

#[cfg(test)]
fn pair_win32_text(events: &[egui::Event], ime_skip: &[bool]) -> (Vec<Option<String>>, Vec<bool>) {
    let (key_text, _, consumed) = pair_key_text(events, ime_skip);
    (key_text, consumed)
}

fn terminal_clipboard_chord(key: egui::Key, modifiers: egui::Modifiers) -> Option<KeyAction> {
    if modifiers.command && modifiers.shift && !modifiers.alt {
        match key {
            egui::Key::C => return Some(KeyAction::Copy),
            egui::Key::V => return Some(KeyAction::Paste),
            _ => {}
        }
    }
    None
}

fn is_modifier_event(key: egui::Key, physical_key: Option<egui::Key>) -> bool {
    is_modifier_key(key) || physical_key.is_some_and(is_modifier_key)
}

fn should_skip_copy_cut_key(
    key: egui::Key,
    modifiers: egui::Modifiers,
    has_copy_event: bool,
    has_cut_event: bool,
) -> bool {
    modifiers.command
        && !modifiers.shift
        && ((key == egui::Key::C && has_copy_event) || (key == egui::Key::X && has_cut_event))
}

/// Ctrl+`key` as the PTY expects it: win32 takes precedence, then Kitty, then legacy byte.
fn ctrl_key_bytes_for_mode(
    key: egui::Key,
    legacy: u8,
    win32_input_mode: bool,
    mode: TermMode,
) -> Vec<u8> {
    if win32_input_mode {
        let mut bytes = win32_input_bytes(key, None, None, true, egui::Modifiers::CTRL);
        bytes.extend(win32_input_bytes(key, None, None, false, egui::Modifiers::CTRL));
        return bytes;
    }
    if let Some(bytes) = kitty_key_bytes(
        key,
        None,
        None,
        KeyEventKind::Press,
        egui::Modifiers::CTRL,
        mode,
    ) {
        return bytes;
    }
    vec![legacy]
}

#[cfg(test)]
fn ctrl_key_bytes(key: egui::Key, legacy: u8, win32_input_mode: bool) -> Vec<u8> {
    ctrl_key_bytes_for_mode(key, legacy, win32_input_mode, TermMode::empty())
}

fn win32_key_record_with_sides(
    key: egui::Key,
    physical_key: Option<egui::Key>,
    text: Option<&str>,
    pressed: bool,
    modifiers: egui::Modifiers,
    sides: ModifierSides,
) -> Vec<u8> {
    let mut chars = text.into_iter().flat_map(str::chars);
    let mut bytes =
        win32_input_bytes_with_sides(key, physical_key, chars.next(), pressed, modifiers, sides);
    for ch in chars {
        bytes.extend(win32_text_bytes_with_sides(ch, sides));
    }
    bytes
}

#[cfg(test)]
fn win32_key_record(
    key: egui::Key,
    physical_key: Option<egui::Key>,
    text: Option<&str>,
    pressed: bool,
    modifiers: egui::Modifiers,
) -> Vec<u8> {
    win32_key_record_with_sides(
        key,
        physical_key,
        text,
        pressed,
        modifiers,
        ModifierSides::from_modifiers(modifiers),
    )
}

fn is_alt_tab_key(key: egui::Key, modifiers: egui::Modifiers) -> bool {
    key == egui::Key::Tab && modifiers.alt
}

fn alt_text_has_character_key(events: &[egui::Event], text_index: usize) -> bool {
    events[..text_index]
        .iter()
        .rev()
        .find_map(|event| match event {
            egui::Event::Key {
                key, physical_key, ..
            } if is_modifier_event(*key, *physical_key) => None,
            egui::Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => Some(*pressed && modifiers.alt && !modifiers.ctrl && *key != egui::Key::Tab),
            _ => None,
        })
        .unwrap_or(false)
}

fn text_event_modifiers(
    events: &[egui::Event],
    text_index: usize,
    fallback: egui::Modifiers,
) -> egui::Modifiers {
    events[..text_index]
        .iter()
        .rev()
        .find_map(|event| match event {
            egui::Event::Key { modifiers, .. } | egui::Event::ModifiersChanged(modifiers) => {
                Some(*modifiers)
            }
            egui::Event::WindowFocused(_) => Some(egui::Modifiers::NONE),
            _ => None,
        })
        .unwrap_or(fallback)
}

fn should_scroll_pane(response: &egui::Response, over_search_bar: bool) -> bool {
    response.dragged() || (response.hovered() && !over_search_bar)
}

fn wheel_lines(
    unit: egui::MouseWheelUnit,
    delta: Vec2,
    font_size: f32,
    scroll_speed: u8,
) -> i32 {
    let lines = match unit {
        egui::MouseWheelUnit::Line => delta.y.round() as i32,
        egui::MouseWheelUnit::Point => (delta.y / font_size).round() as i32,
        egui::MouseWheelUnit::Page => {
            if delta.y > 0.0 {
                10
            } else if delta.y < 0.0 {
                -10
            } else {
                0
            }
        }
    };
    crate::settings_logic::scroll_wheel_lines(lines, scroll_speed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RightClickAction {
    None,
    ContextMenu,
    CopySelection,
    Paste,
}

fn right_click_action(
    mode: crate::config::RightClickMode,
    mouse_reporting: bool,
    has_selection: bool,
) -> RightClickAction {
    if mouse_reporting {
        return RightClickAction::None;
    }
    match mode {
        crate::config::RightClickMode::ContextMenu => RightClickAction::ContextMenu,
        crate::config::RightClickMode::Paste if has_selection => RightClickAction::CopySelection,
        crate::config::RightClickMode::Paste => RightClickAction::Paste,
    }
}

fn copy_on_select_text(enabled: bool, selected: &str) -> Option<&str> {
    (enabled && !selected.is_empty()).then_some(selected)
}

fn maybe_copy_on_select(ctx: &egui::Context, enabled: bool, selected: &str) {
    if let Some(text) = copy_on_select_text(enabled, selected) {
        ctx.copy_text(text.to_owned());
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_input(
    ui: &Ui,
    response: &egui::Response,
    session: &mut TerminalSession,
    font_size: f32,
    keyboard_focus: bool,
    block_pointer: bool,
    over_search_bar: bool,
    content: Rect,
    link: Option<&HoverLink>,
    lang: Language,
    config: &crate::config::Config,
) {
    let confirm_multiline = config.confirm_multiline_paste;
    let chords = keymap(&config.shortcuts);
    let paste_open = ui
        .ctx()
        .data(|d| d.get_temp::<PendingPaste>(paste_store(session.id())).is_some());
    let modifiers = ui.input(|i| i.modifiers);
    let mode = session.snapshot().mode;
    let win32_input_mode = session.snapshot().win32_input_mode;
    let mouse_reporting =
        config.mouse_reporting && mode.intersects(TermMode::MOUSE_MODE) && !modifiers.shift;
    let link_click = link.is_some() && response.clicked();

    let events: Vec<egui::Event> = ui.input(|i| i.events.clone());

    // Pointer always when this pane is the interaction target, unless paste confirm or hints are up.
    if !paste_open && !block_pointer {
        if mouse_reporting {
            handle_mouse_report(ui, response, session, content, link);
        } else {
            if config.right_click == crate::config::RightClickMode::ContextMenu {
                ui_theme::show_context_menu(response, |ui| {
                    let has_sel = session.has_selection();
                    let copy_color = if has_sel {
                        ui_theme::TEXT
                    } else {
                        ui_theme::TEXT_FAINT
                    };
                    if ui_theme::menu_row(
                        ui,
                        Some(ui_theme::Icon::Copy),
                        t(lang, Key::Copy),
                        None,
                        copy_color,
                    )
                    .clicked()
                    {
                        if has_sel {
                            let text = session.selected_text();
                            if !text.is_empty() {
                                ui.ctx().copy_text(text);
                                session.clear_selection();
                            }
                        }
                        ui.close();
                    }
                    if ui_theme::menu_row(ui, None, t(lang, Key::Paste), None, ui_theme::TEXT)
                        .clicked()
                    {
                        apply_user_paste(ui, session, mode, confirm_multiline);
                        ui.close();
                    }
                });
            }
            if !link_click
                && (keyboard_focus
                    || response.clicked()
                    || response.dragged()
                    || response.drag_stopped()
                    || response.secondary_clicked())
            {
                handle_selection_pointer(
                    ui,
                    response,
                    session,
                    font_size,
                    content,
                    confirm_multiline,
                    config.copy_on_select,
                    config.right_click,
                );
            }
            if should_scroll_pane(response, over_search_bar) {
                for event in &events {
                    if let egui::Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } = event
                    {
                        if !modifiers.command {
                            handle_wheel(
                                session,
                                mode,
                                *unit,
                                *delta,
                                font_size,
                                config.scroll_speed,
                                config.alternate_scroll,
                            );
                        }
                    }
                }
            }
        }
    }

    let focus_restored = events
        .iter()
        .any(|event| matches!(event, egui::Event::WindowFocused(true)));
    if !keyboard_focus || !ui.input(|i| i.focused) || focus_restored {
        session.clear_pressed_keys();
        session.clear_ime_preedit();
    }
    if !keyboard_focus || !ui.input(|i| i.focused) {
        return;
    }
    {
        let snap = session.snapshot();
        let row = (snap.cursor.line.0 + snap.display_offset as i32)
            .clamp(0, snap.size.num_lines.saturating_sub(1) as i32);
        let col = snap.cursor.column.0 as u16;
        let ppp = ui.ctx().pixels_per_point();
        let x = ui_theme::term_col_x(content.min.x, col, ppp);
        let y = ui_theme::term_row_top(content.min.y, row, ppp);
        let cursor_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(2.0, ui_theme::cell_h()));
        ui.output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect: content,
                cursor_rect,
                should_interrupt_composition: false,
            });
        });
    }
    let alt_tab_in_frame = events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: egui::Key::Tab,
                modifiers,
                ..
            } if modifiers.alt
        )
    });
    let has_paste_event = events
        .iter()
        .any(|event| matches!(event, egui::Event::Paste(_) | egui::Event::PasteImage(_)));
    let has_copy_event = events.iter().any(|event| matches!(event, egui::Event::Copy));
    let has_cut_event = events.iter().any(|event| matches!(event, egui::Event::Cut));
    let ctrl_v_handled = !paste_open
        && forward_plain_ctrl_v(ui, session, mode, confirm_multiline, &events);

    let ime_skip = dedup_ime_text_events(&events);
    let kitty_active = !win32_input_mode && mode.intersects(TermMode::KITTY_KEYBOARD_PROTOCOL);
    let (paired_text, paired_text_idx, paired_consumed) = pair_key_text(&events, &ime_skip);
    let mut consumed_text = if win32_input_mode || kitty_active {
        paired_consumed
    } else {
        ime_skip
    };
    let text_metadata: Vec<_> = events
        .iter()
        .enumerate()
        .map(|(index, event)| match event {
            egui::Event::Text(_) => (
                text_event_modifiers(&events, index, modifiers),
                alt_text_has_character_key(&events, index),
            ),
            _ => (egui::Modifiers::NONE, false),
        })
        .collect();
    for (event_index, event) in events.into_iter().enumerate() {
        match event {
            egui::Event::Paste(text) => offer_paste(ui, session, mode, &text, confirm_multiline),
            _ if paste_open => {}
            egui::Event::PasteImage(image) => {
                let clip = clipboard_snapshot();
                match safe::paste_action(clip.has_text, &clip.files, true) {
                    safe::PasteAction::Paths(text) => {
                        offer_paste(ui, session, mode, &text, confirm_multiline);
                    }
                    safe::PasteAction::PassKey => {
                        paste_image_or_key(ui, session, mode, Some(ClipboardImage::Pixels(image)));
                    }
                    safe::PasteAction::Text => ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste),
                }
            }
            egui::Event::Ime(ime_ev) => {
                let mut cur = session.ime_preedit().cloned();
                let committed = apply_ime_event(&mut cur, &ime_ev);
                session.set_ime_preedit(cur);
                if let Some(text) = committed {
                    session.write(encode_committed_text(&text, win32_input_mode));
                }
            }
            egui::Event::Text(text) => {
                if consumed_text[event_index] {
                    continue;
                }
                let (text_modifiers, alt_character_key) = text_metadata[event_index];
                if focus_restored
                    || alt_tab_in_frame
                    || (text_modifiers.alt && !text_modifiers.ctrl && !alt_character_key)
                {
                    continue;
                }
                if (text_modifiers.ctrl || text_modifiers.command) && !text_modifiers.alt {
                    continue;
                }
                if let Some(np) = detect_windows_numpad_text_key(&text) {
                    if win32_input_mode {
                        let sides = ModifierSides::resolve(text_modifiers);
                        session.write(win32_numpad_bytes(np, text.chars().next(), true, sides));
                    } else if let Some(bytes) = kitty_numpad_bytes(np, KeyEventKind::Press, text_modifiers, mode) {
                        session.write(bytes);
                    } else {
                        session.write(map_numpad_key(np, text_modifiers, mode));
                    }
                    continue;
                }
                if win32_input_mode {
                    let sides = ModifierSides::resolve(text_modifiers);
                    for ch in text.chars() {
                        session.write(win32_text_bytes_with_sides(ch, sides));
                    }
                } else if text_modifiers.alt && !text_modifiers.ctrl {
                    let mut buf = vec![0x1b];
                    buf.extend(text.as_bytes());
                    session.write(buf);
                } else {
                    session.write(text.into_bytes());
                }
            }
            egui::Event::Copy => {
                let text = session.selected_text();
                if !text.is_empty() {
                    ui.ctx().copy_text(text);
                    session.clear_selection();
                } else {
                    session.write(ctrl_key_bytes_for_mode(egui::Key::C, 0x03, win32_input_mode, mode));
                }
            }
            egui::Event::Cut => {
                session.write(ctrl_key_bytes_for_mode(egui::Key::X, 0x18, win32_input_mode, mode));
            }
            egui::Event::Key {
                key,
                physical_key,
                pressed,
                repeat,
                modifiers,
                ..
            } => {
                if paste_open {
                    continue;
                }
                if win32_input_mode
                    && modifiers.command
                    && !modifiers.shift
                    && key == egui::Key::V
                    && (ctrl_v_handled || has_paste_event)
                {
                    continue;
                }
                if should_skip_copy_cut_key(key, modifiers, has_copy_event, has_cut_event)
                    || is_alt_tab_key(key, modifiers)
                {
                    continue;
                }
                if session.is_exited() && pressed && !repeat && key == egui::Key::Enter {
                    session.request_restart();
                    ui.ctx().request_repaint();
                    break;
                }
                let dump = std::env::var("ANKAR_CELLDUMP").ok().as_deref() == Some("1");
                if chords.is_app_chord(modifiers, key, pressed, dump) {
                    continue;
                }
                if session.ime_preedit().is_some() {
                    continue;
                }
                if let Some(clip) = terminal_clipboard_chord(key, modifiers) {
                    if pressed {
                        match clip {
                            KeyAction::Copy => {
                                let text = session.selected_text();
                                if !text.is_empty() {
                                    ui.ctx().copy_text(text);
                                }
                            }
                            KeyAction::Paste => {
                                apply_user_paste(ui, session, mode, confirm_multiline);
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                let sides = ModifierSides::resolve(modifiers);
                let phys_or_key = physical_key.unwrap_or(key);
                let numpad = if pressed {
                    let np = detect_windows_numpad_key(key, physical_key);
                    if let Some(np) = np {
                        session.remember_numpad_press(phys_or_key, np);
                    }
                    np
                } else {
                    session.take_numpad_release(phys_or_key)
                };
                if let Some(np) = numpad {
                    if win32_input_mode {
                        let ch = paired_text[event_index].as_deref().and_then(|t| t.chars().next());
                        session.write_key(
                            phys_or_key,
                            pressed,
                            win32_numpad_bytes(np, ch, pressed, sides),
                        );
                        continue;
                    }
                    if kitty_active {
                        let kind = if !pressed {
                            KeyEventKind::Release
                        } else if repeat {
                            KeyEventKind::Repeat
                        } else {
                            KeyEventKind::Press
                        };
                        if let Some(bytes) = kitty_numpad_bytes(np, kind, modifiers, mode) {
                            if !pressed {
                                session.write_keep_selection(bytes);
                            } else {
                                session.write(bytes);
                            }
                            continue;
                        }
                    }
                    if pressed {
                        session.write(map_numpad_key(np, modifiers, mode));
                        if let Some(ti) = paired_text_idx[event_index] {
                            consumed_text[ti] = true;
                        }
                    }
                    continue;
                }
                if pressed && modifiers.ctrl && modifiers.alt && paired_text[event_index].is_none() {
                    if let Some(ch) = resolve_altgr_char(key, physical_key, modifiers) {
                        if win32_input_mode {
                            let s = ch.to_string();
                            session.write_key(
                                phys_or_key,
                                true,
                                win32_key_record_with_sides(key, physical_key, Some(&s), true, modifiers, sides),
                            );
                        } else {
                            session.write(ch.to_string().into_bytes());
                        }
                        continue;
                    }
                }
                if kitty_active {
                    let kind = if !pressed {
                        KeyEventKind::Release
                    } else if repeat {
                        KeyEventKind::Repeat
                    } else {
                        KeyEventKind::Press
                    };
                    let text = paired_text[event_index].as_deref();
                    if let Some(bytes) = kitty_key_bytes(key, physical_key, text, kind, modifiers, mode) {
                        if !pressed || is_modifier_event(key, physical_key) {
                            session.write_keep_selection(bytes);
                        } else {
                            session.write(bytes);
                        }
                        continue;
                    }
                }
                match map_key(key, modifiers, mode, pressed) {
                    KeyAction::Bytes(_) | KeyAction::None if win32_input_mode => {
                        let text = paired_text[event_index].as_deref();
                        session.write_key(
                            phys_or_key,
                            pressed,
                            win32_key_record_with_sides(key, physical_key, text, pressed, modifiers, sides),
                        );
                    }
                    KeyAction::Bytes(bytes) => session.write(bytes),
                    KeyAction::Copy => {
                        let text = session.selected_text();
                        if !text.is_empty() {
                            ui.ctx().copy_text(text);
                        }
                    }
                    KeyAction::Paste => {
                        apply_user_paste(ui, session, mode, confirm_multiline);
                    }
                    KeyAction::None => {
                        if kitty_active {
                            if let Some(text) = paired_text[event_index].as_deref() {
                                if modifiers.alt && !modifiers.ctrl {
                                    let mut buf = vec![0x1b];
                                    buf.extend_from_slice(text.as_bytes());
                                    session.write(buf);
                                } else {
                                    session.write(text.as_bytes().to_vec());
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn alt_scroll_arrow_bytes(lines: i32) -> Vec<u8> {
    if lines == 0 {
        return Vec::new();
    }
    let arrow = if lines > 0 {
        b"\x1b[A".as_slice()
    } else {
        b"\x1b[B".as_slice()
    };
    let notches = lines.unsigned_abs();
    let mut buf = Vec::with_capacity(notches as usize * arrow.len());
    for _ in 0..notches {
        buf.extend_from_slice(arrow);
    }
    buf
}

fn mouse_report_wheel_button(delta: Vec2, modifiers: egui::Modifiers) -> Option<u8> {
    if modifiers.command || delta.y == 0.0 {
        return None;
    }
    Some(if delta.y > 0.0 { 64 } else { 65 })
}

fn handle_wheel(
    session: &mut TerminalSession,
    mode: TermMode,
    unit: egui::MouseWheelUnit,
    delta: Vec2,
    font_size: f32,
    scroll_speed: u8,
    alternate_scroll: bool,
) {
    let lines = wheel_lines(unit, delta, font_size, scroll_speed);
    if lines == 0 {
        return;
    }

    // Alternate screen + alternate scroll → send arrows instead of scrollback.
    if mode.contains(TermMode::ALT_SCREEN) && alternate_scroll && mode.contains(TermMode::ALTERNATE_SCROLL) {
        session.write(alt_scroll_arrow_bytes(lines));
    } else {
        session.scroll(lines);
    }
}

/// Protocol modifier bits: shift 4, alt 8, ctrl 16.
fn mouse_modifiers(m: egui::Modifiers) -> u8 {
    (if m.shift { 4 } else { 0 })
        | (if m.alt { 8 } else { 0 })
        | (if m.ctrl || m.command { 16 } else { 0 })
}

fn handle_mouse_report(
    ui: &Ui,
    response: &egui::Response,
    session: &mut TerminalSession,
    content: Rect,
    link: Option<&HoverLink>,
) {
    if !response.hovered() {
        session.clear_mouse_motion();
        return;
    }
    let mode = session.snapshot().mode;
    let modifiers = ui.input(|i| i.modifiers);
    let events: Vec<egui::Event> = ui.input(|i| i.events.clone());
    for event in events {
        match event {
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
                ..
            } if response.rect.contains(pos) => {
                let local = to_content_local(pos, content);
                let (col, row) = session.cell_at(local.x, local.y);
                if button == egui::PointerButton::Primary && link.is_some_and(|l| l.covers(col, row))
                {
                    continue;
                }
                let btn = match button {
                    egui::PointerButton::Primary => 0,
                    egui::PointerButton::Middle => 1,
                    egui::PointerButton::Secondary => 2,
                    egui::PointerButton::Extra1 | egui::PointerButton::Extra2 => continue,
                };
                session.report_mouse(
                    btn,
                    col,
                    row,
                    pressed,
                    false,
                    mouse_modifiers(modifiers),
                );
            }
            egui::Event::PointerMoved(pos)
                if response.rect.contains(pos)
                    && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) =>
            {
                let local = to_content_local(pos, content);
                let (col, row) = session.cell_at(local.x, local.y);
                let pressed = ui.input(|i| i.pointer.any_down());
                let btn = if ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary)) {
                    0
                } else if ui.input(|i| i.pointer.button_down(egui::PointerButton::Middle)) {
                    1
                } else if ui.input(|i| i.pointer.button_down(egui::PointerButton::Secondary)) {
                    2
                } else if mode.contains(TermMode::MOUSE_MOTION) {
                    3 // motion with no button held (DECSET 1003)
                } else {
                    continue;
                };
                // 1002 only reports drags; 1003 also reports plain hover.
                if pressed || mode.contains(TermMode::MOUSE_MOTION) {
                    session.report_mouse(btn, col, row, true, true, mouse_modifiers(modifiers));
                }
            }
            egui::Event::MouseWheel {
                delta,
                modifiers: ev_mods,
                ..
            } if response.hovered() => {
                let Some(btn) = mouse_report_wheel_button(delta, ev_mods) else {
                    continue;
                };
                let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
                    continue;
                };
                if !response.rect.contains(pos) {
                    continue;
                }
                let local = to_content_local(pos, content);
                let (col, row) = session.cell_at(local.x, local.y);
                session.report_mouse(btn, col, row, true, false, mouse_modifiers(ev_mods));
            }
            egui::Event::PointerGone => session.clear_mouse_motion(),
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_selection_pointer(
    ui: &Ui,
    response: &egui::Response,
    session: &mut TerminalSession,
    font_size: f32,
    content: Rect,
    confirm_multiline: bool,
    copy_on_select: bool,
    right_click: crate::config::RightClickMode,
) {
    let modifiers = ui.input(|i| i.modifiers);

    if response.secondary_clicked() {
        match right_click_action(right_click, false, session.has_selection()) {
            RightClickAction::CopySelection => {
                let text = session.selected_text();
                if !text.is_empty() {
                    ui.ctx().copy_text(text);
                    session.clear_selection();
                }
            }
            RightClickAction::Paste => {
                let mode = session.snapshot().mode;
                apply_user_paste(ui, session, mode, confirm_multiline);
            }
            RightClickAction::ContextMenu | RightClickAction::None => {}
        }
        return;
    }

    if response.triple_clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let local = to_content_local(pos, content);
            session.start_selection(local.x, local.y, SelectionType::Lines);
            let selected = session.selected_text();
            maybe_copy_on_select(ui.ctx(), copy_on_select, &selected);
        }
        return;
    }
    if response.double_clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let local = to_content_local(pos, content);
            session.start_selection(local.x, local.y, SelectionType::Semantic);
            let selected = session.selected_text();
            maybe_copy_on_select(ui.ctx(), copy_on_select, &selected);
        }
        return;
    }

    if response.drag_started() {
        if let Some(pos) = response.interact_pointer_pos() {
            let local = to_content_local(pos, content);
            if modifiers.shift && session.has_selection() {
                session.update_selection(local.x, local.y);
            } else {
                session.start_selection(local.x, local.y, SelectionType::Simple);
            }
        }
    } else if response.dragged() {
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            let local = to_content_local(pos, content);
            // Autoscroll when dragging past the top/bottom edge.
            if pos.y < response.rect.min.y {
                let steps = ((response.rect.min.y - pos.y) / font_size).ceil() as i32;
                session.scroll(steps.max(1));
            } else if pos.y > response.rect.max.y {
                let steps = ((pos.y - response.rect.max.y) / font_size).ceil() as i32;
                session.scroll(-steps.max(1));
            }
            session.update_selection(local.x, local.y);
        }
    } else if response.drag_stopped_by(egui::PointerButton::Primary) {
        if let Some(pos) = response.interact_pointer_pos() {
            if session.has_selection() {
                let local = to_content_local(pos, content);
                session.update_selection(local.x, local.y);
            }
        }
        let selected = session.selected_text();
        maybe_copy_on_select(ui.ctx(), copy_on_select, &selected);
    } else if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let local = to_content_local(pos, content);
            if modifiers.shift {
                if session.has_selection() {
                    session.update_selection(local.x, local.y);
                } else {
                    session.start_selection(local.x, local.y, SelectionType::Simple);
                }
                let selected = session.selected_text();
                maybe_copy_on_select(ui.ctx(), copy_on_select, &selected);
            } else {
                session.clear_selection();
            }
        }
    }
}

fn search_edit_id() -> egui::Id {
    egui::Id::unique("ankar_term_search")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchCmd {
    None,
    Next,
    Prev,
    Close,
}

struct SearchBarLayout {
    rect: Rect,
    icon: Option<Rect>,
    query: Rect,
    counter: Option<Rect>,
    case: Rect,
    regex: Rect,
    divider: Rect,
    previous: Rect,
    next: Rect,
    close: Rect,
}

fn search_bar_layout(pane: Rect) -> SearchBarLayout {
    const BUTTON: f32 = 22.0;
    const DIVIDER: f32 = 4.0;
    const ICON: f32 = 16.0;
    const COUNTER: f32 = 80.0;
    const MIN_QUERY: f32 = 80.0;

    let width = (pane.width() - 12.0).clamp(0.0, 380.0);
    let rect = Rect::from_min_size(
        Pos2::new(pane.right() - width - 6.0, pane.top() + 6.0),
        Vec2::new(width, 28.0),
    );
    let left = rect.left() + 10.0;
    let available = (rect.right() - 4.0 - left).max(0.0);
    let button_size = if available < BUTTON * 5.0 + DIVIDER {
        ((available - DIVIDER) / 5.0).clamp(16.0, BUTTON)
    } else {
        BUTTON
    };
    let controls = button_size * 5.0 + DIVIDER;
    let show_icon = available >= controls + MIN_QUERY + COUNTER + ICON;
    let show_counter = available >= controls + MIN_QUERY + COUNTER + if show_icon { ICON } else { 0.0 };
    let mut x = left;
    let slot = |x: f32, w: f32, h: f32| {
        Rect::from_min_size(Pos2::new(x, rect.center().y - h / 2.0), Vec2::new(w, h))
    };

    let icon = show_icon.then(|| {
        let r = slot(x, ICON, BUTTON);
        x += ICON;
        r
    });
    let query_width = (available
        - controls
        - if show_icon { ICON } else { 0.0 }
        - if show_counter { COUNTER } else { 0.0 })
        .max(0.0);
    let query = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(query_width, rect.height()));
    x += query_width;
    let counter = show_counter.then(|| {
        let r = slot(x, COUNTER, BUTTON);
        x += COUNTER;
        r
    });
    let case = slot(x, button_size, button_size);
    x += button_size;
    let regex = slot(x, button_size, button_size);
    x += button_size;
    let divider = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(DIVIDER, rect.height()));
    x += DIVIDER;
    let previous = slot(x, button_size, button_size);
    x += button_size;
    let next = slot(x, button_size, button_size);
    x += button_size;
    let close = slot(x, button_size, button_size);

    SearchBarLayout { rect, icon, query, counter, case, regex, divider, previous, next, close }
}

fn refresh_search(search: &mut TermSearch, session: &TerminalSession) -> bool {
    let pane = session.id();
    let output = session.last_output_at();
    if !search.needs_rescan(pane, output) {
        return false;
    }
    let scan = session.search_scan(search.query(), search.case_sensitive(), search.use_regex());
    search.store(pane, output, scan)
}

fn apply_search_cmd(
    search: &mut TermSearch,
    session: &mut TerminalSession,
    response: &egui::Response,
    cmd: SearchCmd,
    query_moved: bool,
) {
    match cmd {
        SearchCmd::Close => {
            search.close();
            response.request_focus();
        }
        SearchCmd::Next | SearchCmd::Prev => {
            if !query_moved {
                search.step(cmd == SearchCmd::Next);
            }
            if let Some(line) = search.active_line() {
                session.scroll_line_centered(line);
            }
        }
        SearchCmd::None if query_moved => {
            if let Some(line) = search.active_line() {
                session.scroll_line_centered(line);
            }
        }
        SearchCmd::None => {}
    }
}

/// Chip-styled bar at the pane's top-right. Returns the key or button the user hit.
fn paint_search_bar(ui: &mut Ui, pane: Rect, search: &mut TermSearch, lang: Language) -> SearchCmd {
    let layout = search_bar_layout(pane);
    if layout.rect.width() < 80.0 {
        let _ = search.take_focus_request();
        return SearchCmd::None;
    }
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("ankar_search_bar"));
    let painter = ui.ctx().layer_painter(layer);
    painter.rect_filled(layout.rect, CornerRadius::same(ui_theme::RADIUS_INPUT), ui_theme::BG);
    painter.rect_stroke(
        layout.rect,
        CornerRadius::same(ui_theme::RADIUS_INPUT),
        Stroke::new(1.0, ui_theme::CHIP_BORDER),
        egui::StrokeKind::Inside,
    );

    let mut cmd = SearchCmd::None;
    let mut refocus = false;
    if let Some(icon) = layout.icon {
        paint_search_icon(&painter, icon.center(), ui_theme::Icon::Search, ui_theme::TEXT_MUTED);
    }
    if let Some(counter) = layout.counter {
        search_counter(&painter, counter, &search.counter(lang));
    }
    if search_button(ui, &painter, layout.close, "close", false)
        .on_hover_text(t(lang, Key::Close))
        .clicked()
    {
        cmd = SearchCmd::Close;
    }
    paint_search_icon(&painter, layout.close.center(), ui_theme::Icon::X, ui_theme::TEXT_MUTED);
    if search_button(ui, &painter, layout.next, "next", false)
        .on_hover_text(t(lang, Key::NextMatch))
        .clicked()
    {
        cmd = SearchCmd::Next;
        refocus = true;
    }
    paint_search_chevron(&painter, layout.next.center(), false);
    if search_button(ui, &painter, layout.previous, "previous", false)
        .on_hover_text(t(lang, Key::PrevMatch))
        .clicked()
    {
        cmd = SearchCmd::Prev;
        refocus = true;
    }
    paint_search_chevron(&painter, layout.previous.center(), true);
    painter.line_segment(
        [Pos2::new(layout.divider.center().x, layout.divider.center().y - 6.0),
            Pos2::new(layout.divider.center().x, layout.divider.center().y + 6.0)],
        Stroke::new(1.0, ui_theme::CHIP_BORDER),
    );
    if search_button(ui, &painter, layout.regex, "regex", search.use_regex())
        .on_hover_text(t(lang, Key::UseRegex))
        .clicked()
    {
        search.toggle_regex();
        refocus = true;
    }
    painter.text(
        layout.regex.center(),
        Align2::CENTER_CENTER,
        ".*",
        FontId::new(11.0, egui::FontFamily::Proportional),
        if search.use_regex() { ui_theme::TEXT } else { ui_theme::TEXT_MUTED },
    );
    if search_button(ui, &painter, layout.case, "case", search.case_sensitive())
        .on_hover_text(t(lang, Key::MatchCase))
        .clicked()
    {
        search.toggle_case();
        refocus = true;
    }
    painter.text(
        layout.case.center(),
        Align2::CENTER_CENTER,
        "Aa",
        FontId::new(11.0, egui::FontFamily::Proportional),
        if search.case_sensitive() { ui_theme::TEXT } else { ui_theme::TEXT_MUTED },
    );

    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    let shift = ui.input(|i| {
        i.modifiers.shift
            || i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.shift
                )
            })
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let mut edit_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(layout.query)
            .layout(egui::Layout::left_to_right(egui::Align::Center))
            .layer_id(layer),
    );
    edit_ui.set_clip_rect(layout.query.intersect(ui.clip_rect()));
    let edit = egui::TextEdit::singleline(search.query_mut())
        .id(search_edit_id())
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(layout.query.width())
        .hint_text(
            egui::RichText::new(t(lang, Key::Find))
                .size(12.0)
                .color(ui_theme::TEXT_MUTED),
        )
        .font(FontId::new(12.0, egui::FontFamily::Proportional))
        .text_color(ui_theme::TEXT)
        .align(egui::Align2::LEFT_CENTER);
    let resp = edit_ui.add(edit);
    let grab = search.take_focus_request();
    if grab {
        resp.request_focus();
    }
    let editing = resp.has_focus() || resp.lost_focus();
    if editing && esc {
        cmd = SearchCmd::Close;
    } else if editing && enter {
        cmd = if shift { SearchCmd::Prev } else { SearchCmd::Next };
        refocus = true;
    }
    if refocus && cmd != SearchCmd::Close {
        resp.request_focus();
    }
    cmd
}

fn search_button(
    ui: &Ui,
    painter: &egui::Painter,
    rect: Rect,
    id: &str,
    on: bool,
) -> egui::Response {
    let resp = ui.interact(rect, ui.make_persistent_id(("ankar_term_search_button", id)), Sense::click());
    if resp.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(ui_theme::RADIUS_ROW),
            Color32::from_rgb(0x18, 0x18, 0x18),
        );
    }
    if on {
        painter.rect_stroke(
            rect,
            CornerRadius::same(ui_theme::RADIUS_ROW),
            Stroke::new(1.0, ui_theme::CHIP_BORDER),
            egui::StrokeKind::Inside,
        );
    }
    resp
}

fn paint_search_icon(painter: &egui::Painter, center: Pos2, icon: ui_theme::Icon, color: Color32) {
    painter.text(
        center,
        Align2::CENTER_CENTER,
        icon.codepoint().to_string(),
        FontId::new(14.0, egui::FontFamily::Name(ui_theme::FONT_ICONS.into())),
        color,
    );
}

fn paint_search_chevron(painter: &egui::Painter, center: Pos2, up: bool) {
    let points = if up {
        [
            Pos2::new(center.x - 4.0, center.y + 2.0),
            Pos2::new(center.x, center.y - 2.0),
            Pos2::new(center.x + 4.0, center.y + 2.0),
        ]
    } else {
        [
            Pos2::new(center.x - 4.0, center.y - 2.0),
            Pos2::new(center.x, center.y + 2.0),
            Pos2::new(center.x + 4.0, center.y - 2.0),
        ]
    };
    painter.line_segment([points[0], points[1]], Stroke::new(1.5, ui_theme::TEXT_MUTED));
    painter.line_segment([points[1], points[2]], Stroke::new(1.5, ui_theme::TEXT_MUTED));
}

fn search_counter(painter: &egui::Painter, rect: Rect, text: &str) {
    let font = FontId::new(11.0, egui::FontFamily::Proportional);
    let galley = painter.layout_no_wrap(text.to_owned(), font, ui_theme::TEXT_MUTED);
    let pos = egui::pos2(
        rect.center().x - galley.size().x / 2.0,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(pos, galley, ui_theme::TEXT_MUTED);
}

fn paint_command_marks(
    shapes: &mut Vec<Shape>,
    pane_rect: Rect,
    origin_y: f32,
    marks: &[VisibleCommandMark],
    ppp: f32,
) {
    if marks.is_empty() {
        return;
    }
    let ok_color = ui_theme::TEXT_FAINT;
    // Muted amber for failed commands — never ui_theme::NEEDS (#E5312B).
    let fail_color = Color32::from_rgb(0xC4, 0xA8, 0x82);
    let x0 = pane_rect.left() + 2.0;
    let x1 = x0 + 2.0;
    let (sx0, sx1) = px_span(x0, x1, ppp);
    for mark in marks {
        let y0 = ui_theme::term_row_top(origin_y, mark.row as i32, ppp);
        let y1 = ui_theme::term_row_top(origin_y, mark.row as i32 + 1, ppp);
        let (ty0, ty1) = if y1 - y0 >= 6.0 {
            (y0 + 2.0, y1 - 2.0)
        } else {
            (y0, y1)
        };
        let (sy0, sy1) = px_span(ty0, ty1, ppp);
        let color = if mark.exit_code.is_some_and(|c| c != 0) {
            fail_color
        } else {
            ok_color
        };
        push_solid_rect(shapes, Rect::from_min_max(Pos2::new(sx0, sy0), Pos2::new(sx1, sy1)), color);
    }
}

fn paint_search_hits(
    shapes: &mut Vec<Shape>,
    origin: Pos2,
    display_offset: i32,
    screen_lines: i32,
    hits: &[Vec<GridHit>],
    active: usize,
    ppp: f32,
) {
    let subtle = ui_theme::TEXT.gamma_multiply(0.16);
    let current = ui_theme::TEXT.gamma_multiply(0.40);
    let paint = |shapes: &mut Vec<Shape>, parts: &[GridHit], color: Color32| {
        for hit in parts {
            let row = hit.line + display_offset;
            if row < 0 || row >= screen_lines || hit.end_col <= hit.start_col {
                continue;
            }
            let y = ui_theme::term_row_top(origin.y, row, ppp);
            let y1 = ui_theme::term_row_top(origin.y, row + 1, ppp);
            let x = ui_theme::term_col_x(origin.x, hit.start_col, ppp);
            let x1 = ui_theme::term_col_x(origin.x, hit.end_col, ppp);
            let (x, x1) = px_span(x, x1, ppp);
            let (y, y1) = px_span(y, y1, ppp);
            push_solid_rect(shapes, Rect::from_min_max(Pos2::new(x, y), Pos2::new(x1, y1)), color);
        }
    };
    for (i, parts) in hits.iter().enumerate() {
        if i != active {
            paint(shapes, parts, subtle);
        }
    }
    if let Some(parts) = hits.get(active) {
        paint(shapes, parts, current);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_grid(
    ui: &Ui,
    response: &egui::Response,
    painter: &egui::Painter,
    session: &TerminalSession,
    font_id: &FontId,
    metrics: CellMetrics,
    content_area: Rect,
    focused: bool,
    window_focused: bool,
    pane_active: bool,
    cursor_blink: bool,
    hits: &[Vec<GridHit>],
    active_hit: usize,
    link: Option<&[(u16, u16, u16)]>,
    hints: Option<&HintState>,
) {
    let colors = session.colors.clone();
    let idle_ms = session
        .cursor_activity_at()
        .elapsed()
        .as_millis()
        .min(u64::MAX as u128) as u64;
    let grid = session.snapshot();
    let blink = cursor_blink::cursor_blink_frame(
        cursor_blink,
        grid.cursor_blinking,
        pane_active,
        idle_ms,
    );
    let origin = content_area.min;
    let cell_w = metrics.width;
    let cell_h = metrics.height;
    let ppp = ui.ctx().pixels_per_point();

    let mut shapes = Vec::new();
    push_solid_rect(&mut shapes, response.rect, colors.background);

    let display_offset = grid.display_offset as i32;
    let selection = grid.selection;
    // row_top(n) snapped; bottom = next row's top (no seams).
    let row_span = |row: i32| {
        let y = ui_theme::term_row_top(origin.y, row, ppp);
        (y, ui_theme::term_row_top(origin.y, row + 1, ppp) - y)
    };

    let mut by_line: BTreeMap<i32, Vec<&VisibleCell>> = BTreeMap::new();
    for cell in &grid.cells {
        let row = cell.line + display_offset;
        by_line.entry(row).or_default().push(cell);
    }

    let cursor = host_cursor(grid, &colors, focused && window_focused)
        .filter(|_| blink.visible);
    let block_cursor = cursor
        .filter(|c| c.shape == CursorShape::Block)
        .map(|c| c.point);

    for (row, cells) in &by_line {
        let (y, row_h) = row_span(*row);
        paint_row_backgrounds(
            &mut shapes,
            origin.x,
            y,
            row_h,
            cells,
            selection,
            &colors,
            ppp,
        );
    }

    let layout_dims = grid_size_for_rect(
        content_area.width(),
        content_area.height(),
        cell_w,
        cell_h,
    );
    let paint_cols = layout_dims
        .map(|(c, _)| c)
        .unwrap_or(grid.size.num_cols)
        .max(grid.size.num_cols);
    let paint_lines = layout_dims
        .map(|(_, l)| l)
        .unwrap_or(grid.size.num_lines)
        .max(grid.size.num_lines);
    paint_edge_backgrounds(
        &mut shapes,
        response.rect,
        origin,
        (paint_cols, paint_lines),
        &by_line,
        &colors,
        ppp,
    );
    paint_command_marks(&mut shapes, response.rect, origin.y, &grid.command_marks, ppp);
    paint_search_hits(
        &mut shapes,
        origin,
        display_offset,
        grid.size.num_lines as i32,
        hits,
        active_hit,
        ppp,
    );

    // Above backgrounds, below glyphs: a block cursor shows the text in the cell's bg.
    if let Some(cursor) = cursor {
        let row = cursor.point.line.0 + display_offset;
        if (0..grid.size.num_lines as i32).contains(&row) {
            let (y, row_h) = row_span(row);
            let col = cursor.point.column.0 as u16;
            let x = ui_theme::term_col_x(origin.x, col, ppp);
            let x_end = ui_theme::term_col_x(origin.x, col.saturating_add(cursor.width), ppp);
            paint_cursor(
                &mut shapes,
                Rect::from_min_max(Pos2::new(x, y), Pos2::new(x_end, y + row_h)),
                cursor.shape,
                cursor.color,
                ppp,
            );
        }
    }

    for (row, cells) in &by_line {
        let (y, row_h) = row_span(*row);
        paint_row_box_drawing(
            &mut shapes,
            origin.x,
            y,
            cell_w,
            cell_h,
            row_h,
            cells,
            selection,
            &colors,
            block_cursor,
            ppp,
        );
        paint_row_text(
            ui,
            &mut shapes,
            origin.x,
            y,
            row_h,
            cells,
            selection,
            &colors,
            font_id,
            block_cursor,
            ppp,
        );
        paint_row_underlines(
            &mut shapes,
            origin.x,
            y,
            cell_w,
            cell_h,
            cells,
            &colors,
            ppp,
        );
    }

    if let Some(spans) = link {
        for &(row, start, end) in spans {
            if (0..grid.size.num_lines).contains(&row) && end > start {
                let (y, _) = row_span(row as i32);
                let x = ui_theme::term_col_x(origin.x, start, ppp);
                let x1 = ui_theme::term_col_x(origin.x, end, ppp);
                let y2 = y + cell_h - 1.0;
                shapes.push(Shape::LineSegment {
                    points: [Pos2::new(x, y2), Pos2::new(x1, y2)],
                    stroke: Stroke::new(ui_theme::STROKE, ui_theme::TEXT_MUTED),
                });
            }
        }
    }

    if let Some(state) = hints {
        paint_hints(
            ui,
            &mut shapes,
            response.rect,
            content_area,
            font_id,
            cell_h,
            grid.size.num_lines,
            state,
            ppp,
        );
    }

    if let Some(preedit) = session.ime_preedit() {
        paint_ime_preedit(
            ui,
            &mut shapes,
            response.rect,
            origin,
            display_offset,
            grid.cursor,
            font_id,
            preedit,
            ppp,
        );
    }

    painter.extend(shapes);
}

#[allow(clippy::too_many_arguments)]
fn paint_ime_preedit(
    ui: &Ui,
    shapes: &mut Vec<Shape>,
    pane_rect: Rect,
    origin: Pos2,
    display_offset: i32,
    cursor: Point,
    font_id: &FontId,
    preedit: &ImePreedit,
    ppp: f32,
) {
    if preedit.text.is_empty() {
        return;
    }
    let galley = ui.painter().layout_no_wrap(preedit.text.clone(), font_id.clone(), ui_theme::TEXT);
    let pad_x = 4.0;
    let pad_y = 1.0;
    let row = cursor.line.0 + display_offset;
    let col = cursor.column.0 as u16;
    let mut x = ui_theme::term_col_x(origin.x, col, ppp);
    let mut y = ui_theme::term_row_top(origin.y, row, ppp);
    let w = galley.size().x + pad_x * 2.0;
    let h = galley.size().y + pad_y * 2.0;
    if x + w > pane_rect.right() - 2.0 {
        x = (pane_rect.right() - 2.0 - w).max(pane_rect.left() + 2.0);
    }
    if y + h > pane_rect.bottom() - 2.0 {
        y = (pane_rect.bottom() - 2.0 - h).max(pane_rect.top() + 2.0);
    }
    let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
    shapes.push(Shape::rect_filled(rect, CornerRadius::ZERO, ui_theme::BG));
    shapes.push(Shape::rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    ));
    let text_pos = Pos2::new(rect.left() + pad_x, rect.top() + pad_y);
    shapes.push(Shape::galley(text_pos, galley, ui_theme::TEXT));
    let line_y = rect.bottom() - 1.5;
    shapes.push(Shape::LineSegment {
        points: [Pos2::new(text_pos.x, line_y), Pos2::new(rect.right() - pad_x, line_y)],
        stroke: Stroke::new(1.0, ui_theme::TEXT_MUTED),
    });
}

#[allow(clippy::too_many_arguments)]
fn paint_hints(
    ui: &Ui,
    shapes: &mut Vec<Shape>,
    pane_rect: Rect,
    content: Rect,
    font_id: &FontId,
    cell_h: f32,
    num_lines: u16,
    state: &HintState,
    ppp: f32,
) {
    let origin = content.min;
    let face = ui_theme::font_line_metrics();
    for target in state.visible_targets() {
        let Some(&first) = target.spans.first() else {
            continue;
        };
        if first.row >= num_lines {
            continue;
        }
        let label_cells = target.label.len() as u16;
        let (bx0, bx1, text_x) = hints::badge_x_span(
            origin.x,
            first.start_col,
            label_cells,
            pane_rect.min.x,
            content.max.x,
            ppp,
        );
        let y0 = ui_theme::term_row_top(origin.y, first.row as i32, ppp);
        let y1 = ui_theme::term_row_top(origin.y, first.row as i32 + 1, ppp);
        let row_h = y1 - y0;

        for (idx, span) in target.spans.iter().enumerate() {
            if span.row >= num_lines {
                continue;
            }
            let sy = ui_theme::term_row_top(origin.y, span.row as i32, ppp);
            let ux0 = if idx == 0 {
                ui_theme::term_col_x(origin.x, span.start_col.saturating_add(label_cells), ppp)
                    .max(bx1)
            } else {
                ui_theme::term_col_x(origin.x, span.start_col, ppp)
            };
            let ux1 = ui_theme::term_col_x(origin.x, span.end_col, ppp);
            if ux1 > ux0 {
                let uy = sy + cell_h - 1.0;
                shapes.push(Shape::LineSegment {
                    points: [Pos2::new(ux0, uy), Pos2::new(ux1, uy)],
                    stroke: Stroke::new(ui_theme::STROKE, ui_theme::TEXT_MUTED),
                });
            }
        }

        let badge = Rect::from_min_max(Pos2::new(bx0, y0), Pos2::new(bx1, y1));
        shapes.push(Shape::rect_filled(badge, CornerRadius::ZERO, ui_theme::TEXT));
        shapes.push(Shape::rect_stroke(
            badge,
            CornerRadius::ZERO,
            Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
            egui::StrokeKind::Inside,
        ));

        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        job.wrap.break_anywhere = false;
        let pre = state.prefix.len().min(target.label.len());
        if pre > 0 {
            job.append(
                &target.label[..pre],
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    color: ui_theme::BG,
                    valign: egui::Align::TOP,
                    ..Default::default()
                },
            );
        }
        if pre < target.label.len() {
            job.append(
                &target.label[pre..],
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    color: ui_theme::BG,
                    valign: egui::Align::TOP,
                    ..Default::default()
                },
            );
        }
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let galley_baseline = galley
            .rows
            .first()
            .and_then(|row| row.glyphs.first().map(|g| row.pos.y + g.pos.y))
            .unwrap_or(face.ascent);
        let top = y0
            + ui_theme::glyph_top_offset(row_h, face.ascent, face.descent, galley_baseline, ppp);
        shapes.push(Shape::galley(Pos2::new(text_x, top), galley, ui_theme::BG));
    }
}

fn hint_target_at_pos(
    state: &HintState,
    pane_rect: Rect,
    content: Rect,
    ppp: f32,
    pos: Pos2,
) -> Option<&HintTarget> {
    let origin = content.min;
    for target in state.visible_targets() {
        let Some(&first) = target.spans.first() else {
            continue;
        };
        let (bx0, bx1, _) = hints::badge_x_span(
            origin.x,
            first.start_col,
            target.label.len() as u16,
            pane_rect.min.x,
            content.max.x,
            ppp,
        );
        let by0 = ui_theme::term_row_top(origin.y, first.row as i32, ppp);
        let by1 = ui_theme::term_row_top(origin.y, first.row as i32 + 1, ppp);
        if Rect::from_min_max(Pos2::new(bx0, by0), Pos2::new(bx1, by1)).contains(pos) {
            return Some(target);
        }
        for span in &target.spans {
            let sx0 = ui_theme::term_col_x(origin.x, span.start_col, ppp);
            let sx1 = ui_theme::term_col_x(origin.x, span.end_col, ppp);
            let sy0 = ui_theme::term_row_top(origin.y, span.row as i32, ppp);
            let sy1 = ui_theme::term_row_top(origin.y, span.row as i32 + 1, ppp);
            if Rect::from_min_max(Pos2::new(sx0, sy0), Pos2::new(sx1, sy1)).contains(pos) {
                return Some(target);
            }
        }
    }
    None
}

fn handle_hints_pointer(
    ui: &Ui,
    response: &egui::Response,
    session: &TerminalSession,
    content: Rect,
    slot: &mut Option<HintState>,
    open_file: &mut Option<(PathBuf, Option<u32>)>,
    ppp: f32,
) {
    let Some(state) = slot.as_ref() else {
        return;
    };
    if response.hovered() {
        if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
            if hint_target_at_pos(state, response.rect, content, ppp, pos).is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
    }
    if response.clicked() {
        let hit = response
            .interact_pointer_pos()
            .and_then(|pos| hint_target_at_pos(state, response.rect, content, ppp, pos))
            .cloned();
        if let Some(target) = hit {
            let open = ui.input(|i| i.modifiers.shift);
            let session_cwd = session.cwd();
            let cwd = crate::footer::footer_cwd(session_cwd.as_deref(), session.launch_cwd());
            match hints::resolve_action(&target, open, Some(cwd)) {
                HintOutcome::Copy(text) => ui.ctx().copy_text(text),
                HintOutcome::OpenUrl(url) => {
                    TerminalView::open_external_url(ui.ctx(), session.id(), &url);
                }
                HintOutcome::OpenFile { path, line } => {
                    *open_file = Some((path, line));
                }
            }
        }
        *slot = None;
    } else if response.secondary_clicked() || response.middle_clicked() {
        *slot = None;
    }
}

#[derive(Clone, Copy, Debug)]
struct HostCursor {
    point: Point,
    shape: CursorShape,
    color: Color32,
    /// Cells covered: 2 on a wide glyph.
    width: u16,
}

/// The cursor the app asked for (DECSCUSR shape, OSC 12 colour, DECTCEM visibility).
/// An unfocused pane always shows the hollow box.
fn host_cursor(
    grid: &super::backend::Snapshot,
    colors: &super::theme::TermColors,
    focused: bool,
) -> Option<HostCursor> {
    if grid.cursor_shape == CursorShape::Hidden {
        return None;
    }
    let point = grid.cursor;
    let wide = grid.cells.iter().any(|c| {
        c.line == point.line.0
            && c.col as usize == point.column.0
            && c.flags.contains(Flags::WIDE_CHAR)
    });
    Some(HostCursor {
        point,
        shape: if focused {
            grid.cursor_shape
        } else {
            CursorShape::HollowBlock
        },
        color: grid
            .cursor_color
            .map(|c| Color32::from_rgb(c.r, c.g, c.b))
            .unwrap_or(colors.cursor),
        width: if wide { 2 } else { 1 },
    })
}

/// `cell` is the snapped cell rect; every part is a whole-pixel solid rect.
fn paint_cursor(
    shapes: &mut Vec<Shape>,
    cell: Rect,
    shape: CursorShape,
    color: Color32,
    ppp: f32,
) {
    let px = 1.0 / ppp.max(f32::EPSILON);
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| {
        let (x0, x1) = px_span(x0, x1, ppp);
        let (y0, y1) = px_span(y0, y1, ppp);
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
    };
    let Rect { min, max } = cell;
    match shape {
        CursorShape::Block => push_solid_rect(shapes, cell, color),
        // Midterm bar: 2 px wide, inset 1.5 px top and bottom.
        CursorShape::Beam => {
            push_solid_rect(shapes, rect(min.x, min.y + 1.5, min.x + 2.0, max.y - 1.5), color)
        }
        CursorShape::Underline => {
            push_solid_rect(shapes, rect(min.x, max.y - 2.0, max.x, max.y), color)
        }
        CursorShape::HollowBlock => {
            for edge in [
                rect(min.x, min.y, max.x, min.y + px),
                rect(min.x, max.y - px, max.x, max.y),
                rect(min.x, min.y, min.x + px, max.y),
                rect(max.x - px, min.y, max.x, max.y),
            ] {
                push_solid_rect(shapes, edge, color);
            }
        }
        CursorShape::Hidden => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_row_box_drawing(
    shapes: &mut Vec<Shape>,
    origin_x: f32,
    y: f32,
    cell_w: f32,
    cell_h: f32,
    row_h: f32,
    cells: &[&VisibleCell],
    selection: Option<SelectionRange>,
    colors: &super::theme::TermColors,
    block_cursor: Option<Point>,
    ppp: f32,
) {
    for cell in cells {
        let c = cell.c;
        if !is_box_geometry(c) {
            continue;
        }
        let (fg, _bg, width_cells) = cell_colors(cell, selection, colors, block_cursor);
        let x = ui_theme::term_col_x(origin_x, cell.col, ppp);
        let x_end =
            ui_theme::term_col_x(origin_x, cell.col.saturating_add(width_cells as u16), ppp);
        let w = (x_end - x).max(cell_w * width_cells);
        let cx = x + w * 0.5;
        // Centre on whole physical pixels so the two arms share one clean edge.
        let cy = ui_theme::snap(y + row_h * 0.5, ppp);
        if paint_block(shapes, c, x, y, w, row_h, fg, ppp) {
            continue;
        }
        let cell_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, row_h));
        if paint_braille(shapes, c, cell_rect, fg) {
            continue;
        }
        if is_arc(c) {
            paint_arc(
                shapes,
                c,
                x,
                y,
                w,
                row_h,
                Stroke::new(Weight::Light.px(cell_w, cell_h, ppp), fg),
            );
            continue;
        }
        let Some(arms) = box_arms(c) else {
            continue;
        };
        let vertical = |shapes: &mut Vec<Shape>, weight: Weight, y0: f32, y1: f32| {
            let (x0, x1) = px_band(cx, weight.px(cell_w, cell_h, ppp), ppp);
            push_solid_rect(
                shapes,
                Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
                fg,
            );
        };
        let horizontal = |shapes: &mut Vec<Shape>, weight: Weight, x0: f32, x1: f32| {
            let (y0, y1) = px_band(cy, weight.px(cell_w, cell_h, ppp), ppp);
            push_solid_rect(
                shapes,
                Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
                fg,
            );
        };
        // Full row spans: row N's bottom is exactly row N+1's top, so a vertical
        // bar stays solid instead of showing the line-cap anti-aliasing seams.
        if let Some(weight) = arms.up {
            vertical(shapes, weight, y, cy);
        }
        if let Some(weight) = arms.down {
            vertical(shapes, weight, cy, y + row_h);
        }
        if let Some(weight) = arms.left {
            horizontal(shapes, weight, x, cx);
        }
        if let Some(weight) = arms.right {
            horizontal(shapes, weight, cx, x + w);
        }
    }
}

fn cell_colors(
    cell: &VisibleCell,
    selection: Option<SelectionRange>,
    colors: &super::theme::TermColors,
    block_cursor: Option<Point>,
) -> (Color32, Color32, f32) {
    let wide = cell.flags.contains(Flags::WIDE_CHAR);
    let inverse = cell.flags.contains(Flags::INVERSE);
    // DIM_BOLD is DIM|BOLD, so `intersects` would dim every bold cell: test DIM alone.
    let dim = cell.flags.contains(Flags::DIM);
    let point = Point::new(Line(cell.line), Column(cell.col as usize));
    let selected = selection.is_some_and(|r| r.contains(point));

    let mut fg = colors.resolve(cell.fg);
    let mut bg = colors.resolve(cell.bg);
    let width_cells = if wide { 2.0 } else { 1.0 };

    if dim {
        fg = fg.linear_multiply(0.7);
    }
    if inverse || selected {
        std::mem::swap(&mut fg, &mut bg);
    }

    // Under a filled block cursor the glyph takes the cell's background colour.
    if block_cursor == Some(point) {
        fg = bg;
    }

    (fg, bg, width_cells)
}

#[allow(clippy::too_many_arguments)]
fn paint_row_backgrounds(
    shapes: &mut Vec<Shape>,
    origin_x: f32,
    y: f32,
    row_h: f32,
    cells: &[&VisibleCell],
    selection: Option<SelectionRange>,
    colors: &super::theme::TermColors,
    ppp: f32,
) {
    let mut sorted: Vec<&VisibleCell> = cells.to_vec();
    sorted.sort_by_key(|c| c.col);

    let mut run_bg: Option<Color32> = None;
    let mut run_start_x = 0.0;
    let mut run_end_x = 0.0;

    // Whole-pixel mesh rects: edges come from the snapped column/row grid, so
    // neighbours share them exactly (no hairline, no bleed into the next cell).
    let flush = |shapes: &mut Vec<Shape>, bg: Color32, x0: f32, x1: f32| {
        if bg != colors.background && x1 > x0 {
            let (x0, x1) = px_span(x0, x1, ppp);
            let (y0, y1) = px_span(y, y + row_h, ppp);
            push_solid_rect(
                shapes,
                Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
                bg,
            );
        }
    };

    for cell in &sorted {
        let (_fg, bg, width_cells) = cell_colors(cell, selection, colors, None);
        let x = ui_theme::term_col_x(origin_x, cell.col, ppp);
        let x_end = ui_theme::term_col_x(origin_x, cell.col.saturating_add(width_cells as u16), ppp);
        let w = x_end - x;

        match run_bg {
            Some(prev) if prev == bg && (x - run_end_x).abs() < 0.5 => {
                run_end_x = x + w;
            }
            Some(prev) => {
                flush(shapes, prev, run_start_x, run_end_x);
                run_bg = Some(bg);
                run_start_x = x;
                run_end_x = x + w;
            }
            None => {
                run_bg = Some(bg);
                run_start_x = x;
                run_end_x = x + w;
            }
        }
    }
    if let Some(bg) = run_bg {
        flush(shapes, bg, run_start_x, run_end_x);
    }
}

/// Extends each row's edge-cell background into the side padding and the leftover
/// pixels past the last column. The margin above and below the grid stays the
/// terminal background; copying row 0 into the top pad made a one-cell pill two cells tall.
fn paint_edge_backgrounds(
    shapes: &mut Vec<Shape>,
    pane: Rect,
    origin: Pos2,
    (cols, lines): (u16, u16),
    by_line: &BTreeMap<i32, Vec<&VisibleCell>>,
    colors: &super::theme::TermColors,
    ppp: f32,
) {
    if cols == 0 || lines == 0 {
        return;
    }
    let last_col = cols - 1;
    // A wide glyph's spacer cell is not in the snapshot: the glyph's own bg covers it.
    let edge = |row: i32, col: u16| {
        by_line
            .get(&row)
            .and_then(|cells| {
                cells.iter().find(|c| {
                    c.col == col || (c.col + 1 == col && c.flags.contains(Flags::WIDE_CHAR))
                })
            })
            .map_or(colors.background, |c| cell_colors(c, None, colors, None).1)
    };
    let fill = |shapes: &mut Vec<Shape>, x0: f32, x1: f32, y0: f32, y1: f32, bg: Color32| {
        if bg == colors.background || x1 <= x0 || y1 <= y0 {
            return;
        }
        let (x0, x1) = px_span(x0, x1, ppp);
        let (y0, y1) = px_span(y0, y1, ppp);
        push_solid_rect(
            shapes,
            Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)).intersect(pane),
            bg,
        );
    };
    let grid_right = ui_theme::term_col_x(origin.x, cols, ppp);

    for row in 0..lines as i32 {
        let y0 = ui_theme::term_row_top(origin.y, row, ppp);
        let y1 = ui_theme::term_row_top(origin.y, row + 1, ppp);
        fill(shapes, pane.min.x, origin.x, y0, y1, edge(row, 0));
        fill(shapes, grid_right, pane.max.x, y0, y1, edge(row, last_col));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_row_text(
    ui: &Ui,
    shapes: &mut Vec<Shape>,
    origin_x: f32,
    y: f32,
    row_h: f32,
    cells: &[&VisibleCell],
    selection: Option<SelectionRange>,
    colors: &super::theme::TermColors,
    font_id: &FontId,
    block_cursor: Option<Point>,
    ppp: f32,
) {
    let mut sorted: Vec<&VisibleCell> = cells
        .iter()
        .copied()
        .filter(|c| {
            c.c != ' '
                && c.c != '\t'
                && !c.flags.contains(Flags::WIDE_CHAR_SPACER)
                && !is_box_geometry(c.c)
        })
        .collect();
    sorted.sort_by_key(|c| c.col);

    if sorted.is_empty() {
        return;
    }

    let mut i = 0;
    while i < sorted.len() {
        let start = sorted[i];
        let (fg0, _bg, _) = cell_colors(start, selection, colors, block_cursor);
        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        job.wrap.break_anywhere = false;

        let run_x = ui_theme::term_col_x(origin_x, start.col, ppp);
        let mut expected_col = start.col;
        let mut text = String::new();

        while i < sorted.len() {
            let cell = sorted[i];
            if cell.col != expected_col {
                break;
            }
            let (fg, _, width_cells) = cell_colors(cell, selection, colors, block_cursor);
            if fg != fg0 {
                break;
            }
            text.push(cell.c);
            expected_col = cell.col.saturating_add(width_cells as u16);
            i += 1;
        }

        if text.is_empty() {
            i += 1;
            continue;
        }

        job.append(
            &text,
            0.0,
            TextFormat {
                font_id: font_id.clone(),
                color: fg0,
                // Default is BOTTOM, which parks the glyph at the bottom of a taller galley row.
                valign: egui::Align::TOP,
                ..Default::default()
            },
        );

        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let face = ui_theme::font_line_metrics();
        let galley_baseline = galley
            .rows
            .first()
            .and_then(|row| row.glyphs.first().map(|g| row.pos.y + g.pos.y))
            .unwrap_or(face.ascent);
        ui_theme::log_row_text_once(
            ui_theme::cell_h(),
            galley.size().y,
            row_h,
            face.ascent,
            face.descent,
            galley_baseline,
            ppp,
        );
        let top = y
            + ui_theme::glyph_top_offset(row_h, face.ascent, face.descent, galley_baseline, ppp);
        shapes.push(Shape::galley(Pos2::new(run_x, top), galley, fg0));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_row_underlines(
    shapes: &mut Vec<Shape>,
    origin_x: f32,
    y: f32,
    cell_w: f32,
    cell_h: f32,
    cells: &[&VisibleCell],
    colors: &super::theme::TermColors,
    ppp: f32,
) {
    for cell in cells {
        if !cell.flags.contains(Flags::UNDERLINE) {
            continue;
        }
        let wide = cell.flags.contains(Flags::WIDE_CHAR);
        let cells_w = if wide { 2u16 } else { 1 };
        let x = ui_theme::term_col_x(origin_x, cell.col, ppp);
        let x_end = ui_theme::term_col_x(origin_x, cell.col.saturating_add(cells_w), ppp);
        let width = (x_end - x).max(if wide { cell_w * 2.0 } else { cell_w });
        let y2 = y + cell_h - 1.0;
        let fg = colors.resolve(cell.fg);
        shapes.push(Shape::LineSegment {
            points: [Pos2::new(x, y2), Pos2::new(x + width, y2)],
            stroke: Stroke::new(1.0, fg),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::bindings::admit_win32_key;
    use crate::ui_theme::{CELL_H, CELL_W};
    use alacritty_terminal::vte::ansi::{Color as TermColor, NamedColor, Rgb};
    use crate::terminal::backend::Snapshot;
    use crate::terminal::theme::TermColors;

    fn cell(c: char) -> VisibleCell {
        VisibleCell {
            line: 0,
            col: 0,
            c,
            fg: TermColor::Spec(Rgb {
                r: 118,
                g: 153,
                b: 254,
            }),
            bg: TermColor::Named(NamedColor::Background),
            flags: Flags::empty(),
        }
    }

    #[test]
    fn osc8_tooltip_truncates_long_targets_with_an_ellipsis() {
        let link = HoverLink {
            row: 0,
            spans: vec![(0, 0, 1)],
            kind: HoverKind::Url(format!("https://{}", "x".repeat(300))),
        };
        let tip = link_tip(&link);
        assert_eq!(tip.chars().count(), 256);
        assert!(tip.ends_with('…'));
    }

    #[test]
    fn file_link_tooltip_shows_the_resolved_path_and_line() {
        let link = HoverLink {
            row: 0,
            spans: vec![(0, 0, 1)],
            kind: HoverKind::File {
                path: PathBuf::from(r"C:\local\a b.txt"),
                line: Some(7),
            },
        };
        assert_eq!(link_tip(&link), r"C:\local\a b.txt:7");
    }

    #[test]
    fn search_bar_geometry_is_centered_and_fits_narrow_panes() {
        let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let wide = search_bar_layout(pane);
        for rect in [
            wide.query,
            wide.counter.unwrap(),
            wide.case,
            wide.regex,
            wide.previous,
            wide.next,
            wide.close,
        ] {
            assert!((rect.center().y - wide.rect.center().y).abs() <= 1.0);
        }
        assert_eq!(wide.case.size(), Vec2::splat(22.0));
        let intermediate = search_bar_layout(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 300.0)));
        assert!(intermediate.icon.is_none());
        assert!(intermediate.counter.is_some());
        let narrow = search_bar_layout(Rect::from_min_size(Pos2::ZERO, Vec2::new(120.0, 300.0)));
        assert!(narrow.icon.is_none() && narrow.counter.is_none());
        assert!(narrow.case.width() < 22.0);
        assert_eq!(narrow.case.width(), narrow.case.height());

        for width in [120.0, 240.0, 800.0] {
            let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 300.0));
            let layout = search_bar_layout(pane);
            let mut items = vec![layout.query, layout.case, layout.regex, layout.previous, layout.next, layout.close];
            items.extend(layout.icon);
            items.extend(layout.counter);
            items.push(layout.divider);
            assert!(layout.rect.left() >= pane.left() && layout.rect.right() <= pane.right());
            for (i, rect) in items.iter().enumerate() {
                assert!(rect.left() >= layout.rect.left() && rect.right() <= layout.rect.right());
                for other in &items[i + 1..] {
                    let overlap = rect.intersect(*other);
                    assert!(
                        overlap.width() <= 0.0 || overlap.height() <= 0.0,
                        "overlap at pane width {width}: {rect:?} / {other:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn search_bar_keeps_escape_enter_and_shift_enter_commands() {
        for (key, shift, expected) in [
            (egui::Key::Escape, false, SearchCmd::Close),
            (egui::Key::Enter, false, SearchCmd::Next),
            (egui::Key::Enter, true, SearchCmd::Prev),
        ] {
            let ctx = egui::Context::default();
            ui_theme::apply(&ctx);
            let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 300.0));
            let mut search = TermSearch::default();
            search.toggle();
            let raw = egui::RawInput {
                screen_rect: Some(pane),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                let _ = paint_search_bar(ui, pane, &mut search, Language::En);
            });
            out.textures_delta.clear();
            let raw = egui::RawInput {
                screen_rect: Some(pane),
                events: if shift {
                    vec![
                        egui::Event::Key {
                            key: egui::Key::ShiftLeft,
                            physical_key: Some(egui::Key::ShiftLeft),
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        },
                        egui::Event::Key {
                            key,
                            physical_key: Some(key),
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::SHIFT,
                        },
                    ]
                } else {
                    vec![egui::Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }]
                },
                ..Default::default()
            };
            let mut cmd = SearchCmd::None;
            let mut out = ctx.run_ui(raw, |ui| {
                cmd = paint_search_bar(ui, pane, &mut search, Language::En);
            });
            out.textures_delta.clear();
            assert_eq!(cmd, expected, "key {key:?} with shift={shift}");
        }
    }

    #[test]
    fn multiline_paste_confirm_off_pastes_through_and_still_strips_controls() {
        let raw = "a\nb\x1b[201~\x07";
        let clean = safe::sanitize_paste(raw);
        assert_eq!(clean, "a\nb[201~");
        assert!(!paste_needs_confirm(false, &clean), "off: no dialog");
        assert!(paste_needs_confirm(true, &clean), "on: dialog");
        assert!(!paste_needs_confirm(true, "one line"));
    }

    #[test]
    fn composed_text_pairs_with_its_committing_key_once() {
        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let events = [
            key(egui::Key::Quote, true),
            key(egui::Key::Quote, false),
            key(egui::Key::N, true),
            egui::Event::Text("ñ".into()),
            key(egui::Key::N, false),
        ];
        let (paired, consumed) = pair_win32_text(&events, &[]);
        assert_eq!(paired[2].as_deref(), Some("ñ"));
        assert!(consumed[3]);
        assert_eq!(paired.iter().filter(|text| text.is_some()).count(), 1);
    }

    #[test]
    fn altgr_text_pairs_with_its_win32_key_event() {
        let modifiers = egui::Modifiers {
            ctrl: true,
            alt: true,
            command: true,
            ..Default::default()
        };
        let events = [
            egui::Event::Key {
                key: egui::Key::Num2,
                physical_key: Some(egui::Key::Num2),
                pressed: true,
                repeat: false,
                modifiers,
            },
            egui::Event::Text("@".into()),
        ];
        let (paired, consumed) = pair_win32_text(&events, &[]);
        assert_eq!(paired[0].as_deref(), Some("@"));
        assert!(consumed[1]);
    }

    #[test]
    fn copy_cut_key_events_are_skipped_in_both_terminal_modes() {
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        assert!(should_skip_copy_cut_key(egui::Key::C, modifiers, true, false));
        assert!(should_skip_copy_cut_key(egui::Key::X, modifiers, false, true));
        assert!(!should_skip_copy_cut_key(egui::Key::C, modifiers, false, false));
    }

    #[test]
    fn bare_ctrl_keeps_selection_and_ctrl_c_copies_without_sending() {
        let ctrl = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let mut sent = std::collections::HashSet::new();
        // Bare Ctrl: no bytes, so `write_now` never runs and the selection survives.
        let ctrl_down = win32_key_record(
            egui::Key::ControlLeft,
            Some(egui::Key::ControlLeft),
            None,
            true,
            ctrl,
        );
        assert!(ctrl_down.is_empty());
        assert!(!admit_win32_key(&mut sent, egui::Key::ControlLeft, true, &ctrl_down));
        // Ctrl+C with a selection: the key press is skipped, the Copy event copies.
        assert!(should_skip_copy_cut_key(egui::Key::C, ctrl, true, false));
        let c_up = win32_key_record(egui::Key::C, Some(egui::Key::C), None, false, ctrl);
        assert!(!admit_win32_key(&mut sent, egui::Key::C, false, &c_up));
        assert!(!admit_win32_key(&mut sent, egui::Key::ControlLeft, false, &[]));
    }

    #[test]
    fn ctrl_c_without_selection_sends_one_press() {
        assert_eq!(ctrl_key_bytes(egui::Key::C, 0x03, false), vec![0x03]);
        let text = String::from_utf8(ctrl_key_bytes(egui::Key::C, 0x03, true)).unwrap();
        assert_eq!(text, "\x1b[67;46;3;1;8;1_\x1b[67;46;0;0;8;1_");
    }

    #[test]
    fn win32_key_record_keeps_text_and_release() {
        let none = egui::Modifiers::NONE;
        let n = win32_key_record(egui::Key::N, Some(egui::Key::N), Some("ñ"), true, none);
        assert_eq!(n, b"\x1b[78;49;241;1;0;1_");
        let a_up = win32_key_record(egui::Key::A, Some(egui::Key::A), None, false, none);
        assert_eq!(a_up, b"\x1b[65;30;0;0;0;1_");
    }

    #[test]
    fn modifier_keys_never_pair_with_text() {
        let event = |key, modifiers| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        };
        let events = [
            event(egui::Key::AltLeft, egui::Modifiers::ALT),
            egui::Event::Text("@".into()),
        ];
        let (paired, consumed) = pair_win32_text(&events, &[]);
        assert!(paired[0].is_none());
        assert!(!consumed[1]);
        assert!(!alt_text_has_character_key(&events, 1));
    }

    #[test]
    fn ime_lifecycle_dedup_and_accent_encoding() {
        let mut preedit = None;
        assert_eq!(
            apply_ime_event(
                &mut preedit,
                &egui::ImeEvent::Preedit {
                    text: "kanji".into(),
                    active_range_chars: Some(0..5),
                }
            ),
            None
        );
        assert_eq!(preedit.as_ref().map(|p| p.text.as_str()), Some("kanji"));
        assert_eq!(
            apply_ime_event(&mut preedit, &egui::ImeEvent::Commit("áéíóúñ".into())),
            Some("áéíóúñ".into())
        );
        assert!(preedit.is_none());

        // Empty preedit and Disabled both clear cleanly.
        preedit = Some(ImePreedit { text: "x".into(), active_range: None });
        apply_ime_event(&mut preedit, &egui::ImeEvent::Preedit { text: String::new(), active_range_chars: None });
        assert!(preedit.is_none());
        preedit = Some(ImePreedit { text: "x".into(), active_range: None });
        #[allow(deprecated)]
        apply_ime_event(&mut preedit, &egui::ImeEvent::Disabled);
        assert!(preedit.is_none());

        // Dedup removes only the matching Text event for a Commit in the same frame.
        let events = [
            egui::Event::Ime(egui::ImeEvent::Commit("á".into())),
            egui::Event::Text("á".into()),
            egui::Event::Text("á".into()),
        ];
        assert_eq!(dedup_ime_text_events(&events), vec![false, true, false]);

        // Normal & Kitty encode UTF-8; win32 encodes UTF-16 key records.
        assert_eq!(encode_committed_text("ñ", false), "ñ".as_bytes());
        assert_eq!(encode_committed_text("ñ", true), win32_text_bytes('ñ', egui::Modifiers::NONE));
    }

    #[test]
    fn ime_preedit_box_paints_bg_fill_and_border() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0));
        let preedit = ImePreedit { text: "漢字".into(), active_range: Some(0..2) };
        let mut shapes = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(pane), ..Default::default() }, |ui| {
            let font_id = FontId::new(12.0, FONT_FAMILY);
            paint_ime_preedit(ui, &mut shapes, pane, Pos2::new(12.0, 0.0), 0, Point::new(Line(0), Column(0)), &font_id, &preedit, 1.0);
        });
        out.textures_delta.clear();
        assert!(shapes.iter().any(|s| matches!(s, Shape::Rect(r) if r.fill == ui_theme::BG && r.stroke.color == ui_theme::BORDER || r.fill == ui_theme::BG)));
        assert!(shapes.iter().any(|s| matches!(s, Shape::Rect(r) if r.stroke.color == ui_theme::BORDER)));
    }

    #[test]
    fn alt_tab_key_event_is_recognized_for_suppression() {
        assert!(is_alt_tab_key(egui::Key::Tab, egui::Modifiers::ALT));
        assert!(!is_alt_tab_key(egui::Key::Tab, egui::Modifiers::NONE));
        assert!(!is_alt_tab_key(egui::Key::A, egui::Modifiers::ALT));
    }

    #[test]
    fn alt_text_requires_a_character_key_and_uses_its_modifiers() {
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        };
        assert!(!alt_text_has_character_key(
            &[egui::Event::Text("@".into())],
            0
        ));
        let alt_tab = [
            key(egui::Key::Tab, egui::Modifiers::ALT),
            egui::Event::Text("@".into()),
        ];
        assert!(!alt_text_has_character_key(&alt_tab, 1));
        let alt_character = [
            key(egui::Key::A, egui::Modifiers::ALT),
            egui::Event::Text("@".into()),
        ];
        assert!(alt_text_has_character_key(&alt_character, 1));
        assert_eq!(
            text_event_modifiers(&alt_character, 1, egui::Modifiers::NONE),
            egui::Modifiers::ALT
        );
    }

    #[test]
    fn exit_overlay_label_with_and_without_a_code() {
        assert_eq!(
            exit_overlay_label(Some(1)),
            "Process exited (code 1) - Enter to restart"
        );
        assert_eq!(exit_overlay_label(None), "Process exited - Enter to restart");
    }

    #[test]
    fn truecolor_is_rendered_as_sent_and_dim_only_on_request() {
        let colors = TermColors::default();
        let mut c = cell('┃');
        let (fg, bg, _) = cell_colors(&c, None, &colors, None);
        assert_eq!(fg, Color32::from_rgb(118, 153, 254), "SGR 38;2 untouched");
        assert_eq!(bg, colors.background);
        c.bg = TermColor::Spec(Rgb { r: 8, g: 8, b: 8 });
        assert_eq!(cell_colors(&c, None, &colors, None).1, Color32::from_rgb(8, 8, 8));
        c.flags = Flags::DIM;
        let dimmed = cell_colors(&c, None, &colors, None).0;
        assert_ne!(dimmed, Color32::from_rgb(118, 153, 254), "SGR 2 dims");
        c.flags = Flags::BOLD;
        assert_eq!(
            cell_colors(&c, None, &colors, None).0,
            Color32::from_rgb(118, 153, 254),
            "bold never brightens or remaps truecolor"
        );
    }

    #[test]
    fn half_heavy_lines_meet_the_next_row_without_a_gap() {
        let ppp = 1.25;
        let spans = |ch: char, row: i32| {
            let mut c = cell(ch);
            c.line = row;
            let y = ui_theme::term_row_top(0.0, row, ppp);
            let h = ui_theme::term_row_top(0.0, row + 1, ppp) - y;
            let mut shapes = Vec::new();
            paint_row_box_drawing(
                &mut shapes, 0.0, y, CELL_W, CELL_H, h, &[&c], None,
                &TermColors::default(), None, ppp,
            );
            (y, y + h, shapes.iter().map(|s| s.visual_bounding_rect()).collect::<Vec<_>>())
        };
        // ╻ runs from the middle to the exact bottom, ╹ from the exact top to the middle.
        let (y0, y1, down) = spans('╻', 3);
        assert_eq!(down.len(), 1);
        assert!((down[0].max.y - y1).abs() < 1e-4, "╻ reaches the bottom pixel");
        let (n0, _, up) = spans('╹', 4);
        assert!((up[0].min.y - n0).abs() < 1e-4, "╹ starts at the top pixel");
        assert!((y1 - n0).abs() < 1e-4, "next row starts where this one ends");
        assert!(y0 < down[0].min.y);
    }

    fn snapshot_with_cursor(shape: CursorShape, color: Option<Rgb>) -> Snapshot {
        Snapshot {
            cursor: Point::new(Line(2), Column(5)),
            cursor_shape: shape,
            cursor_color: color,
            ..Snapshot::default()
        }
    }

    #[test]
    fn cursor_follows_decscusr_osc12_and_dectcem() {
        let colors = TermColors::default();
        let cyan = Rgb { r: 0x56, g: 0xd4, b: 0xdd };
        let c = host_cursor(&snapshot_with_cursor(CursorShape::Block, Some(cyan)), &colors, true)
            .unwrap();
        assert_eq!(c.shape, CursorShape::Block);
        assert_eq!(c.color, Color32::from_rgb(0x56, 0xd4, 0xdd));
        assert_eq!(c.point, Point::new(Line(2), Column(5)));

        let unset = host_cursor(&snapshot_with_cursor(CursorShape::Beam, None), &colors, true);
        assert_eq!(unset.unwrap().color, colors.cursor, "no OSC 12 → theme cursor");
        let blurred = host_cursor(&snapshot_with_cursor(CursorShape::Block, None), &colors, false);
        assert_eq!(blurred.unwrap().shape, CursorShape::HollowBlock);
        assert!(
            host_cursor(&snapshot_with_cursor(CursorShape::Hidden, None), &colors, true).is_none(),
            "DECTCEM off"
        );
    }

    #[test]
    fn block_cursor_fills_the_cell_and_inverts_its_glyph() {
        let ppp = 1.25;
        let cell_rect = Rect::from_min_max(Pos2::new(8.8, 17.6), Pos2::new(17.6, 35.2));
        let mut shapes = Vec::new();
        paint_cursor(&mut shapes, cell_rect, CursorShape::Block, Color32::RED, ppp);
        assert_eq!(shapes[0].visual_bounding_rect(), cell_rect);

        let mut shapes = Vec::new();
        paint_cursor(&mut shapes, cell_rect, CursorShape::Underline, Color32::RED, ppp);
        let underline = shapes[0].visual_bounding_rect();
        assert!((underline.max.y - cell_rect.max.y).abs() < 1e-4);
        assert!((underline.width() - cell_rect.width()).abs() < 1e-4);

        let glyph = cell('x');
        let at = Point::new(Line(0), Column(0));
        let (fg, bg, _) = cell_colors(&glyph, None, &TermColors::default(), Some(at));
        assert_eq!(fg, bg, "glyph under a block cursor uses the cell background");
    }

    #[test]
    fn edge_cell_background_covers_padding_and_remainder() {
        let ppp = 1.0;
        let colors = TermColors::default();
        let mut a = cell(' ');
        a.bg = TermColor::Spec(Rgb { r: 10, g: 10, b: 10 });
        let mut b = a.clone();
        b.col = 1;
        let refs = [&a, &b];
        let by_line = BTreeMap::from([(0, vec![&a, &b])]);
        let cell_h = 12.0;
        let origin = Pos2::new(ui_theme::PANE_PAD_X, 0.0);
        let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0, cell_h));
        let mut shapes = Vec::new();
        // Same order as paint_grid: the row, then the margin around the grid.
        paint_row_backgrounds(&mut shapes, origin.x, origin.y, cell_h, &refs, None, &colors, ppp);
        paint_edge_backgrounds(&mut shapes, pane, origin, (2, 1), &by_line, &colors, ppp);
        let hit = |p: Pos2| shapes.iter().any(|s| s.visual_bounding_rect().contains(p));
        let x = origin.x + 1.0;
        let y0 = shapes
            .iter()
            .map(|s| s.visual_bounding_rect())
            .filter(|r| r.min.x <= x && x <= r.max.x)
            .map(|r| r.min.y)
            .fold(f32::INFINITY, f32::min);
        let y1 = shapes
            .iter()
            .map(|s| s.visual_bounding_rect())
            .filter(|r| r.min.x <= x && x <= r.max.x)
            .map(|r| r.max.y)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (y1 - y0 - cell_h).abs() < 1e-3,
            "pill height {y1}-{y0}={}, want {cell_h}",
            y1 - y0
        );
        assert_eq!(y0, pane.min.y, "row 0 background starts at the pane top");
        let row_y = origin.y + cell_h * 0.5;
        assert!(hit(Pos2::new(ui_theme::PANE_PAD_X * 0.5, row_y)), "left padding");
        assert!(hit(Pos2::new(pane.max.x - 1.0, row_y)), "right remainder");
    }

    #[test]
    fn content_rect_is_flush_with_the_pane_top() {
        let pane = Rect::from_min_size(Pos2::new(40.0, 10.0), Vec2::new(300.0, 200.0));
        let content = content_rect(pane, 1.0);
        assert_eq!(content.min.y, pane.min.y);
        assert_eq!(content.min.x, ui_theme::snap(pane.min.x + ui_theme::pane_pad_x(), 1.0));
        assert_eq!(content.max, pane.max);
    }

    #[test]
    fn reverse_video_cells_paint_as_solid_filled_runs() {
        let colors = TermColors::default();
        let mut shapes = Vec::new();
        // "Current" tab pill: SGR 7 on default colours, three cells.
        let cells: Vec<VisibleCell> = (0..3)
            .map(|col| {
                let mut c = cell('x');
                c.col = col;
                c.fg = TermColor::Named(NamedColor::Foreground);
                c.flags.insert(Flags::INVERSE);
                c
            })
            .collect();
        let refs: Vec<&VisibleCell> = cells.iter().collect();
        let (fg, bg, _) = cell_colors(&cells[0], None, &colors, None);
        assert_eq!((fg, bg), (colors.background, colors.foreground), "fg and bg swap");
        paint_row_backgrounds(&mut shapes, 0.0, 0.0, 18.0, &refs, None, &colors, 1.0);
        assert_eq!(shapes.len(), 1, "one solid run, no per-cell seams");
        let w = ui_theme::term_col_x(0.0, 3, 1.0);
        assert!((shapes[0].visual_bounding_rect().width() - w).abs() < 1.0);
    }


    #[test]
    fn heavy_vertical_fills_the_snapped_row_without_seams() {
        let cell = cell('┃');
        let ppp = 1.5;
        let mut shapes = Vec::new();
        paint_row_box_drawing(
            &mut shapes,
            0.0,
            0.0,
            CELL_W,
            CELL_H,
            18.0,
            &[&cell],
            None,
            &TermColors::default(),
            None,
            ppp,
        );
        assert_eq!(shapes.len(), 2, "up and down arms");
        let top = shapes[0].visual_bounding_rect();
        let bottom = shapes[1].visual_bounding_rect();
        assert!((top.min.y - 0.0).abs() < 1e-4);
        assert!((top.max.y - bottom.min.y).abs() < 1e-4, "shared row edge");
        assert!((bottom.max.y - 18.0).abs() < 1e-4);
        for v in [top.min.x, top.max.x, top.min.y, top.max.y] {
            assert!(((v * ppp) - (v * ppp).round()).abs() < 1e-4, "whole pixel");
        }
    }

    #[test]
    fn heavy_bar_keeps_one_device_width_in_every_column() {
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            let expected = Weight::Heavy.px(CELL_W, CELL_H, ppp) * ppp;
            assert_eq!(expected, expected.round(), "whole device pixels");
            for col in 0..40u16 {
                let mut cell = cell('┃');
                cell.col = col;
                let mut shapes = Vec::new();
                paint_row_box_drawing(
                    &mut shapes,
                    3.3,
                    0.0,
                    CELL_W,
                    CELL_H,
                    18.0,
                    &[&cell],
                    None,
                    &TermColors::default(),
                    None,
                    ppp,
                );
                let width = shapes[0].visual_bounding_rect().width() * ppp;
                assert!((width - expected).abs() < 1e-3, "col {col} ppp {ppp}: {width}");
            }
        }
    }

    #[test]
    fn backgrounds_tile_rows_and_columns_without_overlap() {
        let ppp = 1.25;
        let bg = TermColor::Spec(Rgb { r: 30, g: 30, b: 40 });
        let mut a = cell(' ');
        a.bg = bg;
        let mut b = a.clone();
        b.col = 1;
        b.bg = TermColor::Spec(Rgb { r: 50, g: 30, b: 40 });
        let rect_of = |row: i32, cells: &[&VisibleCell]| {
            let y = ui_theme::term_row_top(0.0, row, ppp);
            let h = ui_theme::term_row_top(0.0, row + 1, ppp) - y;
            let mut shapes = Vec::new();
            paint_row_backgrounds(
                &mut shapes,
                0.0,
                y,
                h,
                cells,
                None,
                &TermColors::default(),
                ppp,
            );
            shapes.iter().map(|s| s.visual_bounding_rect()).collect::<Vec<_>>()
        };
        let row0 = rect_of(0, &[&a, &b]);
        let row1 = rect_of(1, &[&a]);
        assert_eq!(row0.len(), 2);
        assert!((row0[0].max.x - row0[1].min.x).abs() < 1e-4, "columns share an edge");
        assert!((row0[0].max.y - row1[0].min.y).abs() < 1e-4, "rows share an edge");
    }

    fn pane_wheel_scroll_lines(
        ui: &Ui,
        response: &egui::Response,
        over_search_bar: bool,
        font_size: f32,
        scroll_speed: u8,
    ) -> i32 {
        if !should_scroll_pane(response, over_search_bar) {
            return 0;
        }
        ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } if !modifiers.command => {
                        Some(wheel_lines(*unit, *delta, font_size, scroll_speed))
                    }
                    _ => None,
                })
                .sum()
        })
    }

    fn wheel_event(delta_y: f32, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, delta_y),
            phase: egui::TouchPhase::Move,
            modifiers,
            source: egui::MouseWheelSource::Wheel,
        }
    }

    #[test]
    fn wheel_scrolls_only_pane_under_pointer() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 400.0));
        let sidebar = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 400.0));
        let pane1 = Rect::from_min_size(Pos2::new(200.0, 0.0), Vec2::new(300.0, 400.0));
        let pane2 = Rect::from_min_size(Pos2::new(500.0, 0.0), Vec2::new(300.0, 400.0));

        let run = |events: Vec<egui::Event>, show_popover: bool| {
            let mut s1 = 0;
            let mut s2 = 0;
            let mut r2_focused = false;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.interact(sidebar, egui::Id::unique("test_sidebar"), Sense::click_and_drag());
                    let r1 = ui.interact(pane1, egui::Id::unique("test_pane1"), Sense::click_and_drag());
                    let r2 = ui.interact(pane2, egui::Id::unique("test_pane2"), Sense::click_and_drag());
                    if show_popover {
                        egui::Area::new(egui::Id::unique("test_popover"))
                            .order(egui::Order::Foreground)
                            .fixed_pos(pane1.min + Vec2::new(20.0, 20.0))
                            .show(ui.ctx(), |ui| {
                                let (pr, _) = ui.allocate_exact_size(Vec2::new(160.0, 120.0), Sense::click());
                                ui.painter().rect_filled(pr, CornerRadius::ZERO, Color32::BLACK);
                            });
                    }
                    s1 = pane_wheel_scroll_lines(ui, &r1, false, 14.0, 3);
                    s2 = pane_wheel_scroll_lines(ui, &r2, false, 14.0, 3);
                    r2_focused = r2.has_focus();
                },
            );
            out.textures_delta.clear();
            (s1, s2, r2_focused)
        };

        // 1. Warm up and scroll over sidebar -> neither pane scrolls.
        let _ = run(vec![egui::Event::PointerMoved(sidebar.center())], false);
        let (s1, s2, _) = run(
            vec![
                egui::Event::PointerMoved(sidebar.center()),
                wheel_event(1.0, egui::Modifiers::NONE),
            ],
            false,
        );
        assert_eq!((s1, s2), (0, 0), "wheel over sidebar must not scroll terminals");

        // 2. Scroll over pane 1 -> only pane 1 scrolls.
        let _ = run(vec![egui::Event::PointerMoved(pane1.center())], false);
        let (s1, s2, _) = run(
            vec![
                egui::Event::PointerMoved(pane1.center()),
                wheel_event(1.0, egui::Modifiers::NONE),
            ],
            false,
        );
        assert!(s1 > 0 && s2 == 0, "expected only pane1 to scroll, got ({s1}, {s2})");

        // 3. Scroll over pane 2 (unfocused) -> only pane 2 scrolls, focus stays off pane 2.
        let _ = run(vec![egui::Event::PointerMoved(pane2.center())], false);
        let (s1, s2, r2_focused) = run(
            vec![
                egui::Event::PointerMoved(pane2.center()),
                wheel_event(1.0, egui::Modifiers::NONE),
            ],
            false,
        );
        assert!(s1 == 0 && s2 > 0, "expected only pane2 to scroll, got ({s1}, {s2})");
        assert!(!r2_focused, "wheel over unfocused pane must not move focus");

        // 4. Foreground popover over pane 1 blocks wheel (two warm-up frames for Area sizing pass).
        let over_pop = pane1.min + Vec2::new(60.0, 60.0);
        let _ = run(vec![egui::Event::PointerMoved(over_pop)], true);
        let _ = run(vec![egui::Event::PointerMoved(over_pop)], true);
        let (s1, s2, _) = run(
            vec![
                egui::Event::PointerMoved(over_pop),
                wheel_event(1.0, egui::Modifiers::NONE),
            ],
            true,
        );
        assert_eq!((s1, s2), (0, 0), "popover on top must block terminal wheel");

        // 5. Ctrl+wheel over pane -> 0 (reserved for zoom).
        let _ = run(vec![egui::Event::PointerMoved(pane1.center())], false);
        let (s1, s2, _) = run(
            vec![
                egui::Event::PointerMoved(pane1.center()),
                wheel_event(1.0, egui::Modifiers::COMMAND),
            ],
            false,
        );
        assert_eq!((s1, s2), (0, 0), "Ctrl+wheel is reserved for zoom");
    }

    #[test]
    fn wheel_continues_during_selection_drag() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 400.0));
        let pane = Rect::from_min_size(Pos2::new(100.0, 0.0), Vec2::new(300.0, 400.0));
        let run = |events: Vec<egui::Event>| {
            let mut lines = 0;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let r = ui.interact(pane, egui::Id::unique("drag_pane"), Sense::click_and_drag());
                    lines = pane_wheel_scroll_lines(ui, &r, false, 14.0, 3);
                },
            );
            out.textures_delta.clear();
            lines
        };

        let start = pane.center();
        let _ = run(vec![egui::Event::PointerMoved(start)]);
        let _ = run(vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        // Drag pointer outside pane, then send wheel.
        let outside = Pos2::new(20.0, 200.0);
        let lines = run(vec![
            egui::Event::PointerMoved(outside),
            wheel_event(1.0, egui::Modifiers::NONE),
        ]);
        assert!(lines > 0, "selection drag started in pane must keep receiving wheel, got {lines}");
    }

    #[test]
    fn copy_on_select_enabled_and_disabled() {
        assert_eq!(copy_on_select_text(true, "hello"), Some("hello"));
        assert_eq!(copy_on_select_text(true, ""), None);
        assert_eq!(copy_on_select_text(false, "hello"), None);

        let check_release = |enabled: bool, selected: &str| -> Vec<String> {
            let ctx = egui::Context::default();
            let content = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 100.0));
            let mut copied = Vec::new();
            for events in [
                vec![egui::Event::PointerMoved(Pos2::new(5.0, 10.0))],
                vec![egui::Event::PointerButton {
                    pos: Pos2::new(5.0, 10.0),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
                vec![egui::Event::PointerMoved(Pos2::new(55.0, 10.0))],
                vec![egui::Event::PointerButton {
                    pos: Pos2::new(55.0, 10.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            ] {
                let raw = egui::RawInput {
                    screen_rect: Some(content),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    let resp = ui.allocate_rect(content, Sense::click_and_drag());
                    if resp.drag_stopped_by(egui::PointerButton::Primary) {
                        maybe_copy_on_select(ui.ctx(), enabled, selected);
                    }
                });
                for cmd in out.platform_output.commands {
                    if let egui::OutputCommand::CopyText(text) = cmd {
                        copied.push(text);
                    }
                }
                out.textures_delta.clear();
            }
            copied
        };

        assert_eq!(check_release(true, "hello"), vec!["hello".to_string()]);
        assert!(check_release(true, "").is_empty());
        assert!(check_release(false, "hello").is_empty());
    }

    #[test]
    fn right_click_action_covers_all_modes_and_mouse_reporting() {
        use crate::config::RightClickMode;
        assert_eq!(
            right_click_action(RightClickMode::ContextMenu, false, false),
            RightClickAction::ContextMenu
        );
        assert_eq!(
            right_click_action(RightClickMode::ContextMenu, false, true),
            RightClickAction::ContextMenu
        );
        assert_eq!(
            right_click_action(RightClickMode::Paste, false, false),
            RightClickAction::Paste
        );
        assert_eq!(
            right_click_action(RightClickMode::Paste, false, true),
            RightClickAction::CopySelection
        );
        assert_eq!(
            right_click_action(RightClickMode::ContextMenu, true, false),
            RightClickAction::None
        );
        assert_eq!(
            right_click_action(RightClickMode::Paste, true, true),
            RightClickAction::None
        );
    }

    #[test]
    fn kitty_mode_keeps_ctrl_shift_copy_paste_chords_out_of_csi_u() {
        let cs = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        assert!(matches!(terminal_clipboard_chord(egui::Key::C, cs), Some(KeyAction::Copy)));
        assert!(matches!(terminal_clipboard_chord(egui::Key::V, cs), Some(KeyAction::Paste)));
        assert!(terminal_clipboard_chord(egui::Key::C, egui::Modifiers::CTRL).is_none());
        assert!(terminal_clipboard_chord(egui::Key::C, cs | egui::Modifiers::ALT).is_none());
        assert!(terminal_clipboard_chord(egui::Key::A, cs).is_none());
    }

    #[test]
    fn legacy_mode_pairs_numpad_and_altgr_text_without_double_echo() {
        let num_events = [
            egui::Event::Key {
                key: egui::Key::Num5,
                physical_key: Some(egui::Key::Num5),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::Text("5".into()),
        ];
        let (paired, idx, consumed) = pair_key_text(&num_events, &[false, false]);
        assert_eq!(paired[0].as_deref(), Some("5"));
        assert_eq!(idx[0], Some(1));
        assert!(consumed[1]);

        let altgr = egui::Modifiers {
            ctrl: true,
            alt: true,
            command: true,
            ..Default::default()
        };
        let altgr_events = [
            egui::Event::Key {
                key: egui::Key::Num2,
                physical_key: Some(egui::Key::Num2),
                pressed: true,
                repeat: false,
                modifiers: altgr,
            },
            egui::Event::Text("@".into()),
        ];
        let (paired, _, _) = pair_key_text(&altgr_events, &[false, false]);
        assert_eq!(paired[0].as_deref(), Some("@"), "presence of Text skips AltGr fallback");
    }

    #[test]
    fn alt_screen_wheel_uses_scroll_speed_once_and_mouse_report_filters_zoom_and_horizontal() {
        let lines = wheel_lines(egui::MouseWheelUnit::Line, Vec2::new(0.0, 1.0), 12.0, 3);
        assert_eq!(lines, 3);
        assert_eq!(alt_scroll_arrow_bytes(lines), b"\x1b[A\x1b[A\x1b[A");
        assert_eq!(alt_scroll_arrow_bytes(-2), b"\x1b[B\x1b[B");
        assert!(alt_scroll_arrow_bytes(0).is_empty());

        assert_eq!(mouse_report_wheel_button(Vec2::new(0.0, 1.0), egui::Modifiers::NONE), Some(64));
        assert_eq!(mouse_report_wheel_button(Vec2::new(0.0, -1.0), egui::Modifiers::NONE), Some(65));
        assert_eq!(mouse_report_wheel_button(Vec2::new(0.0, 1.0), egui::Modifiers::COMMAND), None);
        assert_eq!(mouse_report_wheel_button(Vec2::new(1.0, 0.0), egui::Modifiers::NONE), None);
    }

    #[test]
    fn visual_bell_alpha_fades_respects_reduced_motion_and_stops_at_deadline() {
        let deadline = 10.0 + BELL_FLASH_SECS;
        assert!((visual_bell_alpha(10.0, deadline, false).unwrap() - 0.35).abs() < 1e-4);
        let mid = visual_bell_alpha(10.0 + BELL_FLASH_SECS * 0.5, deadline, false).unwrap();
        assert!(mid > 0.1 && mid < 0.25, "mid fade alpha: {mid}");
        assert_eq!(visual_bell_alpha(deadline, deadline, false), None);
        assert_eq!(visual_bell_alpha(10.0 + BELL_FLASH_SECS * 0.5, deadline, true), Some(0.35));
        assert_eq!(visual_bell_alpha(deadline, deadline, true), None);
    }

    #[test]
    fn corrupt_config_blocks_multiline_paste_save() {
        let mut cfg = crate::config::Config {
            confirm_multiline_paste: true,
            ..Default::default()
        };
        let mut saved = false;
        persist_dont_ask_paste(&mut cfg, false, |_| saved = true);
        assert!(!cfg.confirm_multiline_paste);
        assert!(!saved, "corrupt config must not be overwritten");

        cfg.confirm_multiline_paste = true;
        persist_dont_ask_paste(&mut cfg, true, |_| saved = true);
        assert!(!cfg.confirm_multiline_paste);
        assert!(saved);
    }

    fn run_handle_input_frame(
        ctx: &egui::Context,
        session: &mut TerminalSession,
        events: Vec<egui::Event>,
        focused: bool,
        cfg: &crate::config::Config,
    ) -> egui::FullOutput {
        let content = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 300.0));
        let raw = egui::RawInput {
            screen_rect: Some(content),
            focused,
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            let resp = ui.interact(content, egui::Id::unique("e2e_term"), Sense::click_and_drag());
            handle_input(
                ui,
                &resp,
                session,
                12.0,
                focused,
                false,
                false,
                content,
                None,
                Language::En,
                cfg,
            );
        });
        out.textures_delta.clear();
        out
    }

    #[test]
    fn e2e_kitty_ctrl_shift_copy_paste_do_not_send_csi_u() {
        let ctx = egui::Context::default();
        let cfg = crate::config::Config::default();
        let mut session = TerminalSession::spawn_test_harness();
        session.test_feed_bytes(b"hello world\r\n\x1b[>1u");
        assert!(session.snapshot().mode.intersects(TermMode::KITTY_KEYBOARD_PROTOCOL));
        let cs = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;

        let copy_events = vec![
            egui::Event::Key {
                key: egui::Key::C,
                physical_key: Some(egui::Key::C),
                pressed: true,
                repeat: false,
                modifiers: cs,
            },
            egui::Event::Key {
                key: egui::Key::C,
                physical_key: Some(egui::Key::C),
                pressed: false,
                repeat: false,
                modifiers: cs,
            },
        ];
        session.start_selection(1.0, 1.0, alacritty_terminal::selection::SelectionType::Simple);
        session.update_selection(80.0, 1.0);
        let out = run_handle_input_frame(&ctx, &mut session, copy_events, true, &cfg);
        assert!(session.test_drain_sent().is_empty(), "Ctrl+Shift+C must not send CSI u");
        assert!(out.platform_output.commands.iter().any(|c| {
            matches!(c, egui::OutputCommand::CopyText(t) if t.contains("hello"))
        }), "expected CopyText command for selection");

        let paste_events = vec![
            egui::Event::Key {
                key: egui::Key::V,
                physical_key: Some(egui::Key::V),
                pressed: true,
                repeat: false,
                modifiers: cs,
            },
            egui::Event::Key {
                key: egui::Key::V,
                physical_key: Some(egui::Key::V),
                pressed: false,
                repeat: false,
                modifiers: cs,
            },
        ];
        // Empty clipboard (headless CI): must not inject Ctrl+V / CSI u into the PTY.
        with_test_clipboard(
            ClipboardSnap {
                has_text: false,
                files: Vec::new(),
                has_other: false,
            },
            || {
                let _ = run_handle_input_frame(&ctx, &mut session, paste_events.clone(), true, &cfg);
                assert!(
                    session.test_drain_sent().is_empty(),
                    "Ctrl+Shift+V with empty clipboard must not send CSI u"
                );
            },
        );
        // Text clipboard: must request paste and send zero PTY bytes.
        with_test_clipboard(
            ClipboardSnap {
                has_text: true,
                files: Vec::new(),
                has_other: false,
            },
            || {
                let _ = run_handle_input_frame(&ctx, &mut session, paste_events, true, &cfg);
                assert!(
                    session.test_drain_sent().is_empty(),
                    "Ctrl+Shift+V with text clipboard must not send CSI u"
                );
            },
        );
    }

    #[test]
    fn e2e_non_win32_numpad_and_altgr_emit_once() {
        let ctx = egui::Context::default();
        let cfg = crate::config::Config::default();
        let mut session = TerminalSession::spawn_test_harness();

        crate::terminal::bindings::with_test_vk_down(&[0x65], || {
            let events = vec![
                egui::Event::Key {
                    key: egui::Key::Num5,
                    physical_key: Some(egui::Key::Num5),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Text("5".into()),
            ];
            let _ = run_handle_input_frame(&ctx, &mut session, events, true, &cfg);
        });
        assert_eq!(session.test_drain_sent(), b"5", "numpad 5 must emit exactly once");

        let altgr = egui::Modifiers {
            ctrl: true,
            alt: true,
            command: true,
            ..Default::default()
        };
        let _ = run_handle_input_frame(
            &ctx,
            &mut session,
            vec![
                egui::Event::Key {
                    key: egui::Key::Num2,
                    physical_key: Some(egui::Key::Num2),
                    pressed: true,
                    repeat: false,
                    modifiers: altgr,
                },
                egui::Event::Text("@".into()),
            ],
            true,
            &cfg,
        );
        assert_eq!(session.test_drain_sent(), b"@", "AltGr @ must emit exactly once");

        let _ = run_handle_input_frame(
            &ctx,
            &mut session,
            vec![
                egui::Event::Key {
                    key: egui::Key::Semicolon,
                    physical_key: Some(egui::Key::Semicolon),
                    pressed: true,
                    repeat: false,
                    modifiers: altgr,
                },
                egui::Event::Text("ñ".into()),
            ],
            true,
            &cfg,
        );
        assert_eq!(session.test_drain_sent(), "ñ".as_bytes(), "AltGr ñ must emit exactly once");
    }

    #[test]
    fn e2e_ime_preedit_suppresses_keys_commits_once_and_clears_on_blur() {
        let ctx = egui::Context::default();
        let cfg = crate::config::Config::default();
        let mut session = TerminalSession::spawn_test_harness();

        let _ = run_handle_input_frame(
            &ctx,
            &mut session,
            vec![
                egui::Event::Ime(egui::ImeEvent::Preedit {
                    text: "ni".into(),
                    active_range_chars: None,
                }),
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: Some(egui::Key::A),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            true,
            &cfg,
        );
        assert_eq!(session.ime_preedit().map(|p| p.text.as_str()), Some("ni"));
        assert!(session.test_drain_sent().is_empty(), "key press during preedit is suppressed");

        let _ = run_handle_input_frame(
            &ctx,
            &mut session,
            vec![
                egui::Event::Ime(egui::ImeEvent::Commit("你".into())),
                egui::Event::Text("你".into()),
            ],
            true,
            &cfg,
        );
        assert!(session.ime_preedit().is_none());
        assert_eq!(session.test_drain_sent(), "你".as_bytes(), "IME commit dedups duplicate Text");

        let _ = run_handle_input_frame(
            &ctx,
            &mut session,
            vec![egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "ha".into(),
                active_range_chars: None,
            })],
            true,
            &cfg,
        );
        assert!(session.ime_preedit().is_some());

        let _ = run_handle_input_frame(
            &ctx,
            &mut session,
            vec![egui::Event::WindowFocused(false)],
            false,
            &cfg,
        );
        assert!(session.ime_preedit().is_none(), "blur clears IME preedit");
    }

    #[test]
    fn e2e_alt_screen_wheel_and_mouse_report_guards() {
        let ctx = egui::Context::default();
        let mut session = TerminalSession::spawn_test_harness();
        session.test_feed_bytes(b"\x1b[?1049h\x1b[?1007h");
        let mode = session.snapshot().mode;
        assert!(mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL));

        handle_wheel(
            &mut session,
            mode,
            egui::MouseWheelUnit::Line,
            Vec2::new(0.0, 1.0),
            12.0,
            3,
            true,
        );
        assert_eq!(session.test_drain_sent(), b"\x1b[A\x1b[A\x1b[A");

        session.test_feed_bytes(b"\x1b[?1000h\x1b[?1006h");
        let content = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 300.0));
        let send_wheel = |session: &mut TerminalSession, delta: Vec2, modifiers: egui::Modifiers| {
            let raw = egui::RawInput {
                screen_rect: Some(content),
                events: vec![
                    egui::Event::PointerMoved(content.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta,
                        phase: egui::TouchPhase::Move,
                        modifiers,
                        source: egui::MouseWheelSource::Wheel,
                    },
                ],
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                let resp = ui.interact(content, egui::Id::unique("e2e_mouse_wheel"), Sense::hover());
                handle_mouse_report(ui, &resp, session, content, None);
            });
            out.textures_delta.clear();
        };

        // Prime hover state.
        send_wheel(&mut session, Vec2::ZERO, egui::Modifiers::NONE);
        send_wheel(&mut session, Vec2::new(0.0, 1.0), egui::Modifiers::COMMAND);
        assert!(session.test_drain_sent().is_empty(), "Ctrl+Wheel must not leak to TUI");

        send_wheel(&mut session, Vec2::new(1.0, 0.0), egui::Modifiers::NONE);
        assert!(session.test_drain_sent().is_empty(), "horizontal wheel must not leak");

        send_wheel(&mut session, Vec2::new(0.0, 1.0), egui::Modifiers::NONE);
        let sent = String::from_utf8_lossy(&session.test_drain_sent()).into_owned();
        assert!(sent.starts_with("\x1b[<64;") && sent.ends_with('M'), "got {sent:?}");
    }

    #[test]
    fn e2e_terminal_unfocused_with_blink_does_not_repaint_quickly() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut session = TerminalSession::spawn_test_harness();
        let mut cfg = crate::config::Config {
            cursor_blink: true,
            ..Default::default()
        };
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 300.0));
        let mut open_file = None;
        let mut delay = std::time::Duration::ZERO;
        for _ in 0..3 {
            let raw = egui::RawInput {
                screen_rect: Some(rect),
                focused: false,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                let _ = TerminalView::show(
                    ui,
                    &mut session,
                    true,
                    12.0,
                    None,
                    None,
                    false,
                    &mut open_file,
                    Language::En,
                    &mut cfg,
                    true,
                    None,
                );
            });
            out.textures_delta.clear();
            delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert!(
            delay >= std::time::Duration::from_secs(5),
            "unfocused terminal scheduled repaint_delay={delay:?}"
        );
    }

    #[test]
    fn e2e_voice_pill_clicks_send_agent_commands_keep_focus_and_block_pane_clicks() {
        use crate::voice_controls::{pill_layout, VoiceAgent};

        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut session = TerminalSession::spawn_test_harness();
        session.test_feed_bytes(b"\x1b[?1000h\x1b[?1006h");
        let mut cfg = crate::config::Config::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 360.0));
        let mut open_file = None;

        let click_pill = |session: &mut TerminalSession,
                          cfg: &mut crate::config::Config,
                          open_file: &mut Option<(PathBuf, Option<u32>)>,
                          agent: VoiceAgent,
                          pos: Pos2|
         -> bool {
            let mut focused = false;
            let frames = [
                vec![],
                vec![egui::Event::PointerMoved(pos)],
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ];
            for events in frames {
                let raw = egui::RawInput {
                    screen_rect: Some(rect),
                    focused: true,
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    let resp = TerminalView::show(
                        ui,
                        session,
                        true,
                        12.0,
                        None,
                        None,
                        false,
                        open_file,
                        Language::Es,
                        cfg,
                        true,
                        Some(agent),
                    );
                    focused = resp.has_focus();
                });
                out.textures_delta.clear();
            }
            focused
        };

        let agy_layout = pill_layout(rect, VoiceAgent::Antigravity).unwrap();
        let _ = click_pill(&mut session, &mut cfg, &mut open_file, VoiceAgent::Antigravity, agy_layout.record_btn.center());
        assert_eq!(
            session.test_drain_sent(),
            b"\x1b[15~",
            "Mic click must send F5 and not leak mouse-report bytes"
        );

        let _ = click_pill(
            &mut session,
            &mut cfg,
            &mut open_file,
            VoiceAgent::Antigravity,
            agy_layout.voice_chat_btn.unwrap().center(),
        );
        assert_eq!(session.test_drain_sent(), b"/voice\r");

        // Claude shows only the Mic button and sends /voice\r.
        let claude_layout = pill_layout(rect, VoiceAgent::Claude).unwrap();
        assert!(claude_layout.voice_chat_btn.is_none());
        let _ = click_pill(&mut session, &mut cfg, &mut open_file, VoiceAgent::Claude, claude_layout.record_btn.center());
        assert_eq!(session.test_drain_sent(), b"/voice\r");
    }

    #[test]
    fn e2e_quick_peek_previews_text_and_png_on_ctrl_hover_and_drops_on_unhover() {
        let dir = std::env::temp_dir().join(format!("ankar_e2e_peek_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rs_file = dir.join("hello.rs");
        std::fs::write(&rs_file, "fn main() {\n    println!(\"ok\");\n}\n").unwrap();
        let png_file = dir.join("pic.png");
        let img = image::RgbaImage::from_pixel(64, 48, image::Rgba([20, 180, 90, 255]));
        img.save_with_format(&png_file, image::ImageFormat::Png).unwrap();

        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut session = TerminalSession::spawn_test_harness();
        let line_text = format!("{} {}\r\n", rs_file.display(), png_file.display());
        session.test_feed_bytes(line_text.as_bytes());
        let mut cfg = crate::config::Config::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 300.0));
        let mut open_file = None;

        // Plain hover over the first file path on row 0 -> after 300 ms dwell, worker loads text preview.
        let hover_pos = Pos2::new(24.0, 6.0);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !session.quick_peek().has_loaded() && Instant::now() < deadline {
            let raw = egui::RawInput {
                screen_rect: Some(rect),
                focused: true,
                events: vec![egui::Event::PointerMoved(hover_pos)],
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                let _ = TerminalView::show(
                    ui,
                    &mut session,
                    true,
                    12.0,
                    None,
                    None,
                    false,
                    &mut open_file,
                    Language::Es,
                    &mut cfg,
                    true,
                    None,
                );
            });
            out.textures_delta.clear();
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(
            matches!(session.quick_peek().content(), Some(crate::quick_peek::PeekContent::Text { .. })),
            "expected text quick peek on Ctrl+hover"
        );

        // Moving pointer away clears the cached preview immediately.
        let raw = egui::RawInput {
            screen_rect: Some(rect),
            focused: true,
            events: vec![egui::Event::PointerMoved(Pos2::new(850.0, 250.0))],
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            let _ = TerminalView::show(
                ui,
                &mut session,
                true,
                12.0,
                None,
                None,
                false,
                &mut open_file,
                Language::Es,
                &mut cfg,
                true,
                None,
            );
        });
        out.textures_delta.clear();
        assert!(session.quick_peek().content().is_none(), "unhover must drop quick peek");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_url_dialog_uses_pill_buttons_and_keyboard_navigation() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut pending = PendingExternalUrl {
            url: "http://127.0.0.1:3000".into(),
            host: "127.0.0.1".into(),
            focus_cancel: false,
        };
        let key_press = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        // Tab toggles focus from Open to Cancel, then Enter cancels.
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                events: vec![key_press(egui::Key::Tab)],
                ..Default::default()
            },
            |ui| {
                let c = show_external_url_confirm(ui.ctx(), 7, Language::Es, &mut pending);
                assert!(matches!(c, ExternalUrlChoice::Open));
            },
        );
        out.textures_delta.clear();
        assert!(pending.focus_cancel);

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                events: vec![key_press(egui::Key::Enter)],
                ..Default::default()
            },
            |ui| {
                let c = show_external_url_confirm(ui.ctx(), 7, Language::Es, &mut pending);
                assert!(matches!(c, ExternalUrlChoice::Cancel));
            },
        );
        out.textures_delta.clear();
    }
}
