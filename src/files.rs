use crate::i18n::{self, t, Key, Language};
use crate::ui_theme::{self, Icon};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Key as EKey, Modifiers, Rect, Sense, Ui, Vec2};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Style as SynStyle, ThemeSet};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PREVIEW_DIM: u32 = 2048;
const MAX_FILE_LINES: usize = 5000;
const CONTENT_FONT_SIZE: f32 = 12.0;

#[derive(Clone)]
struct DirEntryInfo {
    path: PathBuf,
    name: String,
    is_dir: bool,
    /// Dot-prefixed or Windows FILE_ATTRIBUTE_HIDDEN.
    hidden: bool,
    /// Gitignored or conventionally ignored: still listed, painted italic and muted.
    ignored: bool,
}

/// Folder listings for the tree. Folders not read yet are listed on a thread.
#[derive(Default)]
struct DirCache {
    ready: HashMap<PathBuf, Vec<DirEntryInfo>>,
    pending: HashMap<PathBuf, Receiver<Vec<DirEntryInfo>>>,
}

impl DirCache {
    fn clear(&mut self) {
        self.ready.clear();
        self.pending.clear();
    }

    fn is_empty(&self) -> bool {
        self.ready.is_empty() && self.pending.is_empty()
    }

    /// `None` while `dir` is still being read; the thread repaints when it lands.
    fn get(&mut self, dir: &Path, ctx: &egui::Context) -> Option<Vec<DirEntryInfo>> {
        if let Some(items) = self.ready.get(dir) {
            return Some(items.clone());
        }
        if let Some(rx) = self.pending.get(dir) {
            return match rx.try_recv() {
                Ok(items) => {
                    self.pending.remove(dir);
                    self.ready.insert(dir.to_path_buf(), items.clone());
                    Some(items)
                }
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    self.pending.remove(dir);
                    self.ready.insert(dir.to_path_buf(), Vec::new());
                    Some(Vec::new())
                }
            };
        }
        let (tx, rx) = mpsc::channel();
        let owned = dir.to_path_buf();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("file-tree-list".into()).spawn(move || {
            if tx.send(list_dir(&owned)).is_ok() {
                ctx.request_repaint();
            }
        });
        match spawned {
            Ok(_) => {
                self.pending.insert(dir.to_path_buf(), rx);
                None
            }
            Err(e) => {
                log::warn!("file tree listing thread failed to start: {e}");
                let items = list_dir(dir);
                self.ready.insert(dir.to_path_buf(), items.clone());
                Some(items)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum BinaryKind {
    Image(&'static str),
    Document(&'static str),
    Archive(&'static str),
    Database(&'static str),
    Executable(&'static str),
    Font(&'static str),
    Media(&'static str),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BinaryInfo {
    kind: BinaryKind,
    extension: Option<String>,
    file_size: u64,
    dimensions: Option<(u32, u32)>,
}

struct DecodedImage {
    info: BinaryInfo,
    pending: Option<egui::ColorImage>,
    texture: Option<egui::TextureHandle>,
}

struct HighlightedText {
    lines: Vec<Arc<LayoutJob>>,
    max_cols: usize,
}

#[derive(Default)]
enum FileContent {
    #[default]
    Empty,
    Loading,
    Ready(HighlightedText),
    Image(DecodedImage),
    Binary(BinaryInfo),
    Error(String),
}

struct LoadResult {
    generation: u64,
    content: FileContent,
}

pub struct FileViewer {
    pub root: Option<PathBuf>,
    /// Active tab cwd last seen by `sync_shell_cwd` (for the tab-folder control).
    synced_cwd: Option<PathBuf>,
    synced_tab_id: Option<u64>,
    files_panel_visible: bool,
    pub open_file: Option<PathBuf>,
    document_title: Option<String>,
    content: FileContent,
    /// Bumped on every load so results for a file the user already left are dropped.
    generation: u64,
    load_rx: Option<Receiver<LoadResult>>,
    dir_cache: DirCache,
    expanded: HashSet<PathBuf>,
    /// Tab and terminal pane hosting this viewer.
    pub host: Option<(u64, u64)>,
    pub pane_open: bool,
    pub maximized: bool,
    /// Terminal share of the width while the pane is open.
    pub pane_ratio: f32,
    /// Last click landed in the viewer: Esc closes it instead of reaching the terminal.
    pub pane_focused: bool,
    /// A file was picked in the tree this frame: the pane moves to the active tab.
    pub just_opened: bool,
    focus_id: Option<egui::Id>,
    scroll_id: Option<egui::Id>,
    /// 1-based line to scroll to once the text is ready.
    jump_line: Option<u32>,
    /// 1-based line tinted while this file stays open.
    highlight_line: Option<u32>,
    /// `input.time` when the jump highlight should finish fading out.
    highlight_deadline: f64,
    /// Resolved viewer font size (0 → use terminal size from [`sync_viewer_font`]).
    viewer_font_px: f32,
    show_hidden_files: bool,
    show_line_numbers: bool,
    word_wrap: bool,
    open_files_in: crate::config::OpenFilesIn,
    files_custom_editor: String,
    syntax_theme: String,
    language: Language,
}

impl Default for FileViewer {
    fn default() -> Self {
        Self {
            root: None,
            synced_cwd: None,
            synced_tab_id: None,
            files_panel_visible: false,
            open_file: None,
            document_title: None,
            content: FileContent::Empty,
            generation: 0,
            load_rx: None,
            dir_cache: DirCache::default(),
            expanded: HashSet::new(),
            host: None,
            pane_open: false,
            maximized: false,
            pane_ratio: 0.5,
            pane_focused: false,
            just_opened: false,
            focus_id: None,
            scroll_id: None,
            jump_line: None,
            highlight_line: None,
            highlight_deadline: 0.0,
            viewer_font_px: 0.0,
            show_hidden_files: true,
            show_line_numbers: true,
            word_wrap: false,
            open_files_in: crate::config::OpenFilesIn::AnkarViewer,
            files_custom_editor: String::new(),
            syntax_theme: "base16-ocean.dark".into(),
            language: Language::En,
        }
    }
}

#[cfg(debug_assertions)]
impl FileViewer {
    /// Syntaxes are loaded on the highlight thread and dropped before the lines are sent.
    pub fn syntect_loaded(&self) -> bool {
        false
    }
}

impl FileViewer {
    pub fn sync_config(&mut self, ctx: &egui::Context, config: &crate::config::Config) {
        let prev_font = self.content_font_size();
        self.sync_viewer_font(config.viewer_font_size, config.font_size);
        let next_font = self.content_font_size();
        if (next_font - prev_font).abs() > f32::EPSILON {
            if let FileContent::Ready(text) = &mut self.content {
                rescale_highlighted_text(text, next_font);
            }
        }
        self.show_hidden_files = config.show_hidden_files;
        self.show_line_numbers = config.show_line_numbers;
        self.word_wrap = config.word_wrap;
        self.open_files_in = config.open_files_in;
        self.language = config.language;
        if self.files_custom_editor != config.files_custom_editor {
            self.files_custom_editor.clone_from(&config.files_custom_editor);
        }
        if self.syntax_theme != config.syntax_theme {
            self.syntax_theme.clone_from(&config.syntax_theme);
            if self.pane_open {
                if let Some(path) = self.open_file.clone() {
                    self.open_path(ctx, path);
                }
            }
        }
    }

    pub fn sync_viewer_font(&mut self, viewer_font_size: f32, terminal_font_size: f32) {
        self.viewer_font_px =
            crate::settings_logic::viewer_font_size_px(viewer_font_size, terminal_font_size);
    }

    fn content_font_size(&self) -> f32 {
        if self.viewer_font_px > 0.0 {
            self.viewer_font_px
        } else {
            CONTENT_FONT_SIZE
        }
    }

    /// Follow the active tab cwd when the Files panel opens, the tab changes, or cwd changes.
    pub fn sync_shell_cwd(&mut self, tab_id: Option<u64>, cwd: Option<PathBuf>, panel_visible: bool) {
        let opened = panel_visible && !self.files_panel_visible;
        self.files_panel_visible = panel_visible;
        let tab_changed = self.synced_tab_id != tab_id;
        let cwd_changed = self.synced_cwd != cwd;
        if cwd_changed {
            self.synced_cwd = cwd.clone();
        }
        if tab_changed {
            self.synced_tab_id = tab_id;
        }
        if panel_visible && (opened || tab_changed || cwd_changed) {
            self.set_root(cwd);
        }
    }

    fn set_root(&mut self, root: Option<PathBuf>) {
        let root = root.or_else(dirs::home_dir);
        if self.root != root {
            self.root = root;
            self.dir_cache.clear();
        }
    }

    /// Free the highlighted lines while neither the tree nor the pane is shown.
    pub fn release(&mut self) {
        if self.pane_open {
            return;
        }
        if self.load_rx.is_none()
            && matches!(self.content, FileContent::Empty)
            && self.dir_cache.is_empty()
        {
            return;
        }
        // Re-read directories when the panel opens again.
        self.dir_cache.clear();
        self.cancel_load();
        if let FileContent::Ready(text) = &mut self.content {
            text.lines.clear();
            text.lines.shrink_to_fit();
        }
        self.content = FileContent::Empty;
    }

    fn cancel_load(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.load_rx = None;
    }

    fn open_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.cancel_load();
        let generation = self.generation;
        let (tx, rx) = mpsc::channel();
        self.load_rx = Some(rx);
        self.content = FileContent::Loading;
        self.open_file = Some(path.clone());
        self.document_title = None;
        self.scroll_id = None;
        let ctx = ctx.clone();
        let theme_name = self.syntax_theme.clone();
        let font_size = self.content_font_size();
        std::thread::spawn(move || {
            let content = load_file_content(&path, &theme_name, font_size);
            if tx.send(LoadResult { generation, content }).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn poll_load(&mut self) {
        let Some(rx) = &self.load_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.load_rx = None;
                if result.generation == self.generation {
                    let mut content = result.content;
                    if let FileContent::Ready(text) = &mut content {
                        rescale_highlighted_text(text, self.content_font_size());
                    }
                    self.content = content;
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.load_rx = None;
                self.content = FileContent::Error("Failed to read file.".into());
            }
        }
    }

    pub fn go_parent(&mut self) {
        if let Some(root) = self.root.clone() {
            if let Some(parent) = root.parent() {
                self.set_root(Some(parent.to_path_buf()));
            }
        }
    }

    pub fn go_home(&mut self) {
        self.set_root(dirs::home_dir());
    }

    pub fn go_tab_cwd(&mut self) {
        self.set_root(self.synced_cwd.clone());
    }

    /// Draw the tree. A clicked file opens in the viewer pane. A context-menu spawn
    /// (new terminal or one configured launcher) is returned for the sidebar to run.
    pub fn draw(&mut self, ui: &mut Ui, launcher_names: &[&str], lang: Language) -> Option<FileTreeSpawn> {
        // Just the path, truncated; the close X lives in the sidebar's header row.
        let (header, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
        if let Some(root) = &self.root {
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(header)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.add(
                        egui::Label::new(ui_theme::text_sub(root.display().to_string()))
                            .truncate(),
                    );
                },
            );
        }
        let (sep, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(sep, 0.0, ui_theme::BORDER);
        ui.add_space(4.0);

        let Some(root) = self.root.clone() else {
            ui.label(ui_theme::text_sub(t(lang, Key::NoHomeFolder)));
            return None;
        };

        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new("↑")
                            .size(ui_theme::SIZE_TITLE)
                            .color(ui_theme::TEXT_MUTED),
                    )
                    .frame(false),
                )
                .on_hover_text(t(lang, Key::Parent))
                .clicked()
            {
                self.go_parent();
            }
            if ui
                .add(egui::Button::new(ui_theme::icon(Icon::Folder, 14.0, ui_theme::TEXT_MUTED)).frame(false))
                .on_hover_text(t(lang, Key::Home))
                .clicked()
            {
                self.go_home();
            }
            if ui
                .add(egui::Button::new(ui_theme::icon(Icon::Terminal, 14.0, ui_theme::TEXT_MUTED)).frame(false))
                .on_hover_text(t(lang, Key::CurrentTabFolder))
                .clicked()
            {
                self.go_tab_cwd();
            }
            // Inter has no ↻; Hack (monospace) does.
            if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new("↻")
                            .font(FontId::monospace(ui_theme::SIZE_TITLE))
                            .color(ui_theme::TEXT_MUTED),
                    )
                    .frame(false),
                )
                .on_hover_text(t(lang, Key::Refresh))
                .clicked()
            {
                self.dir_cache.clear();
            }
        });

        let root = self.root.clone().unwrap_or(root);
        let mut clicked: Option<PathBuf> = None;
        let mut spawn: Option<FileTreeSpawn> = None;
        egui::ScrollArea::vertical()
            .id_salt("file_tree")
            .show(ui, |ui| {
                // Highlighted root row reads as the tree header.
                let root_name = root
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| root.display().to_string());
                let root_resp = tree_row(ui, None, Icon::Folder, &root_name, true, false);
                let _ = ui_theme::show_context_menu(&root_resp, |ui| {
                    tree_context_menu(ui, &root, true, launcher_names, &mut clicked, &mut spawn, lang);
                });
                ui.indent(("tree_root", &root), |ui| {
                    draw_tree(
                        ui,
                        &root,
                        self.open_file.as_ref(),
                        &mut clicked,
                        &mut spawn,
                        launcher_names,
                        &mut self.dir_cache,
                        &mut self.expanded,
                        self.show_hidden_files,
                        lang,
                    );
                });
            });

        if let Some(path) = clicked {
            self.open_clicked_file(ui.ctx(), path);
        }
        spawn
    }

    fn open_clicked_file(&mut self, ctx: &egui::Context, path: PathBuf) {
        match plan_file_open(self.open_files_in, &self.files_custom_editor, &path) {
            FileOpenTarget::AnkarViewer(p) => self.open_in_pane(ctx, p, None),
            FileOpenTarget::DefaultApp(p) => open_with_default_app(&p),
            FileOpenTarget::CustomEditor {
                program,
                args,
                path: p,
            } => {
                if let Err(e) = custom_editor_command(&program, &args, &p).spawn() {
                    log::warn!("open custom editor {program} {}: {e}", p.display());
                }
            }
        }
    }

    /// Shows `path` in the viewer pane (tree click, changes pane, or a Ctrl+Click file link).
    /// `line` is 1-based; `None` opens at the top.
    pub fn open_in_pane(&mut self, ctx: &egui::Context, path: PathBuf, line: Option<u32>) {
        self.pane_open = true;
        self.just_opened = true;
        let line = line.filter(|n| *n >= 1);
        self.jump_line = Some(line.unwrap_or(1));
        self.highlight_line = line;
        self.highlight_deadline = line
            .map(|_| ctx.input(|i| i.time) + 1.5)
            .unwrap_or(0.0);
        self.open_path(ctx, path);
    }

    pub fn open_text_in_pane(&mut self, ctx: &egui::Context, title: String, text: String) {
        self.pane_open = true;
        self.just_opened = true;
        self.cancel_load();
        self.open_file = None;
        self.document_title = Some(title);
        self.scroll_id = None;
        self.highlight_line = None;
        self.highlight_deadline = 0.0;
        self.content = FileContent::Loading;
        self.jump_line = Some(u32::MAX);
        let generation = self.generation;
        let (tx, rx) = mpsc::channel();
        self.load_rx = Some(rx);
        let ctx = ctx.clone();
        let font_size = self.content_font_size();
        std::thread::spawn(move || {
            let content = FileContent::Ready(plain_scrollback_content(&text, font_size));
            if tx.send(LoadResult { generation, content }).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    /// The read-only viewer pane: header (path, ⋮ menu, X) over line-numbered, highlighted text.
    pub fn draw_pane(&mut self, ui: &mut Ui, rect: Rect) -> PaneAction {
        self.poll_load();
        if matches!(self.content, FileContent::Empty) && self.load_rx.is_none() {
            if let Some(path) = self.open_file.clone() {
                self.open_path(ui.ctx(), path);
            }
        }
        let path = self.open_file.clone();
        let Some(title) = self.document_title.clone().or_else(|| {
            path.as_ref().map(|path| path.display().to_string())
        }) else {
            return PaneAction::Close;
        };
        let mut action = PaneAction::None;
        let highlight = self.highlight_line;
        let pending_jump = self.jump_line;
        let pane_id = ui.scope_id().with("viewer_pane");
        ui.interact(
            rect,
            pane_id,
            Sense::click().union(Sense::focusable_noninteractive()),
        );
        if let Some(p) = ui
            .input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten())
        {
            self.pane_focused = rect.contains(p);
        }
        self.focus_id = Some(pane_id);
        if self.pane_focused {
            ui.memory_mut(|m| m.request_focus(pane_id));
        }
        ui.painter().rect_filled(rect, 0.0, ui_theme::BG);

        let header = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 30.0));
        let painter = ui.painter().with_clip_rect(rect);
        painter.hline(header.x_range(), header.bottom() - 0.5, egui::Stroke::new(1.0, ui_theme::CHROME_DIVIDER));
        let close = Rect::from_center_size(egui::pos2(header.right() - 16.0, header.center().y), Vec2::splat(22.0));
        let menu = close.translate(Vec2::new(-26.0, 0.0));
        painter.text(
            egui::pos2(header.left() + 10.0, header.center().y),
            egui::Align2::LEFT_CENTER,
            ellipsize_start(&title, ((menu.left() - header.left() - 20.0) / 6.5) as usize),
            FontId::proportional(ui_theme::SIZE_UI),
            ui_theme::TEXT_MUTED,
        );

        let x = ui.interact(close, ui.scope_id().with("viewer_close"), Sense::click()).on_hover_text("Close (Esc)");
        icon_button(&painter, close, Icon::X, x.hovered());
        ui_theme::paint_focus_if_keyboard(ui.painter(), &x);
        if x.clicked() {
            action = PaneAction::Close;
        }
        let m = ui.interact(menu, ui.scope_id().with("viewer_menu"), Sense::click());
        if m.hovered() {
            painter.rect_filled(menu, egui::CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::HOVER);
        }
        ui_theme::paint_focus_if_keyboard(ui.painter(), &m);
        for dy in [-4.0, 0.0, 4.0] {
            painter.circle_filled(menu.center() + Vec2::new(0.0, dy), 1.3, ui_theme::TEXT_MUTED);
        }
        let lang = self.language;
        let gen = self.generation;
        let content_font_size = self.content_font_size();
        let _ = ui_theme::show_menu_popup(&m, |ui| {
            let label = match (self.maximized, lang) {
                (true, Language::Es) => "Restaurar panel",
                (true, Language::En) => "Restore pane",
                (false, Language::Es) => "Maximizar panel",
                (false, Language::En) => "Maximize pane",
            };
            if ui_theme::menu_row(ui, Some(Icon::Square), label, None, ui_theme::TEXT).clicked() {
                self.maximized = !self.maximized;
            }
            if let Some(path) = path.as_ref() {
                if ui_theme::menu_row(ui, Some(Icon::Copy), t(lang, Key::CopyPath), None, ui_theme::TEXT).clicked() {
                    ui.ctx().copy_text(path.display().to_string());
                }
                if ui_theme::menu_row(ui, Some(Icon::Folder), t(lang, Key::RevealExplorer), None, ui_theme::TEXT)
                    .clicked()
                {
                    reveal_in_explorer(path, false);
                }
            }
        });

        let body = Rect::from_min_max(egui::pos2(rect.left(), header.bottom()), rect.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink2(Vec2::new(6.0, 4.0))));
        match &mut self.content {
            FileContent::Empty | FileContent::Loading => {
                child.label(ui_theme::text_sub(t(lang, Key::LoadingEllipsis)));
            }
            FileContent::Error(msg) => {
                child.label(ui_theme::text_sub(msg.clone()));
            }
            FileContent::Image(img) => {
                if let Some(color_img) = img.pending.take() {
                    let tex = child.ctx().load_texture(
                        format!("ankar_viewer_img_{gen}"),
                        color_img,
                        egui::TextureOptions::LINEAR,
                    );
                    img.texture = Some(tex);
                }
                let area = child.max_rect();
                let meta = binary_metadata_line(&img.info, lang);
                let top_h = 26.0;
                let bar = Rect::from_min_size(area.min, Vec2::new(area.width(), top_h));
                let mut right_x = bar.right();
                let open_label = if lang == Language::Es { "Abrir" } else { "Open" };
                let reveal_label = if lang == Language::Es { "Explorador" } else { "Reveal" };
                if let Some(file_path) = path.as_ref() {
                    let rev_r = viewer_pill_button(&child, egui::pos2(right_x, bar.center().y), reveal_label, true, "img_reveal");
                    right_x = rev_r.rect.left() - 6.0;
                    if rev_r.clicked() {
                        reveal_in_explorer(file_path, false);
                    }
                    let open_r = viewer_pill_button(&child, egui::pos2(right_x, bar.center().y), open_label, true, "img_open");
                    right_x = open_r.rect.left() - 8.0;
                    if open_r.clicked() {
                        open_with_default_app(file_path);
                    }
                }
                let meta_max = (right_x - bar.left() - 4.0).max(0.0);
                let meta_font = FontId::proportional(ui_theme::SIZE_UI_SMALL);
                let meta_galley = child.fonts_mut(|f| f.layout_no_wrap(meta, meta_font, ui_theme::TEXT_MUTED));
                child
                    .painter()
                    .with_clip_rect(Rect::from_min_max(bar.min, egui::pos2(bar.left() + meta_max, bar.bottom())))
                    .galley(
                        egui::pos2(bar.left() + 4.0, bar.center().y - meta_galley.size().y * 0.5),
                        meta_galley,
                        ui_theme::TEXT_MUTED,
                    );
                let canvas = Rect::from_min_max(
                    egui::pos2(area.left() + 4.0, bar.bottom() + 6.0),
                    egui::pos2(area.right() - 4.0, area.bottom() - 4.0),
                );
                if canvas.width() > 4.0 && canvas.height() > 4.0 {
                    if let Some(tex) = img.texture.as_ref() {
                        let natural = tex.size_vec2();
                        let shown = fit_image_size(natural, canvas.size());
                        let img_rect = Rect::from_center_size(canvas.center(), shown);
                        child.painter().image(
                            tex.id(),
                            img_rect,
                            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        child.painter().rect_stroke(
                            img_rect,
                            egui::CornerRadius::ZERO,
                            egui::Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
                            egui::StrokeKind::Outside,
                        );
                    }
                }
            }
            FileContent::Binary(info) => {
                let area = child.max_rect();
                let card_w = (area.width() - 24.0).clamp(160.0, 360.0);
                let card_h = 176.0_f32.min((area.height() - 16.0).max(120.0));
                let card = Rect::from_center_size(area.center(), Vec2::new(card_w, card_h));
                let painter = child.painter().with_clip_rect(area);
                painter.rect_filled(card, egui::CornerRadius::same(ui_theme::RADIUS_CARD), ui_theme::BG);
                painter.rect_stroke(
                    card,
                    egui::CornerRadius::same(ui_theme::RADIUS_CARD),
                    egui::Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
                    egui::StrokeKind::Inside,
                );
                let cx = card.center().x;
                let mut y = card.top() + 26.0;
                painter.text(
                    egui::pos2(cx, y),
                    egui::Align2::CENTER_CENTER,
                    Icon::File.codepoint().to_string(),
                    FontId::new(22.0, egui::FontFamily::Name(ui_theme::FONT_ICONS.into())),
                    ui_theme::TEXT_MUTED,
                );
                y += 28.0;
                let title_text = binary_type_label(info, lang);
                painter.text(
                    egui::pos2(cx, y),
                    egui::Align2::CENTER_CENTER,
                    title_text,
                    FontId::proportional(ui_theme::SIZE_UI + 1.0),
                    ui_theme::TEXT,
                );
                y += 20.0;
                let mut parts = Vec::new();
                if let Some((w, h)) = info.dimensions {
                    parts.push(format!("{w} × {h} px"));
                }
                parts.push(format_file_size(info.file_size));
                painter.text(
                    egui::pos2(cx, y),
                    egui::Align2::CENTER_CENTER,
                    parts.join(" · "),
                    FontId::proportional(ui_theme::SIZE_UI_SMALL),
                    ui_theme::TEXT_MUTED,
                );
                y += 18.0;
                let note = if lang == Language::Es {
                    "Vista previa no disponible en el visor"
                } else {
                    "Preview not available in viewer"
                };
                painter.text(
                    egui::pos2(cx, y),
                    egui::Align2::CENTER_CENTER,
                    note,
                    FontId::proportional(ui_theme::SIZE_UI_SMALL),
                    ui_theme::TEXT_FAINT,
                );
                if let Some(file_path) = path.as_ref() {
                    let open_label = if lang == Language::Es {
                        "Abrir con app predeterminada"
                    } else {
                        "Open in default app"
                    };
                    let reveal_label = t(lang, Key::RevealExplorer);
                    let btn_y = (card.bottom() - 28.0).max(y + 24.0);
                    let open_w = pill_button_width(&child, open_label);
                    let rev_w = pill_button_width(&child, reveal_label);
                    let gap = 8.0;
                    if open_w + gap + rev_w <= card_w - 24.0 {
                        let start = cx - (open_w + gap + rev_w) * 0.5;
                        let open_r = viewer_pill_button(&child, egui::pos2(start, btn_y), open_label, false, "bin_open");
                        if open_r.clicked() {
                            open_with_default_app(file_path);
                        }
                        let rev_r = viewer_pill_button(&child, egui::pos2(start + open_w + gap, btn_y), reveal_label, false, "bin_reveal");
                        if rev_r.clicked() {
                            reveal_in_explorer(file_path, false);
                        }
                    } else {
                        let open_r = viewer_pill_button(&child, egui::pos2(cx - open_w * 0.5, btn_y - 14.0), open_label, false, "bin_open");
                        if open_r.clicked() {
                            open_with_default_app(file_path);
                        }
                    }
                }
            }
            FileContent::Ready(text) => {
                let font = FontId::monospace(content_font_size);
                let (row_h, char_w) = child.fonts_mut(|f| (f.row_height(&font), f.glyph_width(&font, 'M')));
                let show_line_numbers = self.show_line_numbers;
                let gutter = gutter_width(text.lines.len(), char_w, show_line_numbers);
                let width = gutter + text.max_cols as f32 * char_w;
                let now = ui.input(|i| i.time);
                let highlight_line = highlight.filter(|_| {
                    self.highlight_deadline > 0.0 && now < self.highlight_deadline + 0.05
                });
                if self.highlight_deadline > 0.0 && now >= self.highlight_deadline {
                    self.highlight_line = None;
                    self.highlight_deadline = 0.0;
                } else if highlight_line.is_some() {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(32));
                }
                let highlight_alpha = highlight_line.map(|_| {
                    let left = (self.highlight_deadline - now).max(0.0);
                    (left / 1.5).clamp(0.0, 1.0) as f32
                });
                // show_rows pitches by row_h + item_spacing.y. Zero the gap so jump_offset's row_h is the real pitch.
                child.spacing_mut().item_spacing.y = 0.0;
                let view_h = child.available_height();
                let mut key_delta = 0.0_f32;
                if self.pane_focused && ui.memory(|m| m.has_focus(pane_id)) {
                    child.input_mut(|i| {
                        if i.key_pressed(EKey::ArrowDown) {
                            key_delta += row_h;
                            i.consume_key(Modifiers::NONE, EKey::ArrowDown);
                        }
                        if i.key_pressed(EKey::ArrowUp) {
                            key_delta -= row_h;
                            i.consume_key(Modifiers::NONE, EKey::ArrowUp);
                        }
                        if i.key_pressed(EKey::PageDown) {
                            key_delta += view_h * 0.9;
                            i.consume_key(Modifiers::NONE, EKey::PageDown);
                        }
                        if i.key_pressed(EKey::PageUp) {
                            key_delta -= view_h * 0.9;
                            i.consume_key(Modifiers::NONE, EKey::PageUp);
                        }
                    });
                }
                if self.word_wrap {
                    let avail_w = child.available_width().max(40.0);
                    let wrap_w = (avail_w - gutter).max(40.0);
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt(("file_content", &title))
                        .auto_shrink([false, false]);
                    if key_delta != 0.0 && view_h > 0.0 {
                        let current_y = self
                            .scroll_id
                            .and_then(|id| egui::scroll_area::State::load(child.ctx(), id))
                            .map(|s| s.clamped_offset().y)
                            .unwrap_or(0.0);
                        scroll = scroll.vertical_scroll_offset((current_y + key_delta).max(0.0));
                    }
                    let line_count = text.lines.len();
                    let out = scroll.show(&mut child, |ui| {
                        ui.set_min_width(avail_w);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (idx, line) in text.lines.iter().enumerate() {
                            let line_no = (idx + 1) as u32;
                            let is_short = (line.text.len() as f32) * char_w <= wrap_w;
                            let (row_rect, galley) = if is_short {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::new(avail_w, row_h), Sense::hover());
                                let galley = ui
                                    .is_rect_visible(rect)
                                    .then(|| ui.fonts_mut(|f| f.layout_job((**line).clone())));
                                (rect, galley)
                            } else {
                                let mut job = (**line).clone();
                                job.wrap = egui::text::TextWrapping::wrap_at_width(wrap_w);
                                let galley = ui.fonts_mut(|f| f.layout_job(job));
                                let h = galley.size().y.max(row_h);
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::new(avail_w, h), Sense::hover());
                                (rect, ui.is_rect_visible(rect).then_some(galley))
                            };
                            if let Some(galley) = galley {
                                if highlight_line == Some(line_no) {
                                    if let Some(alpha) = highlight_alpha {
                                        ui.painter().rect_filled(
                                            row_rect,
                                            0.0,
                                            ui_theme::ROW_HOVER.gamma_multiply(0.85 * alpha),
                                        );
                                    }
                                }
                                if show_line_numbers {
                                    ui.painter().text(
                                        egui::pos2(
                                            row_rect.left() + gutter - 10.0,
                                            row_rect.top() + row_h * 0.5,
                                        ),
                                        egui::Align2::RIGHT_CENTER,
                                        line_no.to_string(),
                                        font.clone(),
                                        ui_theme::TEXT_FAINT,
                                    );
                                }
                                ui.painter().galley(
                                    egui::pos2(row_rect.left() + gutter, row_rect.top()),
                                    galley,
                                    ui_theme::TEXT,
                                );
                            }
                            if let Some(jump) = pending_jump {
                                let is_target = (jump == u32::MAX && idx + 1 == line_count)
                                    || jump == line_no;
                                if is_target {
                                    let align = if jump == u32::MAX {
                                        egui::Align::BOTTOM
                                    } else if line_no == 1 {
                                        egui::Align::TOP
                                    } else {
                                        egui::Align::Center
                                    };
                                    ui.scroll_to_rect(row_rect, Some(align));
                                    self.jump_line = None;
                                }
                            }
                        }
                    });
                    self.scroll_id = Some(out.id);
                } else {
                    let mut scroll = egui::ScrollArea::both()
                        .id_salt(("file_content", &title))
                        .auto_shrink([false, false]);
                    if let Some(line) = pending_jump.filter(|_| view_h > 0.0) {
                        let row = (line as usize)
                            .saturating_sub(1)
                            .min(text.lines.len().saturating_sub(1));
                        scroll = scroll.vertical_scroll_offset(jump_offset(
                            row,
                            row_h,
                            view_h,
                            text.lines.len(),
                        ));
                        self.jump_line = None;
                    } else if key_delta != 0.0 && view_h > 0.0 {
                        let current_y = self
                            .scroll_id
                            .and_then(|id| egui::scroll_area::State::load(child.ctx(), id))
                            .map(|s| s.clamped_offset().y)
                            .unwrap_or(0.0);
                        let max_off = (text.lines.len() as f32 * row_h - view_h).max(0.0);
                        scroll = scroll
                            .vertical_scroll_offset((current_y + key_delta).clamp(0.0, max_off));
                    }
                    let out = scroll.show_rows(&mut child, row_h, text.lines.len(), |ui, rows| {
                        ui.set_min_width(width);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (n, line) in text.lines[rows.clone()].iter().enumerate() {
                            let line_no = (rows.start + n + 1) as u32;
                            let row_w = width.max(ui.available_width());
                            let (row_rect, _) =
                                ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::hover());
                            if highlight_line == Some(line_no) {
                                if let Some(alpha) = highlight_alpha {
                                    ui.painter().rect_filled(
                                        row_rect,
                                        0.0,
                                        ui_theme::ROW_HOVER.gamma_multiply(0.85 * alpha),
                                    );
                                }
                            }
                            if show_line_numbers {
                                ui.painter().text(
                                    egui::pos2(row_rect.left() + gutter - 10.0, row_rect.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    line_no.to_string(),
                                    font.clone(),
                                    ui_theme::TEXT_FAINT,
                                );
                            }
                            let text_rect = Rect::from_min_max(
                                egui::pos2(row_rect.left() + gutter, row_rect.top()),
                                row_rect.right_bottom(),
                            );
                            ui.new_child(
                                egui::UiBuilder::new().max_rect(text_rect).layout(
                                    egui::Layout::left_to_right(egui::Align::Center),
                                ),
                            )
                            .add(egui::Label::new(line.clone()).extend());
                        }
                    });
                    self.scroll_id = Some(out.id);
                }
            }
        }
        if self.pane_focused {
            self.focus_id = ui.memory(|m| m.focused()).or(Some(pane_id));
        }
        action
    }

    /// Close the pane and free its text.
    pub fn close_pane(&mut self) {
        self.pane_open = false;
        self.host = None;
        self.maximized = false;
        self.pane_focused = false;
        self.just_opened = false;
        self.focus_id = None;
        self.scroll_id = None;
        self.open_file = None;
        self.document_title = None;
        self.jump_line = None;
        self.highlight_line = None;
        self.highlight_deadline = 0.0;
        self.cancel_load();
        self.content = FileContent::Empty;
    }

    pub fn close_pane_with_ctx(&mut self, ctx: &egui::Context) {
        self.release_focus(ctx);
        self.close_pane();
    }

    pub fn release_focus(&self, ctx: &egui::Context) {
        if let Some(id) = self.focus_id {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }
}

fn icon_button(painter: &egui::Painter, rect: Rect, icon: Icon, hovered: bool) {
    if hovered {
        painter.rect_filled(rect, egui::CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::HOVER);
    }
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        icon.codepoint().to_string(),
        FontId::new(14.0, egui::FontFamily::Name(ui_theme::FONT_ICONS.into())),
        ui_theme::TEXT_MUTED,
    );
}

/// Keep the end of a long path (the file name matters most).
fn ellipsize_start(s: &str, max_chars: usize) -> String {
    let n = s.chars().count();
    if n <= max_chars.max(4) {
        return s.to_owned();
    }
    let keep = max_chars.max(4) - 1;
    format!("…{}", s.chars().skip(n - keep).collect::<String>())
}

/// Normalize a path for `explorer.exe`: Windows backslashes, no `\\?\` verbatim prefix,
/// and no trailing backslash except on a drive root (`C:\`).
fn normalize_explorer_path(path: &Path) -> String {
    let raw: String = path
        .display()
        .to_string()
        .chars()
        .filter(|c| *c != '\r' && *c != '\n')
        .map(|c| if c == '/' { '\\' } else { c })
        .collect();
    let (is_unc, rest) = if let Some(s) = raw.strip_prefix(r"\\?\UNC\") {
        (true, s)
    } else if let Some(s) = raw.strip_prefix(r"\\?\") {
        (s.starts_with(r"\\"), s)
    } else {
        (raw.starts_with(r"\\"), raw.as_str())
    };
    let mut collapsed = String::with_capacity(rest.len() + if is_unc { 2 } else { 0 });
    if is_unc {
        collapsed.push_str(r"\\");
    }
    let body = if is_unc { rest.trim_start_matches('\\') } else { rest };
    let mut prev_slash = false;
    for ch in body.chars() {
        if ch == '\\' {
            if !prev_slash {
                collapsed.push(ch);
            }
            prev_slash = true;
        } else {
            collapsed.push(ch);
            prev_slash = false;
        }
    }
    let bytes = collapsed.as_bytes();
    let is_drive_root = bytes.len() == 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\';
    if !is_drive_root && collapsed.len() > 2 {
        while collapsed.ends_with('\\') {
            let b = collapsed.as_bytes();
            if b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' {
                break;
            }
            collapsed.pop();
        }
    }
    collapsed
}

/// One `explorer.exe` argument. A folder is a plain path (`Command::arg` quotes it). A file is
/// `/select,"…"`. A quote in the path is backslash-escaped so it cannot close that argument.
fn explorer_reveal_argv(path: &Path, is_dir: bool) -> String {
    let normalized = normalize_explorer_path(path);
    if is_dir {
        normalized
    } else {
        let escaped = normalized.replace('"', "\\\"");
        format!("/select,\"{escaped}\"")
    }
}

fn reveal_in_explorer(path: &Path, is_dir: bool) {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let arg = explorer_reveal_argv(&resolved, is_dir);
    let mut cmd = crate::procs::explorer();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if is_dir {
            cmd.arg(&arg);
        } else {
            cmd.raw_arg(arg);
        }
    }
    if let Err(e) = cmd.spawn() {
        log::warn!("reveal {}: {e}", path.display());
    }
}

fn open_with_default_app(path: &Path) {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let arg = explorer_reveal_argv(&resolved, true);
    if let Err(e) = crate::procs::explorer().arg(arg).spawn() {
        log::warn!("open default app {}: {e}", path.display());
    }
}

pub const PANE_DIVIDER: f32 = 5.0;
const MIN_SPLIT_SIDE: f32 = 120.0;
const STACK_VIEWER_BELOW_WIDTH: f32 = 260.0;

pub fn pane_split_is_vertical(area: Rect) -> bool {
    area.width() < STACK_VIEWER_BELOW_WIDTH
}

/// Clamp a split so both sides keep 120 px when the available axis allows it.
pub fn clamp_pane_ratio(ratio: f32, axis_len: f32) -> f32 {
    let min_ratio = if axis_len >= MIN_SPLIT_SIDE * 2.0 + PANE_DIVIDER {
        0.2f32.max((MIN_SPLIT_SIDE + PANE_DIVIDER * 0.5) / axis_len)
    } else {
        0.2
    };
    ratio.clamp(min_ratio, 1.0 - min_ratio)
}

/// Terminal area (`None` when the viewer is maximized), divider and viewer.
/// Narrow areas stack the viewer below the terminal.
pub fn pane_split(area: Rect, ratio: f32, maximized: bool) -> (Option<Rect>, Rect, Rect) {
    if maximized {
        return (None, Rect::NOTHING, area);
    }
    let half = PANE_DIVIDER * 0.5;
    if pane_split_is_vertical(area) {
        let y = area.top() + area.height() * clamp_pane_ratio(ratio, area.height());
        let term = Rect::from_min_max(area.min, egui::pos2(area.right(), y - half));
        let divider = Rect::from_min_max(
            egui::pos2(area.left(), y - half),
            egui::pos2(area.right(), y + half),
        );
        let viewer = Rect::from_min_max(egui::pos2(area.left(), y + half), area.max);
        (Some(term), divider, viewer)
    } else {
        let x = area.left() + area.width() * clamp_pane_ratio(ratio, area.width());
        let term = Rect::from_min_max(area.min, egui::pos2(x - half, area.bottom()));
        let divider =
            Rect::from_min_max(egui::pos2(x - half, area.top()), egui::pos2(x + half, area.bottom()));
        let viewer = Rect::from_min_max(egui::pos2(x + half, area.top()), area.max);
        (Some(term), divider, viewer)
    }
}

fn gutter_digits(lines: usize) -> usize {
    lines.max(1).to_string().len()
}

pub(crate) fn gutter_width(line_count: usize, char_w: f32, show_line_numbers: bool) -> f32 {
    if show_line_numbers {
        gutter_digits(line_count) as f32 * char_w + 14.0
    } else {
        0.0
    }
}

pub(crate) fn is_hidden_entry(name: &str, file_attributes: u32) -> bool {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    name.starts_with('.') || (file_attributes & FILE_ATTRIBUTE_HIDDEN) != 0
}

fn visible_dir_entries(items: &[DirEntryInfo], show_hidden: bool) -> impl Iterator<Item = &DirEntryInfo> {
    items.iter().filter(move |entry| show_hidden || !entry.hidden)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FileOpenTarget {
    AnkarViewer(PathBuf),
    DefaultApp(PathBuf),
    CustomEditor {
        program: String,
        args: Vec<String>,
        path: PathBuf,
    },
}

#[cfg(windows)]
const CUSTOM_EDITOR_CREATION_FLAGS: u32 =
    windows_sys::Win32::System::Threading::CREATE_BREAKAWAY_FROM_JOB;

fn custom_editor_command(program: &str, args: &[String], path: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args).arg(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CUSTOM_EDITOR_CREATION_FLAGS);
    }
    cmd
}

pub(crate) fn parse_custom_editor_command(raw: &str) -> Option<(String, Vec<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(['\0', '\r', '\n']) {
        return None;
    }
    if !trimmed.contains('"') && Path::new(trimmed).is_file() {
        return Some((trimmed.to_owned(), Vec::new()));
    }
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in trimmed.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_ascii_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    let mut it = tokens.into_iter();
    let program = it.next()?;
    Some((program, it.collect()))
}

pub(crate) fn plan_file_open(
    mode: crate::config::OpenFilesIn,
    custom_editor: &str,
    path: &Path,
) -> FileOpenTarget {
    match mode {
        crate::config::OpenFilesIn::AnkarViewer => FileOpenTarget::AnkarViewer(path.to_path_buf()),
        crate::config::OpenFilesIn::DefaultApp => FileOpenTarget::DefaultApp(path.to_path_buf()),
        crate::config::OpenFilesIn::CustomEditor => {
            if let Some((program, args)) = parse_custom_editor_command(custom_editor) {
                FileOpenTarget::CustomEditor {
                    program,
                    args,
                    path: path.to_path_buf(),
                }
            } else {
                FileOpenTarget::AnkarViewer(path.to_path_buf())
            }
        }
    }
}

/// What the viewer pane asks the app to do this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneAction {
    None,
    Close,
}

/// File-tree menu asked for a new terminal or a configured launcher. The sidebar spawns it.
#[derive(Debug)]
pub enum FileTreeSpawn {
    NewTerminal(PathBuf),
    Launcher { index: usize, cwd: PathBuf },
}

/// Menu row, in display order. Files start with Open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TreeMenuKind {
    Open,
    NewTerminal,
    Launcher(usize),
    Reveal,
    CopyPath,
}

pub(crate) fn tree_menu_labels(is_file: bool, launcher_names: &[&str], lang: Language) -> Vec<(String, TreeMenuKind)> {
    let mut items = Vec::with_capacity(launcher_names.len() + 4);
    if is_file {
        items.push((t(lang, Key::Open).to_string(), TreeMenuKind::Open));
    }
    items.push((t(lang, Key::NewTerminalHere).to_string(), TreeMenuKind::NewTerminal));
    for (index, name) in launcher_names.iter().enumerate() {
        items.push((i18n::fill(lang, Key::OpenNameHere, "{name}", name), TreeMenuKind::Launcher(index)));
    }
    items.push((t(lang, Key::RevealExplorer).to_string(), TreeMenuKind::Reveal));
    items.push((t(lang, Key::CopyPath).to_string(), TreeMenuKind::CopyPath));
    items
}

/// Folder stays itself. A file uses its parent; a missing parent keeps the file path.
pub(crate) fn tree_menu_cwd(path: &Path, is_dir: bool) -> PathBuf {
    if is_dir {
        return path.to_path_buf();
    }
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(path)
        .to_path_buf()
}

pub(crate) fn tree_context_menu(
    ui: &mut Ui,
    path: &Path,
    is_dir: bool,
    launcher_names: &[&str],
    open: &mut Option<PathBuf>,
    spawn: &mut Option<FileTreeSpawn>,
    lang: Language,
) {
    for (label, kind) in tree_menu_labels(!is_dir, launcher_names, lang) {
        if ui_theme::menu_row(ui, None, label, None, ui_theme::TEXT).clicked() {
            match kind {
                TreeMenuKind::Open => *open = Some(path.to_path_buf()),
                TreeMenuKind::NewTerminal => {
                    *spawn = Some(FileTreeSpawn::NewTerminal(tree_menu_cwd(path, is_dir)));
                }
                TreeMenuKind::Launcher(index) => {
                    *spawn = Some(FileTreeSpawn::Launcher {
                        index,
                        cwd: tree_menu_cwd(path, is_dir),
                    });
                }
                TreeMenuKind::Reveal => reveal_in_explorer(path, is_dir),
                TreeMenuKind::CopyPath => ui.ctx().copy_text(path.display().to_string()),
            }
            ui.close();
        }
    }
}

fn pill_button_width(ui: &Ui, label: &str) -> f32 {
    let font = FontId::proportional(ui_theme::SIZE_UI_SMALL);
    let w = ui
        .fonts_mut(|f| f.layout_no_wrap(label.to_owned(), font, ui_theme::TEXT))
        .size()
        .x;
    w + 20.0
}

fn viewer_pill_button(
    ui: &Ui,
    anchor: egui::Pos2,
    label: &str,
    right_aligned: bool,
    salt: &str,
) -> egui::Response {
    let h = 24.0;
    let w = pill_button_width(ui, label);
    let left = if right_aligned { anchor.x - w } else { anchor.x };
    let rect = Rect::from_min_size(egui::pos2(left, anchor.y - h * 0.5), Vec2::new(w, h));
    let id = ui.scope_id().with(salt);
    let resp = ui.interact(rect, id, Sense::click());
    let fade = ui_theme::hover_fade(ui.ctx(), id.with("hover"), resp.hovered());
    let fill = ui_theme::mix_color(ui_theme::BG, ui_theme::SURFACE_2, fade);
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(ui_theme::RADIUS_PILL), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(ui_theme::RADIUS_PILL),
        egui::Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(ui_theme::SIZE_UI_SMALL),
        ui_theme::TEXT,
    );
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn fit_image_size(img: Vec2, avail: Vec2) -> Vec2 {
    if img.x <= 0.0 || img.y <= 0.0 || avail.x <= 0.0 || avail.y <= 0.0 {
        return Vec2::ZERO;
    }
    let scale = (avail.x / img.x).min(avail.y / img.y).min(1.0);
    Vec2::new((img.x * scale).max(1.0), (img.y * scale).max(1.0))
}

fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if (bytes as f64) < MB {
        format!("{:.1} KB", bytes as f64 / KB)
    } else if (bytes as f64) < GB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else {
        format!("{:.2} GB", bytes as f64 / GB)
    }
}

fn binary_type_label(info: &BinaryInfo, lang: Language) -> String {
    match (info.kind.clone(), lang) {
        (BinaryKind::Image(fmt), Language::Es) => format!("Imagen {fmt}"),
        (BinaryKind::Image(fmt), Language::En) => format!("{fmt} image"),
        (BinaryKind::Document(fmt), Language::Es) => format!("Documento {fmt}"),
        (BinaryKind::Document(fmt), Language::En) => format!("{fmt} document"),
        (BinaryKind::Archive(fmt), Language::Es) => format!("Archivo comprimido {fmt}"),
        (BinaryKind::Archive(fmt), Language::En) => format!("{fmt} archive"),
        (BinaryKind::Database(fmt), Language::Es) => format!("Base de datos {fmt}"),
        (BinaryKind::Database(fmt), Language::En) => format!("{fmt} database"),
        (BinaryKind::Executable(fmt), Language::Es) => format!("Ejecutable / binario {fmt}"),
        (BinaryKind::Executable(fmt), Language::En) => format!("{fmt} binary"),
        (BinaryKind::Font(fmt), Language::Es) => format!("Fuente {fmt}"),
        (BinaryKind::Font(fmt), Language::En) => format!("{fmt} font"),
        (BinaryKind::Media(fmt), Language::Es) => format!("Multimedia {fmt}"),
        (BinaryKind::Media(fmt), Language::En) => format!("{fmt} media"),
        (BinaryKind::Unknown, Language::Es) => match info.extension.as_deref() {
            Some(ext) => format!("Archivo binario (.{ext})"),
            None => "Archivo binario".into(),
        },
        (BinaryKind::Unknown, Language::En) => match info.extension.as_deref() {
            Some(ext) => format!("Binary file (.{ext})"),
            None => "Binary file".into(),
        },
    }
}

fn binary_metadata_line(info: &BinaryInfo, lang: Language) -> String {
    let mut parts = vec![binary_type_label(info, lang)];
    if let Some((w, h)) = info.dimensions {
        parts.push(format!("{w} × {h} px"));
    }
    parts.push(format_file_size(info.file_size));
    parts.join(" · ")
}

fn be_u16(bytes: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(off..off + 2)?.try_into().ok()?))
}

fn be_u32(bytes: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(off..off + 4)?.try_into().ok()?))
}

fn le_u16(bytes: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(off..off + 2)?.try_into().ok()?))
}

fn le_u32(bytes: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(off..off + 4)?.try_into().ok()?))
}

fn parse_png_dimensions(header: &[u8]) -> Option<(u32, u32)> {
    if header.len() >= 24 && &header[..8] == b"\x89PNG\r\n\x1a\n" && &header[12..16] == b"IHDR" {
        return Some((be_u32(header, 16)?, be_u32(header, 20)?));
    }
    None
}

fn parse_gif_dimensions(header: &[u8]) -> Option<(u32, u32)> {
    if header.len() >= 10 && (&header[..6] == b"GIF87a" || &header[..6] == b"GIF89a") {
        return Some((le_u16(header, 6)? as u32, le_u16(header, 8)? as u32));
    }
    None
}

fn parse_bmp_dimensions(header: &[u8]) -> Option<(u32, u32)> {
    if header.len() >= 26 && header.starts_with(b"BM") {
        let w = le_u32(header, 18)?;
        let h = le_u32(header, 22)? as i32;
        if w > 0 && h != 0 {
            return Some((w, h.unsigned_abs()));
        }
    }
    None
}

fn parse_ico_dimensions(header: &[u8]) -> Option<(u32, u32)> {
    if header.len() >= 8 && header.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        let w = if header[6] == 0 { 256 } else { header[6] as u32 };
        let h = if header[7] == 0 { 256 } else { header[7] as u32 };
        return Some((w, h));
    }
    None
}

fn parse_webp_dimensions(header: &[u8]) -> Option<(u32, u32)> {
    if header.len() < 30 || &header[..4] != b"RIFF" || &header[8..12] != b"WEBP" {
        return None;
    }
    match &header[12..16] {
        b"VP8X" => {
            let w = 1 + (header[24] as u32) + ((header[25] as u32) << 8) + ((header[26] as u32) << 16);
            let h = 1 + (header[27] as u32) + ((header[28] as u32) << 8) + ((header[29] as u32) << 16);
            Some((w, h))
        }
        b"VP8 " => {
            if header.get(23..26)? == [0x9d, 0x01, 0x2a] {
                let w = (le_u16(header, 26)? & 0x3fff) as u32;
                let h = (le_u16(header, 28)? & 0x3fff) as u32;
                Some((w, h))
            } else {
                None
            }
        }
        b"VP8L" => {
            if header[20] == 0x2f {
                let bits = le_u32(header, 21)?;
                let w = (bits & 0x3fff) + 1;
                let h = ((bits >> 14) & 0x3fff) + 1;
                Some((w, h))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn parse_jpeg_dimensions(header: &[u8]) -> Option<(u32, u32)> {
    if !header.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return None;
    }
    let mut i = 2;
    while i + 4 < header.len() {
        if header[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < header.len() && header[i] == 0xFF {
            i += 1;
        }
        let marker = *header.get(i)?;
        i += 1;
        if matches!(marker, 0xD8 | 0xD9 | 0x01 | 0xD0..=0xD7) {
            continue;
        }
        let len = be_u16(header, i)? as usize;
        if matches!(marker, 0xC0 | 0xC1 | 0xC2) {
            let h = be_u16(header, i + 3)? as u32;
            let w = be_u16(header, i + 5)? as u32;
            return Some((w, h));
        }
        if len < 2 {
            break;
        }
        i = i.checked_add(len)?;
    }
    None
}

fn inspect_binary(path: &Path, header: &[u8], file_size: u64) -> BinaryInfo {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let (kind, dimensions) = if header.starts_with(b"\x89PNG\r\n\x1a\n") {
        (BinaryKind::Image("PNG"), parse_png_dimensions(header))
    } else if header.starts_with(&[0xFF, 0xD8, 0xFF]) {
        (BinaryKind::Image("JPEG"), parse_jpeg_dimensions(header))
    } else if header.starts_with(b"GIF87a") || header.starts_with(b"GIF89a") {
        (BinaryKind::Image("GIF"), parse_gif_dimensions(header))
    } else if header.len() >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"WEBP" {
        (BinaryKind::Image("WebP"), parse_webp_dimensions(header))
    } else if header.starts_with(b"BM") {
        (BinaryKind::Image("BMP"), parse_bmp_dimensions(header))
    } else if header.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        (BinaryKind::Image("ICO"), parse_ico_dimensions(header))
    } else if header.starts_with(b"%PDF-") {
        (BinaryKind::Document("PDF"), None)
    } else if header.starts_with(b"PK\x03\x04") || header.starts_with(b"PK\x05\x06") || header.starts_with(b"PK\x07\x08") {
        let kind = match ext.as_deref() {
            Some("docx") => BinaryKind::Document("DOCX"),
            Some("xlsx") => BinaryKind::Document("XLSX"),
            Some("pptx") => BinaryKind::Document("PPTX"),
            Some("jar") => BinaryKind::Archive("JAR"),
            Some("apk") => BinaryKind::Archive("APK"),
            _ => BinaryKind::Archive("ZIP"),
        };
        (kind, None)
    } else if header.starts_with(b"SQLite format 3\0") {
        (BinaryKind::Database("SQLite"), None)
    } else if header.starts_with(b"\x1f\x8b") {
        (BinaryKind::Archive("GZIP"), None)
    } else if header.starts_with(&[0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c]) {
        (BinaryKind::Archive("7-Zip"), None)
    } else if header.starts_with(b"Rar!\x1a\x07") {
        (BinaryKind::Archive("RAR"), None)
    } else if header.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        (BinaryKind::Archive("Zstandard"), None)
    } else if header.starts_with(b"MZ") {
        let label = match ext.as_deref() {
            Some("dll") => "DLL",
            Some("sys") => "SYS",
            _ => "PE / EXE",
        };
        (BinaryKind::Executable(label), None)
    } else if header.starts_with(b"\x7fELF") {
        (BinaryKind::Executable("ELF"), None)
    } else if header.starts_with(b"\0asm") {
        (BinaryKind::Executable("WebAssembly"), None)
    } else if matches!(
        header.get(..4),
        Some([0xfe, 0xed, 0xfa, 0xce])
            | Some([0xfe, 0xed, 0xfa, 0xcf])
            | Some([0xce, 0xfa, 0xed, 0xfe])
            | Some([0xcf, 0xfa, 0xed, 0xfe])
    ) {
        (BinaryKind::Executable("Mach-O"), None)
    } else if header.starts_with(b"wOFF") {
        (BinaryKind::Font("WOFF"), None)
    } else if header.starts_with(b"wOF2") {
        (BinaryKind::Font("WOFF2"), None)
    } else if header.starts_with(b"OTTO") {
        (BinaryKind::Font("OpenType"), None)
    } else if header.starts_with(&[0x00, 0x01, 0x00, 0x00]) && ext.as_deref() == Some("ttf") {
        (BinaryKind::Font("TrueType"), None)
    } else if header.len() >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"WAVE" {
        (BinaryKind::Media("WAV"), None)
    } else if header.len() >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"AVI " {
        (BinaryKind::Media("AVI"), None)
    } else if header.starts_with(b"fLaC") {
        (BinaryKind::Media("FLAC"), None)
    } else if header.starts_with(b"OggS") {
        (BinaryKind::Media("OGG"), None)
    } else if header.starts_with(b"ID3")
        || (header.len() >= 2 && header[0] == 0xFF && (header[1] & 0xE0) == 0xE0 && ext.as_deref() == Some("mp3"))
    {
        (BinaryKind::Media("MP3"), None)
    } else if header.len() >= 8 && &header[4..8] == b"ftyp" {
        (BinaryKind::Media("MP4"), None)
    } else if header.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        (BinaryKind::Media("WebM / MKV"), None)
    } else {
        (BinaryKind::Unknown, None)
    };
    BinaryInfo {
        kind,
        extension: ext,
        file_size,
        dimensions,
    }
}

fn load_file_content(path: &Path, theme_name: &str, font_size: f32) -> FileContent {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(e) => return FileContent::Error(format!("Failed to read file: {e}")),
    };
    let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut buf = Vec::new();
    if let Err(e) = file.by_ref().take(MAX_FILE_BYTES).read_to_end(&mut buf) {
        return FileContent::Error(format!("Failed to read file: {e}"));
    }
    let truncated = buf.len() as u64 == MAX_FILE_BYTES;
    let probe = &buf[..buf.len().min(8 * 1024)];
    if probe.contains(&0) {
        let mut info = inspect_binary(path, &buf, file_size);
        if matches!(info.kind, BinaryKind::Image("PNG")) && file_size <= MAX_IMAGE_BYTES {
            let bytes_res = if file_size < MAX_FILE_BYTES && !truncated {
                Ok(buf)
            } else {
                fs::read(path)
            };
            if let Ok(bytes) = bytes_res {
                if let Ok(decoded) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png) {
                    let orig_w = decoded.width();
                    let orig_h = decoded.height();
                    info.dimensions = Some((orig_w, orig_h));
                    let preview = if orig_w > MAX_PREVIEW_DIM || orig_h > MAX_PREVIEW_DIM {
                        decoded.thumbnail(MAX_PREVIEW_DIM, MAX_PREVIEW_DIM)
                    } else {
                        decoded
                    };
                    let rgba = preview.to_rgba8();
                    let pending = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    return FileContent::Image(DecodedImage {
                        info,
                        pending: Some(pending),
                        texture: None,
                    });
                }
            }
        }
        return FileContent::Binary(info);
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    FileContent::Ready(highlight_lines(path, &text, truncated, theme_name, font_size))
}

/// Names that are ignored even without a `.gitignore` (kept visible, painted dim).
const COMMON_IGNORED: &[&str] = &["node_modules", "dist", "target", "build", "__pycache__"];

fn list_dir(dir: &Path) -> Vec<DirEntryInfo> {
    let rules = read_gitignore(dir);
    let mut items = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            // `.git` is noisy; hidden files and gitignored entries stay visible but dimmed.
            if name == ".git" {
                continue;
            }
            // Only links need a stat to see whether they point at a folder.
            let is_dir = entry
                .file_type()
                .is_ok_and(|t| t.is_dir() || (t.is_symlink() && path.is_dir()));
            #[cfg(windows)]
            let attrs = {
                use std::os::windows::fs::MetadataExt;
                entry.metadata().map(|m| m.file_attributes()).unwrap_or(0)
            };
            #[cfg(not(windows))]
            let attrs = 0;
            let hidden = is_hidden_entry(&name, attrs);
            let ignored = hidden || is_dir_ignored(&rules, &name);
            items.push(DirEntryInfo { path, name, is_dir, hidden, ignored });
        }
        items.sort_by_key(|e| (!e.is_dir, e.name.to_lowercase()));
    }
    items
}

fn read_gitignore(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join(".gitignore"))
        .map(|text| {
            text.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(|l| l.trim_start_matches('/').trim_end_matches('/').to_lowercase())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// shortcut: only the listed directory's own `.gitignore`; patterns containing `/`
/// (sub-paths) and negations are not applied. Enough to dim common build output.
fn is_dir_ignored(rules: &[String], name: &str) -> bool {
    let lower = name.to_lowercase();
    COMMON_IGNORED.contains(&lower.as_str()) || rules.iter().any(|rule| rule_matches(rule, &lower))
}

fn rule_matches(rule: &str, name: &str) -> bool {
    let mut pat = rule;
    for prefix in ["**/", "*/"] {
        if let Some(rest) = pat.strip_prefix(prefix) {
            pat = rest;
        }
    }
    // Negations re-include; sub-path patterns cannot be applied to a single name.
    if pat.starts_with('!') || pat.contains('/') {
        return false;
    }
    glob_match(pat, name)
}

/// `*` and `?` on a single name (already lowercased).
fn glob_match(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    let (mut pi, mut ni) = (0, 0);
    let mut star: Option<usize> = None;
    let mut mark = 0;
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            mark = ni;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// A full-width row that is one click target. Its text is painted, not added as labels:
/// selectable labels sense clicks themselves and would swallow the row's click.
fn tree_row(
    ui: &mut Ui,
    chevron: Option<Icon>,
    icon: Icon,
    name: &str,
    selected: bool,
    dim: bool,
) -> egui::Response {
    let mut rect = ui.available_rect_before_wrap();
    rect.max.y = rect.min.y + 24.0;
    let resp = ui.allocate_rect(rect, Sense::click());
    let fill = if selected {
        ui_theme::SURFACE_SEL
    } else if resp.hovered() {
        ui_theme::HOVER
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, egui::CornerRadius::same(ui_theme::RADIUS_ROW), fill);
    let icons = |size| FontId::new(size, egui::FontFamily::Name(ui_theme::FONT_ICONS.into()));
    let y = rect.center().y;
    let color = if dim { ui_theme::TEXT_FAINT } else { ui_theme::TEXT_MUTED };
    let mut x = rect.left() + 6.0;
    if let Some(chevron) = chevron {
        painter.text(
            egui::pos2(x + 6.0, y),
            egui::Align2::CENTER_CENTER,
            chevron.codepoint().to_string(),
            icons(12.0),
            color,
        );
        x += 20.0;
    }
    painter.text(
        egui::pos2(x + 7.0, y),
        egui::Align2::CENTER_CENTER,
        icon.codepoint().to_string(),
        icons(14.0),
        color,
    );
    let text_color = if dim { ui_theme::TEXT_FAINT } else { ui_theme::TEXT };
    let job = LayoutJob::single_section(
        name.to_owned(),
        TextFormat {
            font_id: FontId::proportional(ui_theme::SIZE_TITLE),
            color: text_color,
            italics: dim,
            ..Default::default()
        },
    );
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    painter.galley(
        egui::pos2(x + 22.0, y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    resp
}

#[allow(clippy::too_many_arguments)]
fn draw_tree(
    ui: &mut Ui,
    dir: &Path,
    selected: Option<&PathBuf>,
    clicked: &mut Option<PathBuf>,
    spawn: &mut Option<FileTreeSpawn>,
    launcher_names: &[&str],
    cache: &mut DirCache,
    expanded: &mut HashSet<PathBuf>,
    show_hidden_files: bool,
    lang: Language,
) {
    let Some(items) = cache.get(dir, ui.ctx()) else {
        ui.label(egui::RichText::new("\u{2026}").color(ui_theme::TEXT_FAINT));
        return;
    };

    for entry in visible_dir_entries(&items, show_hidden_files) {
        if entry.is_dir {
            let open = expanded.contains(&entry.path);
            let chevron = if open { Icon::ChevronDown } else { Icon::ChevronRight };
            let resp = tree_row(ui, Some(chevron), Icon::Folder, &entry.name, false, entry.ignored);
            let _ = ui_theme::show_context_menu(&resp, |ui| {
                tree_context_menu(ui, &entry.path, true, launcher_names, clicked, spawn, lang);
            });
            if resp.clicked() {
                if open {
                    expanded.remove(&entry.path);
                } else {
                    expanded.insert(entry.path.clone());
                }
            }
            if open {
                ui.indent(entry.path.as_os_str(), |ui| {
                    draw_tree(
                        ui,
                        &entry.path,
                        selected,
                        clicked,
                        spawn,
                        launcher_names,
                        cache,
                        expanded,
                        show_hidden_files,
                        lang,
                    );
                });
            }
        } else {
            let is_sel = selected == Some(&entry.path);
            let resp = tree_row(ui, None, Icon::File, &entry.name, is_sel, entry.ignored);
            let _ = ui_theme::show_context_menu(&resp, |ui| {
                tree_context_menu(ui, &entry.path, false, launcher_names, clicked, spawn, lang);
            });
            if resp.clicked() {
                *clicked = Some(entry.path.clone());
            }
        }
    }
}

fn rescale_highlighted_text(text: &mut HighlightedText, font_size: f32) {
    for line in &mut text.lines {
        let needs = line
            .sections
            .iter()
            .any(|s| (s.format.font_id.size - font_size).abs() > f32::EPSILON);
        if needs {
            let job = Arc::make_mut(line);
            for section in &mut job.sections {
                section.format.font_id.size = font_size;
            }
        }
    }
}

fn highlight_lines(
    path: &Path,
    text: &str,
    truncated: bool,
    theme_name: &str,
    font_size: f32,
) -> HighlightedText {
    // The full syntax set is only needed while colouring. Drop it before the lines are kept.
    let ss = SyntaxSet::load_defaults_newlines();
    let resolved = crate::settings_logic::resolve_syntax_theme(theme_name);
    let theme = {
        let mut ts = ThemeSet::load_defaults();
        ts.themes
            .remove(resolved)
            .or_else(|| ts.themes.remove("base16-ocean.dark"))
            .or_else(|| ts.themes.into_values().next())
            .unwrap_or_default()
    };
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let syntax = ss
        .find_syntax_by_extension(ext)
        .unwrap_or_else(|| ss.find_syntax_plain_text());
    let mut h = HighlightLines::new(syntax, &theme);
    let font = FontId::monospace(font_size);
    let format = |color| TextFormat {
        font_id: font.clone(),
        color,
        ..Default::default()
    };
    let mut lines = Vec::new();
    let mut max_cols = 0;
    let mut truncated = truncated;
    for (n, line) in LinesWithEndings::from(text).enumerate() {
        if n >= MAX_FILE_LINES {
            truncated = true;
            break;
        }
        let mut job = LayoutJob::default();
        match h.highlight_line(line, &ss) {
            Ok(ranges) => {
                for (style, piece) in ranges {
                    let piece = piece.trim_end_matches(['\n', '\r']);
                    if !piece.is_empty() {
                        job.append(piece, 0.0, format(syn_color(style)));
                    }
                }
            }
            Err(_) => {
                job.append(line.trim_end_matches(['\n', '\r']), 0.0, format(ui_theme::TEXT));
            }
        }
        // Empty jobs lay out with zero height and would break the fixed row pitch.
        if job.is_empty() {
            job.append(" ", 0.0, format(ui_theme::TEXT));
        }
        max_cols = max_cols.max(job.text.chars().count());
        lines.push(Arc::new(job));
    }
    if truncated {
        lines.push(Arc::new(truncation_line(font_size)));
    }
    HighlightedText { lines, max_cols }
}

fn cap_scrollback_text(text: &str) -> (String, bool) {
    let mut truncated = text.len() > MAX_FILE_BYTES as usize;
    let mut start = text.len().saturating_sub(MAX_FILE_BYTES as usize);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let tail = &text[start..];
    let lines: Vec<_> = tail.lines().collect();
    let first = lines.len().saturating_sub(MAX_FILE_LINES);
    truncated |= first > 0;
    (lines[first..].join("\n"), truncated)
}

fn plain_scrollback_content(text: &str, font_size: f32) -> HighlightedText {
    let (tail, truncated) = cap_scrollback_text(text);
    let font = FontId::monospace(font_size);
    let format = TextFormat {
        font_id: font,
        color: ui_theme::TEXT,
        ..Default::default()
    };
    let mut lines = Vec::new();
    let mut max_cols = 0;
    for line in tail.lines() {
        let mut job = LayoutJob::default();
        job.append(if line.is_empty() { " " } else { line }, 0.0, format.clone());
        max_cols = max_cols.max(line.chars().count());
        lines.push(Arc::new(job));
    }
    if truncated {
        let marker = truncation_line(font_size);
        max_cols = max_cols.max(marker.text.chars().count());
        lines.insert(0, Arc::new(marker));
    }
    HighlightedText { lines, max_cols }
}

fn truncation_line(font_size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(
        "… truncated …",
        0.0,
        TextFormat {
            font_id: FontId::monospace(font_size),
            color: ui_theme::TEXT_MUTED,
            ..Default::default()
        },
    );
    job
}

fn syn_color(style: SynStyle) -> Color32 {
    // Dynamic colors from syntect theme — routed through ui_theme.
    ui_theme::rgb(style.foreground.r, style.foreground.g, style.foreground.b)
}

/// Scroll offset that puts 0-based `row`'s top about one third down the view.
/// Clamped so the range stays inside the file.
fn jump_offset(row: usize, row_h: f32, view_h: f32, total_rows: usize) -> f32 {
    let content = row_h * total_rows as f32;
    let max_off = (content - view_h).max(0.0);
    (row as f32 * row_h - view_h / 3.0).clamp(0.0, max_off)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollback_caps_to_newest_lines_with_the_truncation_marker_first() {
        let source = (0..MAX_FILE_LINES + 2)
            .map(|line| format!("line{line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let text = plain_scrollback_content(&source, CONTENT_FONT_SIZE);
        assert_eq!(text.lines.len(), MAX_FILE_LINES + 1);
        assert_eq!(text.lines[0].text, "… truncated …");
        assert_eq!(text.lines[1].text, "line2");
        assert_eq!(text.lines.last().unwrap().text, "line5001");
    }

    #[test]
    fn scrollback_byte_limit_keeps_the_newest_text() {
        let source = format!("old\n{}\nnew", "x".repeat(MAX_FILE_BYTES as usize));
        let (tail, truncated) = cap_scrollback_text(&source);
        assert!(truncated);
        assert!(tail.len() <= MAX_FILE_BYTES as usize);
        assert!(tail.ends_with("new"));
    }

    #[test]
    fn closing_scrollback_viewer_drops_its_in_memory_content() {
        let mut viewer = FileViewer::default();
        viewer.open_text_in_pane(
            &egui::Context::default(),
            "Scrollback - Terminal".into(),
            "secret output".into(),
        );
        assert!(viewer.open_file.is_none());
        assert_eq!(viewer.document_title.as_deref(), Some("Scrollback - Terminal"));
        viewer.close_pane();
        assert!(matches!(viewer.content, FileContent::Empty));
        assert!(viewer.document_title.is_none());
    }

    #[test]
    fn opening_a_file_replaces_the_scrollback_document() {
        let mut viewer = FileViewer::default();
        viewer.open_text_in_pane(
            &egui::Context::default(),
            "Scrollback - Terminal".into(),
            "snapshot".into(),
        );
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        viewer.open_in_pane(&egui::Context::default(), path.clone(), None);
        assert_eq!(viewer.open_file.as_ref(), Some(&path));
        assert!(viewer.document_title.is_none());
    }

    #[test]
    fn the_viewer_takes_the_right_half_and_can_fill_the_area() {
        let area = Rect::from_min_size(egui::pos2(100.0, 40.0), Vec2::new(800.0, 600.0));
        let (term, div, view) = pane_split(area, 0.5, false);
        let term = term.expect("terminal shown");
        assert_eq!((term.left(), view.right()), (100.0, 900.0));
        assert!((div.center().x - 500.0).abs() < 1e-3, "divider in the middle");
        assert!(term.right() <= div.left() + 1e-3 && div.right() <= view.left() + 1e-3);
        assert_eq!((term.height(), view.height()), (600.0, 600.0));
        let (narrow_term, _, narrow) = pane_split(area, 0.97, false);
        assert!(narrow_term.unwrap().width() >= 120.0);
        assert!(narrow.width() >= 800.0 * 0.2 - 3.0, "ratio clamped: viewer stays usable");
        let (term, _, view) = pane_split(area, 0.5, true);
        assert!(term.is_none());
        assert_eq!(view, area, "maximized fills the area");
    }

    #[test]
    fn narrow_viewer_split_stacks_below_the_terminal() {
        let area = Rect::from_min_size(egui::pos2(20.0, 30.0), Vec2::new(250.0, 600.0));
        let (term, divider, viewer) = pane_split(area, 0.5, false);
        let term = term.unwrap();
        assert_eq!(term.left(), area.left());
        assert_eq!(viewer.right(), area.right());
        assert!(term.bottom() <= divider.top());
        assert!(divider.bottom() <= viewer.top());
        assert!(term.height() >= 120.0 && viewer.height() >= 120.0);
    }

    #[test]
    fn opening_and_reopening_the_viewer_keeps_its_split_ratio() {
        let mut viewer = FileViewer {
            pane_ratio: 0.7,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        viewer.open_text_in_pane(&ctx, "snapshot".into(), "text".into());
        viewer.close_pane();
        viewer.open_text_in_pane(&ctx, "snapshot".into(), "text".into());
        assert_eq!(viewer.pane_ratio, 0.7);
    }

    #[test]
    fn scrollback_draw_shows_the_last_line_at_the_bottom_after_open_and_reopen() {
        fn draw_until_last_line(
            ctx: &egui::Context,
            viewer: &mut FileViewer,
            rect: Rect,
            needle: &str,
        ) -> Option<f32> {
            for _ in 0..20 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(rect),
                        ..Default::default()
                    },
                    |ui| {
                        viewer.draw_pane(ui, rect);
                    },
                );
                let last_line_y = out.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text.contains(needle) => {
                        Some(text.pos.y)
                    }
                    _ => None,
                });
                out.textures_delta.clear();
                if last_line_y.is_some() {
                    return last_line_y;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            None
        }

        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(420.0, 280.0));
        let title = "scrollback draw test";
        let text = (0..500)
            .map(|line| format!("line-{line:03}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut viewer = FileViewer {
            pane_focused: true,
            ..Default::default()
        };
        viewer.open_text_in_pane(&ctx, title.into(), text.clone());
        let y = draw_until_last_line(&ctx, &mut viewer, rect, "line-499")
            .expect("last line should be visible");
        assert!(y > rect.bottom() - 50.0, "last line should sit at the bottom, y={y}");

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                events: vec![egui::Event::Key {
                    key: EKey::PageUp,
                    physical_key: Some(EKey::PageUp),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                viewer.draw_pane(ui, rect);
            },
        );
        out.textures_delta.clear();
        assert!(!out.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) => text.galley.job.text.contains("line-499"),
            _ => false,
        }));

        viewer.open_text_in_pane(&ctx, title.into(), text);
        let y = draw_until_last_line(&ctx, &mut viewer, rect, "line-499")
            .expect("reopened scrollback should return to the last line");
        assert!(y > rect.bottom() - 50.0, "reopened last line should sit at the bottom, y={y}");
    }

    fn run_viewer_frame(
        ctx: &egui::Context,
        viewer: &mut FileViewer,
        rect: Rect,
        events: Vec<egui::Event>,
    ) -> Vec<String> {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            },
            |ui| {
                viewer.draw_pane(ui, rect);
            },
        );
        let texts = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.job.text.clone()),
                _ => None,
            })
            .collect();
        out.textures_delta.clear();
        texts
    }

    fn long_test_content(lines: usize) -> HighlightedText {
        let text = (0..lines)
            .map(|line| format!("line-{line:03}"))
            .collect::<Vec<_>>()
            .join("\n");
        plain_scrollback_content(&text, CONTENT_FONT_SIZE)
    }

    #[test]
    fn viewer_scrolls_with_wheel_and_stays_put() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(420.0, 280.0));
        let mut viewer = FileViewer {
            pane_open: true,
            pane_focused: true,
            document_title: Some("wheel test".into()),
            content: FileContent::Ready(long_test_content(500)),
            ..Default::default()
        };

        // Initial frames settle at the top.
        let initial = run_viewer_frame(&ctx, &mut viewer, rect, vec![]);
        assert!(initial.iter().any(|t| t.contains("line-000")));

        // Hover inside the viewer body and send a downward wheel event.
        let inside = egui::pos2(rect.center().x, rect.center().y + 20.0);
        let scroll_id = viewer.scroll_id.expect("scroll_id saved");
        let offset = || {
            egui::scroll_area::State::load(&ctx, scroll_id)
                .map(|s| s.clamped_offset().y)
                .unwrap_or(0.0)
        };
        assert_eq!(offset(), 0.0);
        let _ = run_viewer_frame(&ctx, &mut viewer, rect, vec![egui::Event::PointerMoved(inside)]);
        let _ = run_viewer_frame(
            &ctx,
            &mut viewer,
            rect,
            vec![
                egui::Event::PointerMoved(inside),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -240.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                },
            ],
        );
        let after_wheel_y = offset();
        assert!(after_wheel_y > 0.0, "wheel should advance scroll offset, got {after_wheel_y}");

        // Later idle frames must keep (or finish smoothing) the scrolled position, never snapping back to 0.
        let _ = run_viewer_frame(&ctx, &mut viewer, rect, vec![]);
        let settled_y = offset();
        assert!(
            settled_y >= after_wheel_y,
            "idle frame after wheel must stay scrolled (was {after_wheel_y}, now {settled_y})"
        );
        for _ in 0..8 {
            let _ = run_viewer_frame(&ctx, &mut viewer, rect, vec![]);
        }
        let final_lines = run_viewer_frame(&ctx, &mut viewer, rect, vec![]);
        assert!(
            !final_lines.iter().any(|t| t.contains("line-000")),
            "after smooth scroll settles, line-000 should be scrolled out of view"
        );
    }

    fn key_event(key: EKey) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn viewer_pagedown_and_arrows_move_from_current_offset() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(420.0, 280.0));
        let mut viewer = FileViewer {
            pane_open: true,
            pane_focused: true,
            document_title: Some("keys test".into()),
            content: FileContent::Ready(long_test_content(500)),
            ..Default::default()
        };

        let _ = run_viewer_frame(&ctx, &mut viewer, rect, vec![]);
        let scroll_id = viewer.scroll_id.expect("scroll_id saved");
        let offset = || {
            egui::scroll_area::State::load(&ctx, scroll_id)
                .map(|s| s.clamped_offset().y)
                .unwrap_or(0.0)
        };
        assert_eq!(offset(), 0.0);

        let _ = run_viewer_frame(&ctx, &mut viewer, rect, vec![key_event(EKey::PageDown)]);
        let after_pgdn = offset();
        assert!(after_pgdn > 100.0, "PageDown should scroll down, got {after_pgdn}");

        // Idle frame keeps position.
        let _ = run_viewer_frame(&ctx, &mut viewer, rect, vec![]);
        assert!((offset() - after_pgdn).abs() < 1e-2);

        let _ = run_viewer_frame(&ctx, &mut viewer, rect, vec![key_event(EKey::ArrowDown)]);
        let after_down = offset();
        assert!(after_down > after_pgdn, "ArrowDown should move down from {after_pgdn}, got {after_down}");

        let _ = run_viewer_frame(&ctx, &mut viewer, rect, vec![key_event(EKey::ArrowUp)]);
        let after_up = offset();
        assert!((after_up - after_pgdn).abs() < 1.0, "ArrowUp should return near {after_pgdn}, got {after_up}");
    }

    #[test]
    fn viewer_line_jump_lands_without_pinning_and_normal_open_starts_at_top() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(420.0, 280.0));
        let mut viewer = FileViewer {
            pane_open: true,
            pane_focused: true,
            document_title: Some("jump test".into()),
            content: FileContent::Ready(long_test_content(500)),
            jump_line: Some(200),
            ..Default::default()
        };

        let landed = run_viewer_frame(&ctx, &mut viewer, rect, vec![]);
        assert!(landed.iter().any(|t| t.contains("line-199")), "jump should show line 200");
        assert!(viewer.jump_line.is_none());

        let scroll_id = viewer.scroll_id.expect("scroll_id saved");
        let jumped_y = egui::scroll_area::State::load(&ctx, scroll_id).unwrap().clamped_offset().y;

        // Wheel after jump moves away and stays moved.
        let inside = egui::pos2(rect.center().x, rect.center().y + 20.0);
        let _ = run_viewer_frame(&ctx, &mut viewer, rect, vec![egui::Event::PointerMoved(inside)]);
        let _ = run_viewer_frame(
            &ctx,
            &mut viewer,
            rect,
            vec![
                egui::Event::PointerMoved(inside),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -240.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                },
            ],
        );
        let moved_y = egui::scroll_area::State::load(&ctx, scroll_id).unwrap().clamped_offset().y;
        assert!(moved_y > jumped_y + 20.0, "wheel after jump should move past {jumped_y}, got {moved_y}");
        let _ = run_viewer_frame(&ctx, &mut viewer, rect, vec![]);
        let settled_y = egui::scroll_area::State::load(&ctx, scroll_id).unwrap().clamped_offset().y;
        assert!(settled_y >= moved_y, "idle frame must stay past {moved_y} (never snap back to jump), got {settled_y}");

        // Opening a normal file (line = None) sets jump_line to 1 (top) without highlight.
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        viewer.open_in_pane(&ctx, path, None);
        assert_eq!(viewer.jump_line, Some(1));
        assert_eq!(viewer.highlight_line, None);
        assert!(viewer.scroll_id.is_none());
    }

    #[test]
    fn gutter_fits_the_widest_line_number() {
        assert_eq!(gutter_digits(0), 1);
        assert_eq!(gutter_digits(9), 1);
        assert_eq!(gutter_digits(10), 2);
        assert_eq!(gutter_digits(5001), 4);
    }

    #[test]
    fn explorer_reveal_argv_quotes_paths_for_select_and_opens_folders() {
        let with_spaces = Path::new(r"C:\Program Files\app\readme.txt");
        let with_comma = Path::new(r"C:\docs\report,v2\file.txt");
        let folder = Path::new(r"C:\Program Files\proj");
        let file = Path::new(r"C:\proj\main.rs");

        assert_eq!(
            explorer_reveal_argv(folder, true),
            r"C:\Program Files\proj".to_string()
        );
        assert_eq!(
            explorer_reveal_argv(with_spaces, false),
            r#"/select,"C:\Program Files\app\readme.txt""#.to_string()
        );
        assert_eq!(
            explorer_reveal_argv(with_comma, false),
            r#"/select,"C:\docs\report,v2\file.txt""#.to_string()
        );
        assert_eq!(
            explorer_reveal_argv(file, false),
            r#"/select,"C:\proj\main.rs""#.to_string()
        );
        let nasty = Path::new("C:\\a b&|;^%\"$;\r\ncalc.txt");
        let arg = explorer_reveal_argv(nasty, false);
        assert!(arg.starts_with("/select,\""), "{arg}");
        assert!(arg.ends_with('"'), "{arg}");
        assert!(arg.contains(r#"a b&|;^%\"$"#), "{arg}");
        assert!(!arg.contains('\n') && !arg.contains('\r'), "{arg}");
        assert!(arg.contains("calc.txt"), "{arg}");
        let folder_arg = explorer_reveal_argv(Path::new(r"C:\a b&|;^%"), true);
        assert_eq!(folder_arg, r"C:\a b&|;^%");
    }

    #[test]
    fn explorer_reveal_argv_normalizes_forward_slashes_and_verbatim_prefixes() {
        assert_eq!(
            explorer_reveal_argv(
                Path::new("C:/Programacion/terminal/target/shots/pinned-and-projects.png"),
                false,
            ),
            r#"/select,"C:\Programacion\terminal\target\shots\pinned-and-projects.png""#
        );
        assert_eq!(
            explorer_reveal_argv(Path::new("C:/Programacion/terminal/"), true),
            r"C:\Programacion\terminal"
        );
        assert_eq!(
            explorer_reveal_argv(Path::new(r"\\?\C:\Programacion\terminal\file.png"), false),
            r#"/select,"C:\Programacion\terminal\file.png""#
        );
        assert_eq!(
            explorer_reveal_argv(Path::new(r"\\?\UNC\server\share\dir\file.png"), false),
            r#"/select,"\\server\share\dir\file.png""#
        );
        assert_eq!(explorer_reveal_argv(Path::new("C:/"), true), r"C:\");
    }

    #[test]
    fn gitignore_rules_dim_names_without_hiding_them() {
        let rules = vec![
            "node_modules/".to_string(),
            "*.log".to_string(),
            "**/dist".to_string(),
            "# comment".to_string(),
            "src/gen".to_string(),
        ];
        assert!(is_dir_ignored(&rules, "node_modules"));
        assert!(is_dir_ignored(&rules, "debug.log"));
        assert!(is_dir_ignored(&rules, "dist"));
        assert!(is_dir_ignored(&rules, "target")); // common fallback
        assert!(!is_dir_ignored(&rules, "src")); // sub-path pattern is not a name match
        assert!(!is_dir_ignored(&rules, "main.rs"));
        assert!(glob_match("*.ts", "main.ts") && !glob_match("*.ts", "main.rs"));
    }

    #[test]
    fn tree_menu_labels_follow_the_launcher_list() {
        let names = ["OpenCode", "Codex"];
        let folder = tree_menu_labels(false, &names, crate::i18n::Language::En);
        assert_eq!(
            folder.iter().map(|(label, _)| label.as_str()).collect::<Vec<_>>(),
            vec![
                "New terminal here",
                "Open OpenCode here",
                "Open Codex here",
                "Reveal in Explorer",
                "Copy path",
            ]
        );
        assert_eq!(folder[1].1, TreeMenuKind::Launcher(0));
        assert_eq!(folder[2].1, TreeMenuKind::Launcher(1));

        let file = tree_menu_labels(true, &names, crate::i18n::Language::En);
        assert_eq!(file[0], ("Open".to_string(), TreeMenuKind::Open));
        assert_eq!(file[1..], folder[..]);

        let bare = tree_menu_labels(true, &[], crate::i18n::Language::En);
        assert_eq!(
            bare.iter().map(|(label, _)| label.as_str()).collect::<Vec<_>>(),
            vec!["Open", "New terminal here", "Reveal in Explorer", "Copy path"]
        );
    }

    #[test]
    fn tree_menu_cwd_uses_the_folder_or_the_file_parent() {
        assert_eq!(tree_menu_cwd(Path::new(r"C:\proj"), true), PathBuf::from(r"C:\proj"));
        assert_eq!(
            tree_menu_cwd(Path::new(r"C:\proj\src\main.rs"), false),
            PathBuf::from(r"C:\proj\src")
        );
        assert_eq!(tree_menu_cwd(Path::new("main.rs"), false), PathBuf::from("main.rs"));
    }

    #[test]
    fn jump_offset_puts_the_row_a_third_down_and_clamps() {
        let row_h = 20.0;
        let view_h = 300.0;
        assert_eq!(jump_offset(0, row_h, view_h, 100), 0.0);
        assert_eq!(jump_offset(2, row_h, view_h, 100), 0.0);
        let mid = jump_offset(10, row_h, view_h, 100);
        assert!((mid - 100.0).abs() < 1e-3, "{mid}");
        assert!((mid + view_h / 3.0 - 10.0 * row_h).abs() < 1e-3);
        let end = jump_offset(99, row_h, view_h, 100);
        assert!((end - (100.0 * row_h - view_h)).abs() < 1e-3, "{end}");
    }

    #[test]
    fn hidden_file_filtering_hides_dots_and_windows_hidden_attr() {
        assert!(is_hidden_entry(".env", 0));
        assert!(is_hidden_entry("secret.txt", 0x2));
        assert!(!is_hidden_entry("main.rs", 0));

        let items = vec![
            DirEntryInfo { path: PathBuf::from(".env"), name: ".env".into(), is_dir: false, hidden: true, ignored: true },
            DirEntryInfo { path: PathBuf::from("secret.txt"), name: "secret.txt".into(), is_dir: false, hidden: true, ignored: true },
            DirEntryInfo { path: PathBuf::from("main.rs"), name: "main.rs".into(), is_dir: false, hidden: false, ignored: false },
        ];
        let shown: Vec<_> = visible_dir_entries(&items, true).map(|e| e.name.as_str()).collect();
        let filtered: Vec<_> = visible_dir_entries(&items, false).map(|e| e.name.as_str()).collect();
        assert_eq!(shown, vec![".env", "secret.txt", "main.rs"]);
        assert_eq!(filtered, vec!["main.rs"]);
    }

    #[test]
    fn line_numbers_toggle_controls_gutter_width_and_painting() {
        assert!(gutter_width(500, 8.0, true) > 0.0);
        assert_eq!(gutter_width(500, 8.0, false), 0.0);

        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(360.0, 200.0));
        let draw_with = |show_line_numbers: bool| -> Vec<String> {
            let mut viewer = FileViewer {
                pane_open: true,
                document_title: Some("sample.rs".into()),
                show_line_numbers,
                content: FileContent::Ready(plain_scrollback_content("alpha\nbeta\ngamma", CONTENT_FONT_SIZE)),
                ..FileViewer::default()
            };
            let mut texts = Vec::new();
            let raw = egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                viewer.draw_pane(ui, rect);
            });
            for s in out.shapes {
                if let egui::Shape::Text(t) = s.shape {
                    texts.push(t.galley.job.text.clone());
                }
            }
            out.textures_delta.clear();
            texts
        };

        let on = draw_with(true);
        let off = draw_with(false);
        assert!(on.iter().any(|t| t == "1"), "line number 1 should paint when enabled: {on:?}");
        assert!(off.iter().all(|t| t != "1"), "line number 1 must not paint when disabled: {off:?}");
    }

    #[test]
    fn word_wrap_wraps_long_lines_without_horizontal_overflow() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(220.0, 260.0));
        let long_line = "x".repeat(200);
        let measure = |word_wrap: bool| -> f32 {
            let mut viewer = FileViewer {
                pane_open: true,
                document_title: Some("long.txt".into()),
                word_wrap,
                content: FileContent::Ready(plain_scrollback_content(&long_line, CONTENT_FONT_SIZE)),
                ..FileViewer::default()
            };
            let raw = egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                viewer.draw_pane(ui, rect);
            });
            let mut h = 0.0_f32;
            for s in out.shapes {
                if let egui::Shape::Text(t) = s.shape {
                    if t.galley.job.text.contains("xxx") {
                        h = h.max(t.galley.size().y);
                    }
                }
            }
            out.textures_delta.clear();
            h
        };
        let unwrapped_h = measure(false);
        let wrapped_h = measure(true);
        assert!(
            wrapped_h > unwrapped_h,
            "wrapped height ({wrapped_h}) must exceed single-line height ({unwrapped_h})"
        );
    }

    #[test]
    fn open_files_in_dispatches_all_modes_safely() {
        use crate::config::OpenFilesIn;
        let path = Path::new(r"C:\proj\main.rs");
        assert_eq!(
            plan_file_open(OpenFilesIn::AnkarViewer, "", path),
            FileOpenTarget::AnkarViewer(path.to_path_buf())
        );
        assert_eq!(
            plan_file_open(OpenFilesIn::DefaultApp, "", path),
            FileOpenTarget::DefaultApp(path.to_path_buf())
        );
        assert_eq!(
            plan_file_open(OpenFilesIn::CustomEditor, "", path),
            FileOpenTarget::AnkarViewer(path.to_path_buf())
        );
        assert_eq!(
            plan_file_open(OpenFilesIn::CustomEditor, "code.exe\n--bad", path),
            FileOpenTarget::AnkarViewer(path.to_path_buf())
        );
        assert_eq!(
            plan_file_open(OpenFilesIn::CustomEditor, "code.exe --reuse-window", path),
            FileOpenTarget::CustomEditor {
                program: "code.exe".into(),
                args: vec!["--reuse-window".into()],
                path: path.to_path_buf(),
            }
        );
        assert_eq!(
            plan_file_open(
                OpenFilesIn::CustomEditor,
                "\"C:\\Program Files\\Ed\\ed.exe\" -n",
                path
            ),
            FileOpenTarget::CustomEditor {
                program: r"C:\Program Files\Ed\ed.exe".into(),
                args: vec!["-n".into()],
                path: path.to_path_buf(),
            }
        );
    }

    #[test]
    fn syntax_themes_exist_stay_readable_on_black_and_change_colors() {
        let ts = ThemeSet::load_defaults();
        for name in crate::settings_logic::SYNTAX_THEMES {
            let theme = ts.themes.get(*name).unwrap_or_else(|| panic!("missing theme {name}"));
            let fg = theme.settings.foreground.expect("theme foreground");
            let ratio = ui_theme::contrast_ratio(
                Color32::from_rgb(fg.r, fg.g, fg.b),
                ui_theme::BG,
            );
            assert!(ratio >= 4.5, "theme {name} contrast on #000000 too low: {ratio:.2}");
        }
        assert_eq!(
            crate::settings_logic::resolve_syntax_theme("InspiredGitHub"),
            "base16-ocean.dark"
        );
        let code = "fn main() { let x = 42; println!(\"{x}\"); }\n";
        let ocean = highlight_lines(Path::new("a.rs"), code, false, "base16-ocean.dark", CONTENT_FONT_SIZE);
        let solar = highlight_lines(Path::new("a.rs"), code, false, "Solarized (dark)", CONTENT_FONT_SIZE);
        let colors_of = |h: &HighlightedText| -> Vec<Color32> {
            h.lines[0].sections.iter().map(|s| s.format.color).collect()
        };
        assert_ne!(colors_of(&ocean), colors_of(&solar));
    }

    #[test]
    fn viewer_font_size_scales_highlighted_and_scrollback_layouts() {
        let code = "let x = 1;\n";
        let mut viewer = FileViewer {
            content: FileContent::Ready(highlight_lines(
                Path::new("a.rs"),
                code,
                true,
                "base16-ocean.dark",
                12.0,
            )),
            ..Default::default()
        };
        let cfg = crate::config::Config {
            viewer_font_size: 18.0,
            ..Default::default()
        };
        viewer.sync_config(&egui::Context::default(), &cfg);
        if let FileContent::Ready(text) = &viewer.content {
            for line in &text.lines {
                for sec in &line.sections {
                    assert_eq!(sec.format.font_id.size, 18.0);
                }
            }
        } else {
            panic!("expected ready content");
        }
        let sb = plain_scrollback_content("hello\nworld", 20.0);
        for line in &sb.lines {
            for sec in &line.sections {
                assert_eq!(sec.format.font_id.size, 20.0);
            }
        }
    }

    #[test]
    fn custom_editor_uses_breakaway_from_job() {
        #[cfg(windows)]
        assert_ne!(
            CUSTOM_EDITOR_CREATION_FLAGS
                & windows_sys::Win32::System::Threading::CREATE_BREAKAWAY_FROM_JOB,
            0
        );
        let cmd = custom_editor_command("notepad.exe", &["/A".into()], Path::new(r"C:\tmp\a.rs"));
        assert_eq!(cmd.get_program(), "notepad.exe");
    }

    #[test]
    fn e2e_viewer_draw_pane_paints_configured_font_size_for_file_and_scrollback() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(600.0, 400.0));
        let find_font_size = |viewer: &mut FileViewer, needle: &str| {
            let raw = egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                let _ = viewer.draw_pane(ui, rect);
            });
            out.textures_delta.clear();
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(ts) if ts.galley.job.text.contains(needle) => {
                    ts.galley.job.sections.first().map(|sec| sec.format.font_id.size)
                }
                _ => None,
            })
        };

        let mut cfg = crate::config::Config {
            viewer_font_size: 18.0,
            ..Default::default()
        };
        let mut viewer = FileViewer {
            pane_open: true,
            open_file: Some(PathBuf::from("a.rs")),
            content: FileContent::Ready(highlight_lines(
                Path::new("a.rs"),
                "let font_check = 1;\n",
                true,
                "base16-ocean.dark",
                18.0,
            )),
            ..Default::default()
        };
        viewer.sync_config(&ctx, &cfg);
        assert_eq!(find_font_size(&mut viewer, "font_check"), Some(18.0));

        cfg.viewer_font_size = 0.0;
        cfg.font_size = 14.0;
        viewer.sync_config(&ctx, &cfg);
        assert_eq!(find_font_size(&mut viewer, "font_check"), Some(14.0));

        viewer.open_text_in_pane(&ctx, "Scrollback".into(), "line_one\nscrollback_marker\n".into());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !matches!(viewer.content, FileContent::Ready(_)) && std::time::Instant::now() < deadline {
            viewer.poll_load();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(find_font_size(&mut viewer, "scrollback_marker"), Some(14.0));

        cfg.viewer_font_size = 16.0;
        viewer.sync_config(&ctx, &cfg);
        assert_eq!(find_font_size(&mut viewer, "scrollback_marker"), Some(16.0));
    }

    #[test]
    fn inspect_binary_detects_common_formats_and_image_dimensions() {
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
        png.extend_from_slice(&1280u32.to_be_bytes());
        png.extend_from_slice(&720u32.to_be_bytes());
        let png_info = inspect_binary(Path::new("shot.png"), &png, 4096);
        assert_eq!(png_info.kind, BinaryKind::Image("PNG"));
        assert_eq!(png_info.dimensions, Some((1280, 720)));

        let jpg = [
            0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x01, 0xE0, 0x02, 0x80, 0x01,
        ];
        let jpg_info = inspect_binary(Path::new("photo.jpg"), &jpg, 9000);
        assert_eq!(jpg_info.kind, BinaryKind::Image("JPEG"));
        assert_eq!(jpg_info.dimensions, Some((640, 480)));

        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&32u16.to_le_bytes());
        gif.extend_from_slice(&16u16.to_le_bytes());
        let gif_info = inspect_binary(Path::new("anim.gif"), &gif, 512);
        assert_eq!(gif_info.kind, BinaryKind::Image("GIF"));
        assert_eq!(gif_info.dimensions, Some((32, 16)));

        assert_eq!(
            inspect_binary(Path::new("doc.pdf"), b"%PDF-1.7\n\x00", 1234).kind,
            BinaryKind::Document("PDF")
        );
        assert_eq!(
            inspect_binary(Path::new("book.docx"), b"PK\x03\x04\x00\x00", 2048).kind,
            BinaryKind::Document("DOCX")
        );
        assert_eq!(
            inspect_binary(Path::new("archive.zip"), b"PK\x03\x04\x00\x00", 2048).kind,
            BinaryKind::Archive("ZIP")
        );
        assert_eq!(
            inspect_binary(Path::new("data.db"), b"SQLite format 3\0", 4096).kind,
            BinaryKind::Database("SQLite")
        );
        assert_eq!(
            inspect_binary(Path::new("app.exe"), b"MZ\x90\x00", 8192).kind,
            BinaryKind::Executable("PE / EXE")
        );
        assert_eq!(
            inspect_binary(Path::new("lib.dll"), b"MZ\x90\x00", 8192).kind,
            BinaryKind::Executable("DLL")
        );
        assert_eq!(
            inspect_binary(Path::new("mod.wasm"), b"\0asm\x01\x00\x00\x00", 512).kind,
            BinaryKind::Executable("WebAssembly")
        );
        let unknown = inspect_binary(Path::new("blob.dat"), &[0, 1, 2, 3], 42);
        assert_eq!(unknown.kind, BinaryKind::Unknown);
        assert_eq!(unknown.extension.as_deref(), Some("dat"));
    }

    #[test]
    fn format_file_size_and_fit_image_size_behave_cleanly() {
        assert_eq!(format_file_size(0), "0 B");
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(2048), "2.0 KB");
        assert_eq!(format_file_size(3 * 1024 * 1024), "3.0 MB");

        // Small image is not upscaled.
        assert_eq!(fit_image_size(Vec2::new(64.0, 32.0), Vec2::new(400.0, 300.0)), Vec2::new(64.0, 32.0));
        // Large image shrinks proportionally.
        let fitted = fit_image_size(Vec2::new(1000.0, 500.0), Vec2::new(500.0, 500.0));
        assert!((fitted.x - 500.0).abs() < 0.01 && (fitted.y - 250.0).abs() < 0.01);
    }

    #[test]
    fn viewer_loads_and_renders_png_preview_then_frees_on_close() {
        let dir = std::env::temp_dir().join(format!("ankar-png-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("sample.png");
        let img = image::RgbaImage::from_pixel(32, 16, image::Rgba([200, 100, 50, 255]));
        img.save_with_format(&path, image::ImageFormat::Png).expect("save png");

        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut viewer = FileViewer::default();
        viewer.open_in_pane(&ctx, path.clone(), None);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !matches!(viewer.content, FileContent::Image(_)) && std::time::Instant::now() < deadline {
            viewer.poll_load();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        match &viewer.content {
            FileContent::Image(decoded) => assert_eq!(decoded.info.dimensions, Some((32, 16))),
            other => panic!("expected FileContent::Image, got {}", match other {
                FileContent::Empty => "Empty",
                FileContent::Loading => "Loading",
                FileContent::Ready(_) => "Ready",
                FileContent::Binary(_) => "Binary",
                FileContent::Error(e) => e.as_str(),
                FileContent::Image(_) => "Image",
            }),
        }

        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(420.0, 320.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = viewer.draw_pane(ui, rect);
            },
        );
        out.textures_delta.clear();
        assert!(matches!(&viewer.content, FileContent::Image(d) if d.texture.is_some()));

        viewer.close_pane();
        assert!(matches!(viewer.content, FileContent::Empty));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn viewer_renders_binary_info_card_with_detected_type() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut viewer = FileViewer {
            open_file: Some(PathBuf::from(r"C:\docs\report.pdf")),
            pane_open: true,
            language: Language::Es,
            content: FileContent::Binary(BinaryInfo {
                kind: BinaryKind::Document("PDF"),
                extension: Some("pdf".into()),
                file_size: 2048,
                dimensions: None,
            }),
            ..FileViewer::default()
        };
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(420.0, 320.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = viewer.draw_pane(ui, rect);
            },
        );
        out.textures_delta.clear();
        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(ts) => Some(ts.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "Documento PDF"), "got {texts:?}");
        assert!(texts.iter().any(|t| t.contains("2.0 KB")), "got {texts:?}");
    }
}
