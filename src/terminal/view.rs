use super::backend::{CellMetrics, ResizeState, TerminalSession, VisibleCell};
use super::cursor_blink;
use super::bindings::{ctrl_v_bytes, map_key, KeyAction};
use super::links::{self, LinkAt};
use super::resize::{grid_size_for_rect, DEBOUNCE};
use super::safe;
use super::search::{GridHit, TermSearch};
use crate::i18n::{fill, t, Key, Language};
use crate::shortcuts::keymap;
use crate::ui_theme::{self, PANE_PAD_TOP};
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
use std::time::Duration;

const FONT_FAMILY: egui::FontFamily = egui::FontFamily::Monospace;

pub struct TerminalView;

impl TerminalView {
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
        open_file: &mut Option<(PathBuf, Option<u32>)>,
        lang: Language,
        config: &mut crate::config::Config,
    ) -> egui::Response {
        let available = ui.available_size();
        let (response, painter) = ui.allocate_painter(available, Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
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
        let paste_open = ui
            .ctx()
            .data(|d| d.get_temp::<PendingPaste>(paste_store(session.id())).is_some());
        let external_url_open = ui.ctx().data(|d| {
            d.get_temp::<PendingExternalUrl>(external_url_store(session.id()))
                .is_some()
        });
        // Opening the bar (or the field already owning keys) must not feed this frame to the PTY.
        let block_keys = paste_open
            || external_url_open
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
        let hover = hover_link(ui, &response, session, content);
        handle_input(
            ui,
            &response,
            session,
            font_size,
            focused && response.has_focus() && !block_keys,
            content,
            hover.as_ref(),
            config,
        );
        finish_paste_confirm(ui, session, lang, config);
        finish_external_url_confirm(ui, session, lang);
        if response.clicked() {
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
            hover.as_ref().map(|link| (link.row, link.start, link.end)),
        );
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
            paint_link_tooltip(ui, &response, link, content);
        }
        if session.is_exited() {
            paint_exit_overlay(ui, response.rect, &exit_overlay_label(session.exit_code()));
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

/// Pane content area: horizontal inset; [`PANE_PAD_TOP`] of terminal bg above row 0.
fn content_rect(pane: Rect, ppp: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(
            ui_theme::snap(pane.min.x + ui_theme::pane_pad_x(), ppp),
            ui_theme::snap(pane.min.y + PANE_PAD_TOP, ppp),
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
    start: u16,
    end: u16,
    kind: HoverKind,
}

enum HoverKind {
    Url(String),
    File { path: PathBuf, line: Option<u32> },
}

impl HoverLink {
    fn covers(&self, col: u16, row: u16) -> bool {
        row == self.row && col >= self.start && col < self.end
    }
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
        start,
        end,
        kind,
    })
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
    match &link.kind {
        HoverKind::Url(url) => url.clone(),
        HoverKind::File { path, line } => match line {
            Some(n) => format!("{}:{n}", path.display()),
            None => path.display().to_string(),
        },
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
            if !safe::browser_url_allowed(url) {
                return;
            }
            if let Some(host) = links::deceptive_url_host(url) {
                ctx.data_mut(|d| {
                    d.insert_temp(
                        external_url_store(session_id),
                        PendingExternalUrl {
                            url: url.clone(),
                            host,
                            focus_pending: true,
                        },
                    );
                });
            } else {
                open_url_in_browser(url);
            }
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
    focus_pending: bool,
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
    egui::Window::new(t(lang, Key::OpenLink))
        .id(egui::Id::unique(("ankar_external_url_dialog", session_id)))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .order(egui::Order::Foreground)
        .frame(
            egui::Frame::NONE
                .fill(ui_theme::BG)
                .stroke(Stroke::new(1.0, ui_theme::BORDER))
                .corner_radius(CornerRadius::same(ui_theme::RADIUS_POPUP))
                .inner_margin(12.0),
        )
        .show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(ui_theme::text_title(pending.host.clone()));
            ui.add_space(4.0);
            ui.label(ui_theme::text_sub(pending.url.clone()));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let open_btn = ui.add(
                    egui::Button::new(ui_theme::text_kbd(t(lang, Key::Open))).frame(false),
                );
                if pending.focus_pending {
                    open_btn.request_focus();
                    pending.focus_pending = false;
                }
                ui_theme::paint_focus_if_keyboard(ui.painter(), &open_btn);
                let cancel_btn = ui.add(
                    egui::Button::new(ui_theme::text_kbd(t(lang, Key::Cancel))).frame(false),
                );
                ui_theme::paint_focus_if_keyboard(ui.painter(), &cancel_btn);
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if open_btn.clicked() || (enter && open_btn.has_focus()) {
                    choice = ExternalUrlChoice::Go;
                } else if cancel_btn.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    choice = ExternalUrlChoice::Cancel;
                }
            });
        });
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
        safe::PasteAction::PassKey => session.write(ctrl_v_bytes(mode)),
    }
}

/// Ctrl+V with no egui paste event: files, or a format egui does not turn into text or an image.
/// shortcut: one delivery per press, not OS key-repeat; upgrade if an app needs repeated Ctrl+V.
fn forward_plain_ctrl_v(
    ui: &Ui,
    session: &mut TerminalSession,
    mode: TermMode,
    confirm: bool,
    events: &[egui::Event],
) {
    if !plain_ctrl_v_edge(ui.input(|i| i.modifiers)) {
        return;
    }
    let claimed = events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Paste(_) | egui::Event::PasteImage(_)
        )
    });
    if claimed {
        return;
    }
    let clip = clipboard_snapshot();
    match safe::paste_action(clip.has_text, &clip.files, clip.has_other) {
        safe::PasteAction::Text => {}
        safe::PasteAction::Paths(text) => offer_paste(ui, session, mode, &text, confirm),
        safe::PasteAction::PassKey => session.write(ctrl_v_bytes(mode)),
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

struct ClipboardSnap {
    has_text: bool,
    files: Vec<String>,
    has_other: bool,
}

fn clipboard_snapshot() -> ClipboardSnap {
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
    if mode.contains(TermMode::BRACKETED_PASTE) {
        let mut buf = b"\x1b[200~".to_vec();
        buf.extend(text.as_bytes());
        buf.extend_from_slice(b"\x1b[201~");
        session.write(buf);
    } else {
        let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
        session.write(normalized.into_bytes());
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

fn finish_paste_confirm(
    ui: &mut Ui,
    session: &mut TerminalSession,
    lang: Language,
    config: &mut crate::config::Config,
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
                config.confirm_multiline_paste = false;
                let _ = config.save();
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

fn dialog_pill_btn(ui: &mut Ui, label: &str) -> egui::Response {
    let font = FontId::new(ui_theme::SIZE_UI, egui::FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, ui_theme::TEXT);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + egui::vec2(24.0, 10.0), Sense::click());
    let fill = if resp.hovered() { ui_theme::SURFACE_2 } else { ui_theme::BG };
    ui.painter().rect(
        rect,
        CornerRadius::same(ui_theme::RADIUS_PILL),
        fill,
        Stroke::new(ui_theme::STROKE, ui_theme::CHIP_BORDER),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y * 0.5),
        galley,
        ui_theme::TEXT,
    );
    resp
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
        .frame(
            egui::Frame::NONE
                .fill(ui_theme::BG)
                .stroke(Stroke::new(1.0, ui_theme::BORDER))
                .corner_radius(CornerRadius::same(ui_theme::RADIUS_POPUP))
                .shadow(ui_theme::popup_shadow())
                .inner_margin(14.0),
        )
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
                let paste_btn = dialog_pill_btn(ui, t(lang, Key::Paste));
                ui_theme::paint_focus_if_keyboard(ui.painter(), &paste_btn);
                let cancel_btn = dialog_pill_btn(ui, t(lang, Key::Cancel));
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

#[allow(clippy::too_many_arguments)]
fn handle_input(
    ui: &Ui,
    response: &egui::Response,
    session: &mut TerminalSession,
    font_size: f32,
    keyboard_focus: bool,
    content: Rect,
    link: Option<&HoverLink>,
    config: &crate::config::Config,
) {
    let confirm_multiline = config.confirm_multiline_paste;
    let chords = keymap(&config.shortcuts);
    let paste_open = ui
        .ctx()
        .data(|d| d.get_temp::<PendingPaste>(paste_store(session.id())).is_some());
    let modifiers = ui.input(|i| i.modifiers);
    let mode = session.snapshot().mode;
    let mouse_reporting =
        config.mouse_reporting && mode.intersects(TermMode::MOUSE_MODE) && !modifiers.shift;
    let link_click = link.is_some() && response.clicked();

    // Pointer always when this pane is the interaction target, unless paste confirm is up.
    if !paste_open {
        if mouse_reporting {
            handle_mouse_report(ui, response, session, content, link);
        } else if !link_click && (keyboard_focus || response.clicked() || response.dragged()) {
            handle_selection_pointer(
                ui,
                response,
                session,
                font_size,
                content,
                confirm_multiline,
            );
        }
    }

    if !keyboard_focus {
        return;
    }

    let events: Vec<egui::Event> = ui.input(|i| i.events.clone());
    if !paste_open {
        forward_plain_ctrl_v(ui, session, mode, confirm_multiline, &events);
    }

    for event in events {
        match event {
            egui::Event::Paste(text) => offer_paste(ui, session, mode, &text, confirm_multiline),
            _ if paste_open => {}
            egui::Event::PasteImage(_) => {
                let clip = clipboard_snapshot();
                match safe::paste_action(false, &clip.files, true) {
                    safe::PasteAction::Paths(text) => {
                        offer_paste(ui, session, mode, &text, confirm_multiline);
                    }
                    safe::PasteAction::PassKey => session.write(ctrl_v_bytes(mode)),
                    safe::PasteAction::Text => {}
                }
            }
            egui::Event::Text(text) => {
                if modifiers.ctrl || modifiers.command {
                    continue;
                }
                if modifiers.alt {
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
                    session.write(vec![0x03]);
                }
            }
            egui::Event::Cut => {
                session.write(vec![0x18]);
            }
            egui::Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } => {
                if paste_open {
                    continue;
                }
                if key == egui::Key::Enter && session.suppress_enter() {
                    if !pressed {
                        session.clear_suppress_enter();
                    }
                    continue;
                }
                if session.is_exited() && pressed && !repeat && key == egui::Key::Enter {
                    session.restart(ui.ctx());
                    break;
                }
                let dump = std::env::var("ANKAR_CELLDUMP").ok().as_deref() == Some("1");
                if chords.is_app_chord(modifiers, key, pressed, dump) {
                    continue;
                }
                match map_key(key, modifiers, mode, pressed) {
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
                    KeyAction::None => {}
                }
            }
            egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } if !mouse_reporting && !modifiers.command => {
                handle_wheel(session, mode, unit, delta, font_size, config.scroll_speed, config.alternate_scroll);
            }
            _ => {}
        }
    }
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
    let mut lines = match unit {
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
    lines = crate::settings_logic::scroll_wheel_lines(lines, scroll_speed);
    if lines == 0 {
        return;
    }

    // Alternate screen + alternate scroll → send arrows instead of scrollback.
    if mode.contains(TermMode::ALT_SCREEN) && alternate_scroll && mode.contains(TermMode::ALTERNATE_SCROLL) {
        let arrow = if lines > 0 {
            b"\x1b[A".as_slice()
        } else {
            b"\x1b[B".as_slice()
        };
        let notches = lines.unsigned_abs().saturating_mul(3);
        let mut buf = Vec::with_capacity(notches as usize * arrow.len());
        for _ in 0..notches {
            buf.extend_from_slice(arrow);
        }
        session.write(buf);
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
            egui::Event::MouseWheel { delta, .. } if response.hovered() => {
                let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
                    continue;
                };
                if !response.rect.contains(pos) {
                    continue;
                }
                let local = to_content_local(pos, content);
                let (col, row) = session.cell_at(local.x, local.y);
                let btn = if delta.y > 0.0 { 64 } else { 65 };
                session.report_mouse(btn, col, row, true, false, mouse_modifiers(modifiers));
            }
            egui::Event::PointerGone => session.clear_mouse_motion(),
            _ => {}
        }
    }
}

fn handle_selection_pointer(
    ui: &Ui,
    response: &egui::Response,
    session: &mut TerminalSession,
    font_size: f32,
    content: Rect,
    confirm_multiline: bool,
) {
    let modifiers = ui.input(|i| i.modifiers);

    if response.secondary_clicked() {
        let text = session.selected_text();
        if !text.is_empty() {
            ui.ctx().copy_text(text);
            session.clear_selection();
        } else {
            let mode = session.snapshot().mode;
            apply_user_paste(ui, session, mode, confirm_multiline);
        }
        return;
    }

    if response.triple_clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let local = to_content_local(pos, content);
            session.start_selection(local.x, local.y, SelectionType::Lines);
        }
        return;
    }
    if response.double_clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let local = to_content_local(pos, content);
            session.start_selection(local.x, local.y, SelectionType::Semantic);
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
    } else if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let local = to_content_local(pos, content);
            if modifiers.shift {
                if session.has_selection() {
                    session.update_selection(local.x, local.y);
                } else {
                    session.start_selection(local.x, local.y, SelectionType::Simple);
                }
            } else {
                session.clear_selection();
            }
        }
    }
}

fn search_edit_id() -> egui::Id {
    egui::Id::unique("ankar_term_search")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchCmd {
    None,
    Next,
    Prev,
    Close,
}

fn refresh_search(search: &mut TermSearch, session: &TerminalSession) -> bool {
    let pane = session.id();
    let output = session.last_output_at();
    if !search.needs_rescan(pane, output) {
        return false;
    }
    let matches = session.search_matches(search.query(), search.case_sensitive());
    search.store(pane, output, matches)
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
    let w = (pane.width() - 12.0).clamp(0.0, 340.0);
    if w < 80.0 {
        let _ = search.take_focus_request();
        return SearchCmd::None;
    }
    let rect = Rect::from_min_size(
        Pos2::new(pane.right() - w - 6.0, pane.top() + 6.0),
        Vec2::new(w, 26.0),
    );
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("ankar_search_bar"));
    let painter = ui.ctx().layer_painter(layer);
    painter.rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_INPUT), ui_theme::BG);
    painter.rect_stroke(
        rect,
        CornerRadius::same(ui_theme::RADIUS_INPUT),
        Stroke::new(1.0, ui_theme::CHIP_BORDER),
        egui::StrokeKind::Inside,
    );

    let inner = rect.shrink(4.0);
    let mut bar = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::right_to_left(egui::Align::Center))
            .layer_id(layer),
    );
    let mut cmd = SearchCmd::None;
    let mut refocus = false;
    if search_button(&mut bar, "×", false).on_hover_text(t(lang, Key::Close)).clicked() {
        cmd = SearchCmd::Close;
    }
    if search_button(&mut bar, "↓", false).on_hover_text(t(lang, Key::NextMatch)).clicked() {
        cmd = SearchCmd::Next;
        refocus = true;
    }
    if search_button(&mut bar, "↑", false).on_hover_text(t(lang, Key::PrevMatch)).clicked() {
        cmd = SearchCmd::Prev;
        refocus = true;
    }
    search_counter(&mut bar, &search.counter());
    if search_button(&mut bar, "Aa", search.case_sensitive())
        .on_hover_text(t(lang, Key::MatchCase))
        .clicked()
    {
        search.toggle_case();
        refocus = true;
    }

    let enter = bar.input(|i| i.key_pressed(egui::Key::Enter));
    let shift = bar.input(|i| i.modifiers.shift);
    let esc = bar.input(|i| i.key_pressed(egui::Key::Escape));
    let edit_w = bar.available_width();
    let edit = egui::TextEdit::singleline(search.query_mut())
        .id(search_edit_id())
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(edit_w)
        .hint_text(
            egui::RichText::new(t(lang, Key::Find))
                .size(11.0)
                .color(ui_theme::TEXT_MUTED),
        )
        .font(FontId::new(11.0, egui::FontFamily::Proportional))
        .text_color(ui_theme::TEXT);
    let resp = bar.add(edit);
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

fn search_button(ui: &mut Ui, label: &str, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(20.0, ui.available_height().max(16.0)), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::SURFACE_SEL);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::new(11.0, egui::FontFamily::Proportional),
        if on { ui_theme::TEXT } else { ui_theme::TEXT_MUTED },
    );
    resp
}

fn search_counter(ui: &mut Ui, text: &str) {
    let font = FontId::new(11.0, egui::FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, ui_theme::TEXT_MUTED);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 8.0, ui.available_height().max(16.0)),
        Sense::hover(),
    );
    let pos = egui::pos2(rect.left() + 4.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, ui_theme::TEXT_MUTED);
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
    session: &mut TerminalSession,
    font_id: &FontId,
    metrics: CellMetrics,
    content_area: Rect,
    focused: bool,
    window_focused: bool,
    pane_active: bool,
    cursor_blink: bool,
    hits: &[Vec<GridHit>],
    active_hit: usize,
    link: Option<(u16, u16, u16)>,
) {
    let colors = session.colors.clone();
    let idle_ms = session
        .cursor_activity_at()
        .elapsed()
        .as_millis()
        .min(u64::MAX as u128) as u64;
    let grid = session.sync();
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

    if let Some((row, start, end)) = link {
        if (0..grid.size.num_lines).contains(&row) && end > start {
            let (y, _) = row_span(row as i32);
            let x = ui_theme::term_col_x(origin.x, start, ppp);
            let x1 = ui_theme::term_col_x(origin.x, end, ppp);
            let y2 = y + cell_h - 1.0;
            shapes.push(Shape::LineSegment {
                points: [Pos2::new(x, y2), Pos2::new(x1, y2)],
                stroke: Stroke::new(ui_theme::STROKE, ui_theme::TEXT),
            });
        }
    }

    painter.extend(shapes);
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Weight {
    Light,
    Heavy,
}

impl Weight {
    /// Light strokes are ~1/8 of the cell in whole device pixels; heavy ones are
    /// clearly double. Returned in logical points.
    fn px(self, cell_w: f32, cell_h: f32, ppp: f32) -> f32 {
        let ppp = ppp.max(f32::EPSILON);
        let light = (cell_w.min(cell_h) * ppp / 8.0).round().max(1.0);
        let device = match self {
            Self::Light => light,
            Self::Heavy => (light * 2.0).max(light + 1.0),
        };
        device / ppp
    }
}

#[derive(Clone, Copy)]
struct Arms {
    up: Option<Weight>,
    down: Option<Weight>,
    left: Option<Weight>,
    right: Option<Weight>,
}

fn arms(u: u8, d: u8, l: u8, r: u8) -> Option<Arms> {
    let w = |v| match v {
        1 => Some(Weight::Light),
        2 => Some(Weight::Heavy),
        _ => None,
    };
    Some(Arms { up: w(u), down: w(d), left: w(l), right: w(r) })
}

/// Arms of the U+2500–U+257F box glyphs that need no font glyph.
/// Weights: 0 = none, 1 = light, 2 = heavy (`─` vs `━`, `│` vs `┃`).
fn box_arms(c: char) -> Option<Arms> {
    match c {
        '─' | '┄' | '┈' => arms(0, 0, 1, 1),
        '━' | '┅' | '┉' => arms(0, 0, 2, 2),
        '│' | '┆' | '┊' => arms(1, 1, 0, 0),
        '┃' | '┇' | '┋' => arms(2, 2, 0, 0),
        '┌' => arms(0, 1, 0, 1),
        '┍' => arms(0, 1, 0, 2),
        '┎' => arms(0, 2, 0, 1),
        '┏' => arms(0, 2, 0, 2),
        '┐' => arms(0, 1, 1, 0),
        '┑' => arms(0, 1, 2, 0),
        '┒' => arms(0, 2, 1, 0),
        '┓' => arms(0, 2, 2, 0),
        '└' => arms(1, 0, 0, 1),
        '┕' => arms(1, 0, 0, 2),
        '┖' => arms(2, 0, 0, 1),
        '┗' => arms(2, 0, 0, 2),
        '┘' => arms(1, 0, 1, 0),
        '┙' => arms(1, 0, 2, 0),
        '┚' => arms(2, 0, 1, 0),
        '┛' => arms(2, 0, 2, 0),
        '├' => arms(1, 1, 0, 1),
        '┝' => arms(1, 1, 0, 2),
        '┞' => arms(2, 1, 0, 1),
        '┟' => arms(1, 2, 0, 1),
        '┠' => arms(2, 2, 0, 1),
        '┡' => arms(2, 1, 0, 2),
        '┢' => arms(1, 2, 0, 2),
        '┣' => arms(2, 2, 0, 2),
        '┤' => arms(1, 1, 1, 0),
        '┥' => arms(1, 1, 2, 0),
        '┦' => arms(2, 1, 1, 0),
        '┧' => arms(1, 2, 1, 0),
        '┨' => arms(2, 2, 1, 0),
        '┩' => arms(2, 1, 2, 0),
        '┪' => arms(1, 2, 2, 0),
        '┫' => arms(2, 2, 2, 0),
        '┬' => arms(0, 1, 1, 1),
        '┭' => arms(0, 1, 2, 1),
        '┮' => arms(0, 1, 1, 2),
        '┯' => arms(0, 1, 2, 2),
        '┰' => arms(0, 2, 1, 1),
        '┱' => arms(0, 2, 2, 1),
        '┲' => arms(0, 2, 1, 2),
        '┳' => arms(0, 2, 2, 2),
        '┴' => arms(1, 0, 1, 1),
        '┵' => arms(1, 0, 2, 1),
        '┶' => arms(1, 0, 1, 2),
        '┷' => arms(1, 0, 2, 2),
        '┸' => arms(2, 0, 1, 1),
        '┹' => arms(2, 0, 2, 1),
        '┺' => arms(2, 0, 1, 2),
        '┻' => arms(2, 0, 2, 2),
        '┼' => arms(1, 1, 1, 1),
        '┽' => arms(1, 1, 2, 1),
        '┾' => arms(1, 1, 1, 2),
        '┿' => arms(1, 1, 2, 2),
        '╀' => arms(2, 1, 1, 1),
        '╁' => arms(1, 2, 1, 1),
        '╂' => arms(2, 2, 1, 1),
        '╃' => arms(2, 1, 2, 1),
        '╄' => arms(2, 1, 1, 2),
        '╅' => arms(1, 2, 2, 1),
        '╆' => arms(1, 2, 1, 2),
        '╇' => arms(2, 1, 2, 2),
        '╈' => arms(1, 2, 2, 2),
        '╉' => arms(2, 2, 2, 1),
        '╊' => arms(2, 2, 1, 2),
        '╋' => arms(2, 2, 2, 2),
        // Half arms (╴╵╶╷ light, ╸╹╺╻ heavy, ╼–╿ mixed).
        '╴' => arms(0, 0, 1, 0),
        '╵' => arms(1, 0, 0, 0),
        '╶' => arms(0, 0, 0, 1),
        '╷' => arms(0, 1, 0, 0),
        '╸' => arms(0, 0, 2, 0),
        '╹' => arms(2, 0, 0, 0),
        '╺' => arms(0, 0, 0, 2),
        '╻' => arms(0, 2, 0, 0),
        '╼' => arms(0, 0, 1, 2),
        '╽' => arms(1, 2, 0, 0),
        '╾' => arms(0, 0, 2, 1),
        '╿' => arms(2, 1, 0, 0),
        _ => None,
    }
}

fn is_arc(c: char) -> bool {
    matches!(c, '╭'..='╰')
}

/// Glyphs painted as geometry; everything else in the box/block ranges keeps the font.
fn is_box_geometry(c: char) -> bool {
    box_arms(c).is_some()
        || is_arc(c)
        || matches!(c, '\u{2580}'..='\u{259F}' | '\u{2800}'..='\u{28FF}')
}

/// Raised dots of a braille pattern (U+2800–U+28FF) as (column, row) in the 2x4 grid.
/// Bits 0-2 are the left column top to bottom, bits 3-5 the right one, bits 6 and 7 the
/// bottom row (left, right).
fn braille_dots(c: char) -> Vec<(u8, u8)> {
    const DOTS: [(u8, u8); 8] = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3)];
    let bits = (c as u32).wrapping_sub(0x2800);
    if bits > 0xFF {
        return Vec::new();
    }
    DOTS.iter().enumerate().filter(|(i, _)| bits >> i & 1 == 1).map(|(_, d)| *d).collect()
}

/// Spinners and graphs use braille constantly; fonts either lack it or draw dots of a
/// different size, so the dots are circles on the cell's own 2x4 grid.
fn paint_braille(shapes: &mut Vec<Shape>, c: char, rect: Rect, fg: Color32) -> bool {
    if !('\u{2800}'..='\u{28FF}').contains(&c) {
        return false;
    }
    let (pitch_x, pitch_y) = (rect.width() / 2.0, rect.height() / 4.0);
    let radius = pitch_x.min(pitch_y) * 0.4;
    for (col, row) in braille_dots(c) {
        let center = Pos2::new(
            rect.left() + pitch_x * (col as f32 + 0.5),
            rect.top() + pitch_y * (row as f32 + 0.5),
        );
        shapes.push(Shape::circle_filled(center, radius, fg));
    }
    true
}

/// Snap a span to whole physical pixels so neighbours share their edge exactly.
fn px_span(lo: f32, hi: f32, ppp: f32) -> (f32, f32) {
    let lo_px = (lo * ppp).round();
    let hi_px = (hi * ppp).round().max(lo_px + 1.0);
    (lo_px / ppp, hi_px / ppp)
}

/// Stroke band of a fixed whole-pixel thickness centred on `center`, so every
/// cell draws the same width regardless of its fractional position.
fn px_band(center: f32, thickness: f32, ppp: f32) -> (f32, f32) {
    let t = (thickness * ppp).round().max(1.0);
    let lo = (center * ppp - t * 0.5).round();
    (lo / ppp, (lo + t) / ppp)
}

/// Filled rect as a raw mesh: no anti-aliasing halo, so adjacent rects tile.
fn push_solid_rect(shapes: &mut Vec<Shape>, rect: Rect, color: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    mesh.add_colored_rect(rect, color);
    shapes.push(Shape::mesh(mesh));
}

type Frac = (f32, f32, f32, f32);

#[allow(clippy::too_many_arguments)]
fn push_rect(
    shapes: &mut Vec<Shape>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fg: Color32,
    fx: Frac,
    ppp: f32,
) {
    let (x0, x1) = px_span(x + w * fx.0, x + w * fx.2, ppp);
    let (y0, y1) = px_span(y + h * fx.1, y + h * fx.3, ppp);
    push_solid_rect(
        shapes,
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
        fg,
    );
}

/// U+2580–U+259F as cell fractions (eighths, halves, shades, quadrants).
#[allow(clippy::too_many_arguments)]
fn paint_block(
    shapes: &mut Vec<Shape>,
    c: char,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fg: Color32,
    ppp: f32,
) -> bool {
    let parts: &[Frac] = match c {
        '▀' => &[(0.0, 0.0, 1.0, 0.5)],
        '▔' => &[(0.0, 0.0, 1.0, 0.125)],
        '▁' => &[(0.0, 0.875, 1.0, 1.0)],
        '▂' => &[(0.0, 0.75, 1.0, 1.0)],
        '▃' => &[(0.0, 0.625, 1.0, 1.0)],
        '▄' => &[(0.0, 0.5, 1.0, 1.0)],
        '▅' => &[(0.0, 0.375, 1.0, 1.0)],
        '▆' => &[(0.0, 0.25, 1.0, 1.0)],
        '▇' => &[(0.0, 0.125, 1.0, 1.0)],
        '█' => &[(0.0, 0.0, 1.0, 1.0)],
        '▉' => &[(0.0, 0.0, 0.875, 1.0)],
        '▊' => &[(0.0, 0.0, 0.75, 1.0)],
        '▋' => &[(0.0, 0.0, 0.625, 1.0)],
        '▌' => &[(0.0, 0.0, 0.5, 1.0)],
        '▍' => &[(0.0, 0.0, 0.375, 1.0)],
        '▎' => &[(0.0, 0.0, 0.25, 1.0)],
        '▏' => &[(0.0, 0.0, 0.125, 1.0)],
        '▐' => &[(0.5, 0.0, 1.0, 1.0)],
        '▕' => &[(0.875, 0.0, 1.0, 1.0)],
        '░' => &[(0.0, 0.0, 1.0, 1.0)],
        '▒' => &[(0.0, 0.0, 1.0, 1.0)],
        '▓' => &[(0.0, 0.0, 1.0, 1.0)],
        '▖' => &[(0.0, 0.5, 0.5, 1.0)],
        '▗' => &[(0.5, 0.5, 1.0, 1.0)],
        '▘' => &[(0.0, 0.0, 0.5, 0.5)],
        '▝' => &[(0.5, 0.0, 1.0, 0.5)],
        '▚' => &[(0.0, 0.0, 0.5, 0.5), (0.5, 0.5, 1.0, 1.0)],
        '▞' => &[(0.5, 0.0, 1.0, 0.5), (0.0, 0.5, 0.5, 1.0)],
        '▙' => &[(0.0, 0.0, 0.5, 0.5), (0.0, 0.5, 0.5, 1.0), (0.5, 0.5, 1.0, 1.0)],
        '▛' => &[(0.0, 0.0, 0.5, 0.5), (0.5, 0.0, 1.0, 0.5), (0.0, 0.5, 0.5, 1.0)],
        '▜' => &[(0.0, 0.0, 0.5, 0.5), (0.5, 0.0, 1.0, 0.5), (0.5, 0.5, 1.0, 1.0)],
        '▟' => &[(0.5, 0.0, 1.0, 0.5), (0.5, 0.5, 1.0, 1.0), (0.0, 0.5, 0.5, 1.0)],
        _ => return false,
    };
    let fg = match c {
        '░' => fg.gamma_multiply(0.25),
        '▒' => fg.gamma_multiply(0.5),
        '▓' => fg.gamma_multiply(0.75),
        _ => fg,
    };
    for &part in parts {
        push_rect(shapes, x, y, w, h, fg, part, ppp);
    }
    true
}

/// Quarter-circle elbow for ╭ ╮ ╯ ╰, with a straight arm reaching each cell edge.
fn paint_arc(
    shapes: &mut Vec<Shape>,
    c: char,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    stroke: Stroke,
) {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let r = (w.min(h) * 0.25).max(1.0);
    let (center, a0, a1) = match c {
        '╭' => (Pos2::new(cx + r, cy + r), std::f32::consts::PI, 1.5 * std::f32::consts::PI),
        '╮' => (Pos2::new(cx - r, cy + r), 1.5 * std::f32::consts::PI, 2.0 * std::f32::consts::PI),
        '╯' => (Pos2::new(cx - r, cy - r), 0.0, 0.5 * std::f32::consts::PI),
        _ => (Pos2::new(cx + r, cy - r), 0.5 * std::f32::consts::PI, std::f32::consts::PI), // ╰
    };
    let mut points = Vec::with_capacity(9);
    for i in 0..=8 {
        let a = a0 + (a1 - a0) * (i as f32 / 8.0);
        points.push(Pos2::new(center.x + r * a.cos(), center.y + r * a.sin()));
    }
    let first = points[0];
    let last = points[8];
    // Straight arms from the arc ends out to the edges.
    let (first_edge, last_edge) = match c {
        '╭' => (Pos2::new(cx, y + h), Pos2::new(x + w, cy)),
        '╮' => (Pos2::new(cx, y + h), Pos2::new(x, cy)),
        '╯' => (Pos2::new(x, cy), Pos2::new(cx, y)),
        _ => (Pos2::new(x + w, cy), Pos2::new(cx, y)),
    };
    shapes.push(Shape::line_segment([first_edge, first], stroke));
    shapes.push(Shape::line_segment([last, last_edge], stroke));
    shapes.push(Shape::line(points, stroke));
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
    fn multiline_paste_confirm_off_pastes_through_and_still_strips_controls() {
        let raw = "a\nb\x1b[201~\x07";
        let clean = safe::sanitize_paste(raw);
        assert_eq!(clean, "a\nb[201~");
        assert!(!paste_needs_confirm(false, &clean), "off: no dialog");
        assert!(paste_needs_confirm(true, &clean), "on: dialog");
        assert!(!paste_needs_confirm(true, "one line"));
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
        let origin = Pos2::new(ui_theme::PANE_PAD_X, ui_theme::PANE_PAD_TOP);
        let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0, cell_h + ui_theme::PANE_PAD_TOP));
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
        assert!(
            !hit(Pos2::new(x, ui_theme::PANE_PAD_TOP * 0.5)),
            "top strip is plain terminal bg"
        );
        assert!(hit(Pos2::new(x, origin.y + cell_h * 0.5)), "row 0 starts below top pad");
        let row_y = origin.y + cell_h * 0.5;
        assert!(hit(Pos2::new(ui_theme::PANE_PAD_X * 0.5, row_y)), "left padding");
        assert!(hit(Pos2::new(pane.max.x - 1.0, row_y)), "right remainder");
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
    fn braille_is_drawn_as_dots_on_the_2x4_grid() {
        assert_eq!(braille_dots('\u{2800}'), vec![]);
        assert_eq!(braille_dots('\u{280B}'), vec![(0, 0), (0, 1), (1, 0)], "⠋ = dots 1 2 4");
        assert_eq!(braille_dots('\u{28FF}').len(), 8);
        assert_eq!(braille_dots('a'), vec![]);
        let rect = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(8.0, 16.0));
        let mut shapes = Vec::new();
        assert!(paint_braille(&mut shapes, '\u{2839}', rect, Color32::WHITE));
        assert_eq!(shapes.len(), 4, "⠹ has four dots");
        assert!(shapes.iter().all(|s| rect.contains_rect(s.visual_bounding_rect())), "dots stay in the cell");
        assert!(!paint_braille(&mut shapes, 'x', rect, Color32::WHITE));
        assert!(is_box_geometry('\u{283C}'), "text pass skips braille");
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

    #[test]
    fn heavy_is_thicker_and_blocks_keep_their_fraction() {
        let (w, h) = (8.0, 16.0);
        assert!(Weight::Heavy.px(w, h, 1.0) > Weight::Light.px(w, h, 1.0));
        assert_eq!(box_arms('│').unwrap().up, Some(Weight::Light));
        assert_eq!(box_arms('┃').unwrap().up, Some(Weight::Heavy));
        let mut shapes = Vec::new();
        assert!(paint_block(
            &mut shapes,
            '▌',
            0.0,
            0.0,
            w,
            h,
            Color32::WHITE,
            1.0
        ));
        let rect = shapes[0].visual_bounding_rect();
        assert!((rect.width() - w * 0.5).abs() < 0.01);
        assert!(is_box_geometry('▎') && is_box_geometry('╹'));
        assert!(!is_box_geometry('╱')); // diagonals keep the font glyph
    }

    #[test]
    fn block_rects_share_whole_pixel_edges() {
        let ppp = 1.5;
        let mut shapes = Vec::new();
        assert!(paint_block(
            &mut shapes,
            '█',
            0.0,
            0.0,
            CELL_W,
            CELL_H,
            Color32::WHITE,
            ppp
        ));
        assert!(paint_block(
            &mut shapes,
            '█',
            CELL_W,
            0.0,
            CELL_W,
            CELL_H,
            Color32::WHITE,
            ppp
        ));
        let left = shapes[0].visual_bounding_rect();
        let right = shapes[1].visual_bounding_rect();
        assert!((left.max.x - right.min.x).abs() < 1e-4);
        for v in [left.min.x, left.max.x, left.min.y, left.max.y] {
            assert!(((v * ppp) - (v * ppp).round()).abs() < 1e-4, "whole pixel");
        }

        let mut half = Vec::new();
        assert!(paint_block(
            &mut half,
            '▀',
            0.0,
            0.0,
            CELL_W,
            CELL_H,
            Color32::WHITE,
            ppp
        ));
        let top = half[0].visual_bounding_rect();
        assert!(((top.max.y * ppp) - (top.max.y * ppp).round()).abs() < 1e-4);
    }

    /// ▀ / ▄ are half of the cell pitch. ankar-log.txt reports pixels_per_point 1,
    /// so this is both the unit case and the log's DPI. Half of 12 is 6.
    #[test]
    fn half_blocks_are_half_of_a_12px_cell() {
        let ppp = 1.0;
        let (w, h) = (8.0, 12.0);
        let mut upper = Vec::new();
        assert!(paint_block(&mut upper, '▀', 0.0, 0.0, w, h, Color32::WHITE, ppp));
        let mut lower = Vec::new();
        assert!(paint_block(&mut lower, '▄', 0.0, 0.0, w, h, Color32::WHITE, ppp));
        let top = upper[0].visual_bounding_rect();
        let bot = lower[0].visual_bounding_rect();
        assert!((top.height() - 6.0).abs() < 1e-3, "▀ {}", top.height());
        assert!((bot.height() - 6.0).abs() < 1e-3, "▄ {}", bot.height());
        assert!((top.min.y - 0.0).abs() < 1e-3);
        assert!((top.max.y - bot.min.y).abs() < 1e-3, "halves share the mid edge");
        assert!((bot.max.y - h).abs() < 1e-3);
        assert!(top.height() < 12.0 && (top.height() - 14.0).abs() > 1.0);
    }

    #[test]
    fn stacked_row_backgrounds_are_12px_and_abut() {
        let ppp = 1.0;
        let h = 12.0;
        let mut cell = cell(' ');
        cell.bg = TermColor::Spec(Rgb { r: 1, g: 2, b: 3 });
        let paint = |y: f32| {
            let mut shapes = Vec::new();
            paint_row_backgrounds(
                &mut shapes,
                0.0,
                y,
                h,
                &[&cell],
                None,
                &TermColors::default(),
                ppp,
            );
            shapes[0].visual_bounding_rect()
        };
        let row0 = paint(0.0);
        let row1 = paint(h);
        assert!((row0.height() - 12.0).abs() < 1e-3, "{}", row0.height());
        assert!((row1.height() - 12.0).abs() < 1e-3, "{}", row1.height());
        assert!((row0.max.y - row1.min.y).abs() < 1e-4, "no gap and no overlap");
    }
}
