//! The footer's "cd" popup, and the sidebar's new-session folder picker.
//! Footer: Enter or a click cds. New session: Enter, click, or double-click opens a folder;
//! Ctrl+Enter, "Open here", or the file-tree menu starts a terminal there.

use crate::files::{tree_context_menu, tree_menu_cwd, FileTreeSpawn};
use crate::i18n::{t, Key, Language};
use crate::ui_theme::{self, Icon};
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Key as EKey, Modifiers, Pos2, Rect, Sense, Stroke, Vec2};
use std::path::{Path, PathBuf};
use std::time::Duration;

const WIDTH: f32 = 360.0;
const ROW_H: f32 = 24.0;
const HINT_H: f32 = 16.0;
const WANTED_ROWS: usize = 8;

/// Path header, "Open here", and the hint. Outside the scroll list.
fn session_picker_extra() -> f32 {
    ROW_H + ROW_H + HINT_H
}

/// Footer returns a directory to cd into. New session returns a file-tree spawn.
#[derive(Debug)]
pub enum DirPickerChoice {
    Cd(PathBuf),
    Spawn(FileTreeSpawn),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SessionKeyAction {
    Navigate,
    NewTerminal,
}

/// Enter opens the selected folder. Ctrl+Enter starts a terminal there.
fn session_key_action(enter: bool, ctrl: bool) -> Option<SessionKeyAction> {
    if !enter {
        None
    } else if ctrl {
        Some(SessionKeyAction::NewTerminal)
    } else {
        Some(SessionKeyAction::Navigate)
    }
}

/// A row uses that folder. The header and "Open here" pass `None` and use `current`.
fn new_session_cwd(current: &Path, row: Option<&Path>) -> PathBuf {
    tree_menu_cwd(row.unwrap_or(current), true)
}

/// Search row, divider, and frame inner margin — everything above the scroll list.
fn popup_chrome_height() -> f32 {
    ui_theme::POPUP_INNER_PAD * 2.0 + 6.0 * 2.0 + ui_theme::SIZE_UI + 4.0 + 5.0
}

/// Upper bound on footer cd popup height (`LEFT_BOTTOM` pivot): search row + divider + scroll cap.
fn footer_popup_max_height() -> f32 {
    popup_chrome_height() + ROW_H * WANTED_ROWS as f32
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct DirPickerPopupGeom {
    anchor: Pos2,
    list_rows: usize,
}

fn full_rows_that_fit(vertical_space: f32, chrome_h: f32, row_h: f32, wanted_rows: usize) -> usize {
    let for_list = (vertical_space - chrome_h).max(0.0);
    ((for_list / row_h).floor() as usize).min(wanted_rows)
}

fn visible_row_count(entry_count: usize, wanted: usize, space: usize) -> usize {
    if entry_count == 0 {
        0
    } else {
        entry_count.min(wanted).min(space).max(1)
    }
}

/// Clamp anchor inside `window` and pick an integer row count so list height is exactly `list_rows * row_h`.
fn dir_picker_popup_geom(
    anchor: Pos2,
    window: Rect,
    grows_down: bool,
    entry_count: usize,
    chrome_h: f32,
) -> DirPickerPopupGeom {
    let mut x = anchor.x;
    if x + WIDTH > window.right() {
        x = window.right() - WIDTH;
    }
    x = x.max(window.left());

    if grows_down {
        let mut y = anchor.y;
        let space = full_rows_that_fit(window.bottom() - y, chrome_h, ROW_H, WANTED_ROWS).max(1);
        let mut list_rows = visible_row_count(entry_count, WANTED_ROWS, space);
        let popup_h = chrome_h + list_rows as f32 * ROW_H;
        if y + popup_h > window.bottom() {
            y = (window.bottom() - popup_h).max(window.top());
            let space = full_rows_that_fit(window.bottom() - y, chrome_h, ROW_H, WANTED_ROWS).max(1);
            list_rows = visible_row_count(entry_count, WANTED_ROWS, space);
        }
        DirPickerPopupGeom {
            anchor: Pos2::new(x, y),
            list_rows,
        }
    } else {
        let mut y = anchor.y;
        let space = full_rows_that_fit(y - window.top(), chrome_h, ROW_H, WANTED_ROWS).max(1);
        let mut list_rows = visible_row_count(entry_count, WANTED_ROWS, space);
        let popup_h = chrome_h + list_rows as f32 * ROW_H;
        if y - popup_h < window.top() {
            y = window.top() + popup_h;
            let space = full_rows_that_fit(y - window.top(), chrome_h, ROW_H, WANTED_ROWS).max(1);
            list_rows = visible_row_count(entry_count, WANTED_ROWS, space);
        }
        DirPickerPopupGeom {
            anchor: Pos2::new(x, y),
            list_rows,
        }
    }
}

fn prime_popup_area_size(ctx: &egui::Context, area_id: egui::Id, size: Vec2, forget: bool) {
    let layer_id = egui::LayerId::new(egui::Order::Foreground, area_id);
    let mut state = egui::AreaState::load(ctx, area_id).unwrap_or_default();
    if forget || state.size != Some(size) {
        state.size = Some(size);
        ctx.memory_mut(|m| m.areas_mut().set_state(layer_id, state));
    }
}

/// Keep a footer popup fully on screen when it would cross the top edge.
pub(crate) fn clamp_footer_popup_anchor(ctx: &egui::Context, anchor: Pos2) -> Pos2 {
    let top = ctx.content_rect().top();
    let y = anchor.y.max(top + footer_popup_max_height());
    Pos2::new(anchor.x, y)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    name: String,
    is_dir: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Parent,
    Entry(usize),
}

#[derive(Default)]
pub struct DirPicker {
    dir: Option<PathBuf>,
    entries: Vec<Entry>,
    query: String,
    /// Index into the visible rows.
    selected: usize,
    /// Pointer was on "Open here" last frame; hides the selected row's fill.
    open_here_hovered: bool,
    just_opened: bool,
    /// Lists folders only (new session in folder); footer still shows greyed files.
    folders_only: bool,
    /// Folder rows navigate. Ctrl+Enter, "Open here", or the menu starts a session.
    new_session: bool,
    forget_popup_size: bool,
    /// `dir` changed; `show` starts the listing thread (it has the `Context` for the repaint).
    list_wanted: bool,
    listing: Option<std::sync::mpsc::Receiver<Vec<Entry>>>,
}

/// Folders first, then files, each sorted case-insensitively; dot entries hidden like Warp.
fn list(dir: &Path, folders_only: bool) -> Vec<Entry> {
    let mut entries: Vec<Entry> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(Result::ok)
                .map(|e| Entry {
                    name: e.file_name().to_string_lossy().into_owned(),
                    is_dir: e.file_type().is_ok_and(|t| t.is_dir()),
                })
                .filter(|e| !e.name.starts_with('.') && (!folders_only || e.is_dir))
                .collect()
        })
        .unwrap_or_default();
    entries.sort_by_key(|e| (!e.is_dir, e.name.to_lowercase()));
    entries
}

/// ".." while there is a parent and nothing typed, then every entry matching the query.
fn visible_rows(entries: &[Entry], has_parent: bool, query: &str) -> Vec<Row> {
    let q = query.trim().to_lowercase();
    let parent = (has_parent && q.is_empty()).then_some(Row::Parent);
    parent
        .into_iter()
        .chain(entries.iter().enumerate().filter(|(_, e)| e.name.to_lowercase().contains(&q)).map(|(i, _)| Row::Entry(i)))
        .collect()
}

/// Path to show, whether a picker click may type another `cd`, and whether to drop `pending`.
/// `pending` is (target, directory from before the cd, how long ago). The second only re-enables
/// clicks; the target stays shown until the shell reports it or some other directory.
pub fn cwd_follow(reported: &Path, pending: Option<(&Path, &Path, Duration)>) -> (PathBuf, bool, bool) {
    let Some((target, origin, elapsed)) = pending else {
        return (reported.to_path_buf(), true, false);
    };
    if reported == target {
        return (target.to_path_buf(), true, true);
    }
    if reported != origin {
        return (reported.to_path_buf(), true, true);
    }
    if elapsed < Duration::from_secs(1) {
        return (target.to_path_buf(), false, false);
    }
    (target.to_path_buf(), true, false)
}

fn selectable(row: Row, entries: &[Entry]) -> bool {
    match row {
        Row::Parent => true,
        Row::Entry(i) => entries[i].is_dir,
    }
}

/// Moves the selection by `delta` rows, skipping files; stays put at either end.
fn step(rows: &[Row], entries: &[Entry], selected: usize, delta: isize) -> usize {
    let mut i = selected as isize;
    loop {
        i += delta;
        if i < 0 || i >= rows.len() as isize {
            return selected;
        }
        if selectable(rows[i as usize], entries) {
            return i as usize;
        }
    }
}

/// While the pointer is on "Open here", the keyboard-selected row stays unlit so
/// two things never look selected at once.
fn row_shown_selected(is_selected: bool, open_here_hovered: bool) -> bool {
    is_selected && !open_here_hovered
}

/// First selectable row, so Enter right after typing picks the best match.
fn first_selectable(rows: &[Row], entries: &[Entry]) -> usize {
    rows.iter().position(|&r| selectable(r, entries)).unwrap_or(0)
}

impl DirPicker {
    pub fn is_open(&self) -> bool {
        self.dir.is_some()
    }

    pub fn close(&mut self) {
        self.dir = None;
        self.new_session = false;
        self.folders_only = false;
        self.open_here_hovered = false;
    }

    pub fn toggle(&mut self, cwd: &Path) {
        self.open_here_hovered = false;
        if self.is_open() {
            self.dir = None;
            self.new_session = false;
            self.folders_only = false;
            return;
        }
        self.new_session = false;
        self.folders_only = false;
        self.open_dir(cwd.to_path_buf());
        self.just_opened = true;
    }

    /// Clears the rows and queues a listing of `dir` for `show`.
    fn open_dir(&mut self, dir: PathBuf) {
        self.entries.clear();
        self.selected = 0;
        self.listing = None;
        self.list_wanted = true;
        self.dir = Some(dir);
        self.query.clear();
        self.forget_popup_size = true;
    }

    /// Starts a queued listing, and swaps the rows in once the thread has read the folder.
    fn pump_listing(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.list_wanted) {
            if let Some(dir) = self.dir.clone() {
                let (tx, rx) = std::sync::mpsc::channel();
                let ctx = ctx.clone();
                let folders_only = self.folders_only;
                let spawned = std::thread::Builder::new().name("dir-picker-list".into()).spawn(move || {
                    if tx.send(list(&dir, folders_only)).is_ok() {
                        ctx.request_repaint();
                    }
                });
                match spawned {
                    Ok(_) => self.listing = Some(rx),
                    Err(e) => log::warn!("dir picker listing thread failed to start: {e}"),
                }
            }
        }
        let Some(rx) = &self.listing else {
            return;
        };
        match rx.try_recv() {
            Ok(entries) => {
                self.entries = entries;
                self.listing = None;
                let has_parent = self.dir.as_ref().and_then(|d| d.parent()).is_some();
                let rows = visible_rows(&self.entries, has_parent, &self.query);
                self.selected = first_selectable(&rows, &self.entries);
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.listing = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Opens below the sidebar folder button; toggles closed when clicked again.
    pub fn toggle_new_session(&mut self) {
        self.open_here_hovered = false;
        if self.is_open() && self.new_session {
            self.dir = None;
            self.new_session = false;
            self.folders_only = false;
            return;
        }
        self.new_session = true;
        self.folders_only = true;
        self.open_dir(PathBuf::from(r"C:\"));
        self.just_opened = true;
    }

    /// Draws the popup at `anchor` (footer: bottom-left above the chip; new session: top-left below the button).
    /// Footer: a directory to cd into. New session: a spawn, or `None` while navigating folders.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        anchor: egui::Pos2,
        dismiss_rect: Rect,
        external_cwd: Option<&Path>,
        launcher_names: &[&str],
        lang: Language,
    ) -> Option<DirPickerChoice> {
        if !self.new_session {
            if let Some(cwd) = external_cwd {
                if self.dir.as_deref().is_some_and(|d| d != cwd) {
                    self.open_dir(cwd.to_path_buf());
                }
            }
        }
        self.pump_listing(ctx);
        let dir = self.dir.clone()?;
        let rows = visible_rows(&self.entries, dir.parent().is_some(), &self.query);
        let new_session = self.new_session;
        let (up, down, enter, ctrl_enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, EKey::ArrowUp),
                i.consume_key(Modifiers::NONE, EKey::ArrowDown),
                i.consume_key(Modifiers::NONE, EKey::Enter),
                new_session && i.consume_key(Modifiers::CTRL, EKey::Enter),
                i.consume_key(Modifiers::NONE, EKey::Escape),
            )
        });
        let mut scroll_to = None;
        if up {
            self.selected = step(&rows, &self.entries, self.selected, -1);
            scroll_to = Some(self.selected);
        }
        if down {
            self.selected = step(&rows, &self.entries, self.selected, 1);
            scroll_to = Some(self.selected);
        }
        let mut chosen = None;
        let mut spawn = None;
        if new_session {
            match session_key_action(enter || ctrl_enter, ctrl_enter) {
                Some(SessionKeyAction::Navigate) => {
                    chosen = rows.get(self.selected).copied().filter(|&r| selectable(r, &self.entries));
                }
                Some(SessionKeyAction::NewTerminal) => {
                    if let Some(row) = rows.get(self.selected).copied().filter(|&r| selectable(r, &self.entries)) {
                        let path = row_path(&dir, row, &self.entries);
                        spawn = Some(FileTreeSpawn::NewTerminal(new_session_cwd(&dir, Some(&path))));
                    }
                }
                None => {}
            }
        } else if enter {
            chosen = rows.get(self.selected).copied().filter(|&r| selectable(r, &self.entries));
        }

        let (pivot, area_id) = if self.new_session {
            (Align2::LEFT_TOP, egui::Id::unique("new_session_dir_picker"))
        } else {
            (Align2::LEFT_BOTTOM, egui::Id::unique("footer_dir_picker"))
        };
        let window = ctx.viewport_rect();
        let chrome = if self.new_session {
            popup_chrome_height() + session_picker_extra()
        } else {
            popup_chrome_height()
        };
        let entry_count = rows.len();
        let geom = if self.new_session {
            dir_picker_popup_geom(anchor, window, true, entry_count, chrome)
        } else {
            let anchor = clamp_footer_popup_anchor(ctx, anchor);
            dir_picker_popup_geom(anchor, window, false, entry_count, chrome)
        };
        let list_rows = geom.list_rows;
        let anchor = geom.anchor;
        let scroll_h = ROW_H * list_rows as f32;
        let popup_size = Vec2::new(WIDTH, chrome + scroll_h);
        let forget = std::mem::take(&mut self.forget_popup_size);
        prime_popup_area_size(ctx, area_id, popup_size, forget);
        let area = egui::Area::new(area_id)
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(anchor)
            .default_size(popup_size)
            .show(ctx, |ui| {
                ui_theme::popup_chrome_frame()
                    .show(ui, |ui| {
                        ui_theme::apply_popup_open_anim_up(ui, area_id);
                        ui.set_width(WIDTH);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        if self.new_session {
                            session_path_header(ui, &dir, launcher_names, &mut spawn, lang);
                        }
                        let before = self.query.clone();
                        let edit = egui::TextEdit::singleline(&mut self.query)
                            .hint_text(t(lang, Key::SearchDirs))
                            .font(FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional))
                            .text_color(ui_theme::TEXT)
                            .frame(Frame::NONE)
                            .margin(Vec2::new(8.0, 6.0))
                            .desired_width(f32::INFINITY);
                        let resp = ui.add(edit);
                        if std::mem::take(&mut self.just_opened) {
                            resp.request_focus();
                        }
                        if self.query != before {
                            let rows = visible_rows(&self.entries, dir.parent().is_some(), &self.query);
                            self.selected = first_selectable(&rows, &self.entries);
                            scroll_to = Some(self.selected);
                        }
                        let rows = visible_rows(&self.entries, dir.parent().is_some(), &self.query);
                        let (line, _) = ui.allocate_exact_size(Vec2::new(WIDTH, 5.0), Sense::hover());
                        ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0, ui_theme::CHIP_BORDER));
                        egui::ScrollArea::vertical()
                            .max_height(scroll_h)
                            .min_scrolled_height(scroll_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (i, &row) in rows.iter().enumerate() {
                                    if let Some(hit) = self.row(ui, i, row, scroll_to == Some(i), launcher_names, &mut spawn, lang) {
                                        chosen = Some(hit);
                                    }
                                }
                                if self.listing.is_some() {
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(WIDTH, ROW_H), Sense::hover());
                                    ui.painter().text(
                                        egui::pos2(rect.left() + 28.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        "\u{2026}",
                                        FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional),
                                        ui_theme::TEXT_FAINT,
                                    );
                                }
                            });
                        if self.new_session {
                            self.open_here_hovered = session_open_here(ui, &dir, &mut spawn, lang);
                            session_hint(ui, lang);
                        }
                    });
            });

        let clicked_away = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !dismiss_rect.contains(p))
        });
        if esc || clicked_away {
            self.dir = None;
            self.new_session = false;
            self.folders_only = false;
        }
        if let Some(spawn) = spawn {
            self.close();
            return Some(DirPickerChoice::Spawn(spawn));
        }
        if self.new_session {
            if let Some(row) = chosen {
                let next = match row {
                    Row::Parent => dir.parent().unwrap_or(&dir).to_path_buf(),
                    Row::Entry(i) => dir.join(&self.entries[i].name),
                };
                self.open_dir(next);
                return None;
            }
            return None;
        }
        chosen.map(|row| {
            let path = match row {
                Row::Parent => dir.parent().unwrap_or(&dir).to_path_buf(),
                Row::Entry(i) => dir.join(&self.entries[i].name),
            };
            DirPickerChoice::Cd(path)
        })
    }

    /// One row; returns it when clicked or double-clicked.
    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        row: Row,
        scroll_here: bool,
        launcher_names: &[&str],
        spawn: &mut Option<FileTreeSpawn>,
        lang: Language,
    ) -> Option<Row> {
        let can_pick = selectable(row, &self.entries);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(WIDTH, ROW_H), Sense::click());
        if self.new_session {
            if let Some(dir) = self.dir.clone() {
                let path = new_session_cwd(&dir, Some(&row_path(&dir, row, &self.entries)));
                let _ = ui_theme::show_context_menu(&resp, |ui| {
                    let mut open = None;
                    tree_context_menu(ui, &path, true, launcher_names, &mut open, spawn, lang);
                });
            }
        }
        if can_pick && resp.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
            self.selected = i;
        }
        let on = row_shown_selected(can_pick && i == self.selected, self.open_here_hovered);
        if on {
            ui.painter().rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_KBD), ui_theme::SURFACE_2);
            if scroll_here {
                resp.scroll_to_me(None);
            }
        }
        let (icon, name, color) = match row {
            Row::Parent => ("\u{2191}".to_owned(), ".. (Parent Directory)".to_owned(), ui_theme::TEXT_MUTED),
            Row::Entry(e) => {
                let entry = &self.entries[e];
                let icon = if entry.is_dir { Icon::Folder } else { Icon::File };
                let color = if entry.is_dir { ui_theme::TEXT } else { ui_theme::TEXT_FAINT };
                (icon.codepoint().to_string(), entry.name.clone(), color)
            }
        };
        let color = if on { Color32::WHITE } else { color };
        let icon_font = match row {
            Row::Parent => FontId::new(12.0, FontFamily::Proportional),
            Row::Entry(_) => FontId::new(12.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
        };
        let painter = ui.painter().with_clip_rect(rect);
        painter.text(egui::pos2(rect.left() + 14.0, rect.center().y), Align2::CENTER_CENTER, icon, icon_font, color);
        painter.text(
            egui::pos2(rect.left() + 28.0, rect.center().y),
            Align2::LEFT_CENTER,
            name,
            FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional),
            color,
        );
        (can_pick && (resp.clicked() || resp.double_clicked())).then_some(row)
    }
}

fn row_path(dir: &Path, row: Row, entries: &[Entry]) -> PathBuf {
    match row {
        Row::Parent => dir.parent().map(Path::to_path_buf).unwrap_or_else(|| dir.to_path_buf()),
        Row::Entry(i) => dir.join(&entries[i].name),
    }
}

fn session_path_header(ui: &mut egui::Ui, dir: &Path, launcher_names: &[&str], spawn: &mut Option<FileTreeSpawn>, lang: Language) {
    let cwd = new_session_cwd(dir, None);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(WIDTH, ROW_H), Sense::click());
    let _ = ui_theme::show_context_menu(&resp, |ui| {
        let mut open = None;
        tree_context_menu(ui, &cwd, true, launcher_names, &mut open, spawn, lang);
    });
    let painter = ui.painter().with_clip_rect(rect);
    painter.text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        cwd.display().to_string(),
        FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional),
        ui_theme::TEXT,
    );
}

fn session_open_here(ui: &mut egui::Ui, dir: &Path, spawn: &mut Option<FileTreeSpawn>, lang: Language) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(WIDTH, ROW_H), Sense::click());
    let fill = if resp.hovered() { ui_theme::ROW_HOVER } else { ui_theme::BG };
    ui.painter().rect(
        rect.shrink(1.0),
        CornerRadius::same(ui_theme::RADIUS_ROW),
        fill,
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        t(lang, Key::OpenHere),
        FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional),
        ui_theme::TEXT,
    );
    if resp.clicked() {
        *spawn = Some(FileTreeSpawn::NewTerminal(new_session_cwd(dir, None)));
    }
    resp.hovered()
}

fn session_hint(ui: &mut egui::Ui, lang: Language) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(WIDTH, HINT_H), Sense::hover());
    ui.painter().with_clip_rect(rect).text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        t(lang, Key::DirHint),
        FontId::new(10.0, FontFamily::Proportional),
        ui_theme::TEXT_MUTED,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, is_dir: bool) -> Entry {
        Entry { name: name.into(), is_dir }
    }

    #[test]
    fn enter_opens_the_folder_and_ctrl_enter_starts_a_terminal() {
        assert_eq!(session_key_action(false, false), None);
        assert_eq!(session_key_action(false, true), None);
        assert_eq!(session_key_action(true, false), Some(SessionKeyAction::Navigate));
        assert_eq!(session_key_action(true, true), Some(SessionKeyAction::NewTerminal));
    }

    #[test]
    fn pending_cd_stays_on_the_target_until_the_shell_reports() {
        let here = Path::new(r"C:\Programacion\Terminal");
        let parent = Path::new(r"C:\Programacion");
        let elsewhere = Path::new(r"C:\Other");
        let pending = |elapsed| Some((parent, here, elapsed));
        assert_eq!(cwd_follow(here, None), (here.into(), true, false));
        assert_eq!(cwd_follow(parent, pending(Duration::from_millis(10))), (parent.into(), true, true));
        assert_eq!(cwd_follow(elsewhere, pending(Duration::from_millis(10))), (elsewhere.into(), true, true));
        assert_eq!(cwd_follow(here, pending(Duration::from_millis(999))), (parent.into(), false, false));
        assert_eq!(cwd_follow(here, pending(Duration::from_secs(1))), (parent.into(), true, false));
    }

    #[test]
    fn parent_first_then_matches_and_typing_hides_the_parent() {
        let entries = [e("assets", true), e("docs", true), e("AGENTS.md", false)];
        assert_eq!(
            visible_rows(&entries, true, ""),
            vec![Row::Parent, Row::Entry(0), Row::Entry(1), Row::Entry(2)]
        );
        assert_eq!(visible_rows(&entries, true, "DO"), vec![Row::Entry(1)], "case-insensitive filter");
        assert_eq!(visible_rows(&entries, false, ""), vec![Row::Entry(0), Row::Entry(1), Row::Entry(2)], "drive root");
    }

    #[test]
    fn arrows_skip_files_and_stop_at_the_ends() {
        let entries = [e("src", true), e("Cargo.toml", false), e("README.md", false), e("zeta", true)];
        let rows = [Row::Parent, Row::Entry(1), Row::Entry(0), Row::Entry(2), Row::Entry(3)];
        assert_eq!(step(&rows, &entries, 0, 1), 2, "file row skipped");
        assert_eq!(step(&rows, &entries, 2, 1), 4);
        assert_eq!(step(&rows, &entries, 4, 1), 4, "end");
        assert_eq!(step(&rows, &entries, 0, -1), 0, "start");
        assert_eq!(first_selectable(&[Row::Entry(1), Row::Entry(3)], &entries), 1);
    }

    #[test]
    fn selected_row_hides_while_the_pointer_is_on_open_here() {
        assert!(row_shown_selected(true, false));
        assert!(!row_shown_selected(true, true), "Open here hovered: no row stays lit behind it");
        assert!(!row_shown_selected(false, false));
        assert!(!row_shown_selected(false, true));
    }

    #[test]
    fn popup_geom_fits_rows_and_stays_inside_the_window() {
        assert_eq!(visible_row_count(0, WANTED_ROWS, WANTED_ROWS), 0);
        assert_eq!(visible_row_count(2, WANTED_ROWS, WANTED_ROWS), 2);
        assert_eq!(visible_row_count(32, WANTED_ROWS, WANTED_ROWS), WANTED_ROWS);
        assert_eq!(visible_row_count(32, WANTED_ROWS, 3), 3);

        let chrome = popup_chrome_height();
        // (window w, window h, anchor, grows down, entries)
        let cases = [
            (800.0, 600.0, Pos2::new(100.0, 100.0), true, 32), // room for every wanted row
            (800.0, 600.0, Pos2::new(100.0, 100.0), true, 2),  // capped to entry count
            (400.0, 600.0, Pos2::new(80.0, 100.0), true, 32),  // right overflow clamps x
            (800.0, 200.0, Pos2::new(50.0, 150.0), true, 32),  // bottom overflow: fewer rows
            (500.0, 120.0, Pos2::new(20.0, 20.0), true, 32),   // short window: whole rows only
            (800.0, 400.0, Pos2::new(200.0, 380.0), false, 32), // grows up from the footer
        ];
        for (w, h, at, down, n) in cases {
            let window = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
            let g = dir_picker_popup_geom(at, window, down, n, chrome);
            let popup_h = chrome + g.list_rows as f32 * ROW_H;
            let room = if down { window.bottom() - g.anchor.y } else { g.anchor.y - window.top() };
            let fit = full_rows_that_fit(room, chrome, ROW_H, WANTED_ROWS).max(1);
            assert_eq!(g.list_rows, visible_row_count(n, WANTED_ROWS, fit), "{w}x{h} {at:?}");
            assert!(popup_h <= room + 0.01, "{w}x{h} {at:?} overflows");
            assert!(g.anchor.x + WIDTH <= window.right() + 0.01, "{w}x{h} {at:?} right edge");
        }
        let full = dir_picker_popup_geom(Pos2::new(100.0, 100.0), Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)), true, 32, chrome);
        assert_eq!((full.list_rows, full.anchor), (WANTED_ROWS, Pos2::new(100.0, 100.0)));
    }

    #[test]
    fn listing_puts_folders_first_and_hides_dot_entries() {
        let dir = std::env::temp_dir().join(format!("ankar-dirpick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["b", "A", ".git"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["a.txt", ".env"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        assert_eq!(list(&dir, false), vec![e("A", true), e("b", true), e("a.txt", false)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
