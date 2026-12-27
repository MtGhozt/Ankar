//! Settings page. Full central area; the sessions sidebar hides while it is open.

#[path = "settings_pages.rs"]
mod settings_pages;

use crate::config::{Config, CtrlTabBehavior, CursorShapePref, UiAnimations, WindowBackdrop};
use crate::term_fonts::installed_fonts;
use crate::dotmatrix;
use crate::i18n::{self, t, Key, Language};
use crate::settings_controls as ctl;
use crate::shell::ShellProfile;
use crate::shortcuts::{self, Action, Group, Keymap};
use crate::ui_theme::{self, Icon, BG, TEXT};
use egui::{Color32, CornerRadius, Key as EKey, Modifiers, Rect, RichText, Sense, Stroke, Ui, Vec2};

const NAV_W: f32 = 200.0;
pub(crate) const SETTINGS_INNER_PAD: f32 = 16.0;
pub(crate) const SETTINGS_NAV_GAP: f32 = 28.0;
pub(crate) const SETTINGS_PANE_MIN_W: f32 = 420.0;

/// Right-hand page column inside `draw_pane` (nav + gap are excluded).
pub(crate) fn settings_content_panel(pane: Rect) -> Rect {
    let full = pane.shrink(SETTINGS_INNER_PAD);
    Rect::from_min_max(
        egui::pos2(full.min.x + NAV_W + SETTINGS_NAV_GAP, full.top()),
        full.max,
    )
}
const TITLE_DOT_PX: f32 = 16.0 / 7.0;

/// Shared top y for nav "Search settings" and Keyboard "Search shortcuts" (title row + gap).
fn settings_search_top() -> f32 {
    34.0 + 8.0
}

fn paint_settings_close(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(1.4, color);
    let d = |x: f32, y: f32| c + Vec2::new(x, y);
    p.line_segment([d(-5.0, -5.0), d(5.0, 5.0)], s);
    p.line_segment([d(-5.0, 5.0), d(5.0, -5.0)], s);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Section {
    #[default]
    Appearance,
    Terminal,
    Sessions,
    Notifications,
    Keyboard,
    Files,
    Updates,
}

const SECTIONS: [Section; 7] = [
    Section::Appearance,
    Section::Terminal,
    Section::Sessions,
    Section::Notifications,
    Section::Keyboard,
    Section::Files,
    Section::Updates,
];

fn section_from_leaf(leaf: &str) -> Section {
    match leaf {
        "keyboard" | "shortcuts" => Section::Keyboard,
        "general" => Section::Appearance,
        "terminal" => Section::Terminal,
        "sessions" | "sidebar" => Section::Sessions,
        "notifications" | "notification" => Section::Notifications,
        "files" | "file" => Section::Files,
        "updates" | "about" => Section::Updates,
        _ => Section::Appearance,
    }
}

fn section_meta(section: Section, lang: Language) -> (&'static str, &'static str) {
    match section {
        Section::Appearance => (t(lang, Key::SetNavAppearance), t(lang, Key::SetNavAppearanceSub)),
        Section::Terminal => (t(lang, Key::Terminal), t(lang, Key::SetNavTerminalSub)),
        Section::Sessions => (t(lang, Key::SetNavSessions), t(lang, Key::SetNavSessionsSub)),
        Section::Notifications => (t(lang, Key::Notifications), t(lang, Key::SetNavNotificationsSub)),
        Section::Keyboard => (t(lang, Key::SetNavKeyboard), t(lang, Key::SetNavKeyboardSub)),
        Section::Files => (t(lang, Key::SetNavFiles), t(lang, Key::SetNavFilesSub)),
        Section::Updates => (t(lang, Key::SetNavUpdates), t(lang, Key::SetNavUpdatesSub)),
    }
}

fn section_icon(section: Section) -> Icon {
    match section {
        Section::Appearance => Icon::Circle,
        Section::Terminal => Icon::ChevronRight,
        Section::Sessions => Icon::PanelLeft,
        Section::Notifications => Icon::Activity,
        Section::Keyboard => Icon::Square,
        Section::Files => Icon::Folder,
        Section::Updates => Icon::LoaderCircle,
    }
}

fn section_for_query(current: Section, query: &str, rows: &[(Section, &str)]) -> Section {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return current;
    }
    let hit = |section: Section| {
        rows.iter()
            .any(|(s, label)| *s == section && label.to_lowercase().contains(&q))
    };
    if hit(current) {
        current
    } else {
        rows.iter()
            .find(|(_, label)| label.to_lowercase().contains(&q))
            .map(|(s, _)| *s)
            .unwrap_or(current)
    }
}

pub struct SettingsModal {
    pub open: bool,
    pub just_opened: bool,
    pub focused: bool,
    section: Section,
    query: String,
    query_applied: String,
    shortcut_query: String,
    dirty: bool,
    appearance_refresh: bool,
    reset_confirm: bool,
    rebind: Option<Action>,
    rebind_conflict: Option<Action>,
    /// Dev screenshot: keep this settings select popup open on capture.
    pub(crate) shot_force_select: Option<&'static str>,
    /// Dev screenshot: vertical scroll offset in the settings rows area (px).
    pub(crate) shot_scroll_y: f32,
}

impl Default for SettingsModal {
    fn default() -> Self {
        Self {
            open: false,
            just_opened: false,
            focused: false,
            section: Section::Appearance,
            query: String::new(),
            query_applied: String::new(),
            shortcut_query: String::new(),
            dirty: false,
            appearance_refresh: false,
            reset_confirm: false,
            rebind: None,
            rebind_conflict: None,
            shot_force_select: None,
            shot_scroll_y: 0.0,
        }
    }
}

pub enum SettingsAction {
    OpenConfigInExplorer,
    OpenConfigInViewer,
    OpenLogsFolder,
    ResetAllSettings,
    Close,
}

/// Layout guard paints this into a clipped rect.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn draw_settings_header(ui: &mut Ui, width: f32, language: Language) -> bool {
    let title_line = dotmatrix::measure("SETTINGS", TITLE_DOT_PX).y;
    let (title_rect, _) = ui.allocate_exact_size(Vec2::new(width, title_line), Sense::hover());
    dotmatrix::paint(ui.painter(), title_rect.left_top(), "SETTINGS", TITLE_DOT_PX, TEXT);
    ui.label(ui_theme::text_sub(t(language, Key::SettingsTitle)));
    false
}

impl SettingsModal {
    pub fn is_rebinding(&self) -> bool {
        self.rebind.is_some()
    }

    /// Called before the terminal reads keys, so the new chord never reaches the PTY.
    pub fn capture_rebind(&mut self, config: &mut Config, i: &mut egui::InputState) {
        let Some(action) = self.rebind else { return };
        if i.consume_key(Modifiers::NONE, EKey::Escape) {
            self.rebind = None;
            self.rebind_conflict = None;
            return;
        }
        let Some(chord) = shortcuts::take_chord(i) else { return };
        let map = shortcuts::keymap(&config.shortcuts);
        if let Some(other) = map.conflict(action, chord) {
            self.rebind_conflict = Some(other);
            return;
        }
        config.shortcuts.insert(action.id().into(), shortcuts::store_rebind(action, chord));
        self.rebind = None;
        self.rebind_conflict = None;
        self.dirty = true;
    }

    pub fn take_appearance_refresh(&mut self) -> bool {
        std::mem::take(&mut self.appearance_refresh)
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open = true;
            self.just_opened = true;
            self.focused = true;
        }
    }

    /// Screenshot tool: `settings/<section>` (`shortcuts` opens Keyboard).
    pub fn open_section(&mut self, leaf: &str) {
        self.open = true;
        self.just_opened = true;
        self.focused = true;
        self.section = section_from_leaf(leaf);
    }

    pub fn esc(&mut self) -> bool {
        self.close();
        true
    }

    pub fn close(&mut self) {
        self.open = false;
        self.just_opened = false;
        self.focused = false;
        self.query.clear();
        self.query_applied.clear();
        self.shortcut_query.clear();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_pane(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        config: &mut Config,
        profiles: &[ShellProfile],
        config_path: &std::path::Path,
        can_save: bool,
        updates: &mut crate::update::UpdateState,
        esc_ok: bool,
    ) -> (bool, Option<SettingsAction>) {
        if !self.open {
            return (false, None);
        }
        let id = ui.scope_id().with("settings_pane");
        ui.interact(rect, id, Sense::click().union(Sense::focusable_noninteractive()));
        if let Some(p) = ui
            .input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten())
        {
            self.focused = rect.contains(p);
        }
        // Hold pane focus for Esc, but never steal from TextEdit / other widgets.
        if self.focused {
            let steal = ui.memory(|m| match m.focused() {
                None => true,
                Some(f) => f == id,
            });
            if steal {
                ui.memory_mut(|m| m.request_focus(id));
            }
        }
        ui.painter().rect_filled(rect, CornerRadius::ZERO, BG);
        let catalog = catalog(config.language);
        let refs: Vec<(Section, &str)> = catalog.iter().map(|(s, l)| (*s, l.as_str())).collect();
        if self.query != self.query_applied {
            self.section = section_for_query(self.section, &self.query, &refs);
            self.query_applied.clone_from(&self.query);
        }
        let content = settings_content_panel(rect);
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(SETTINGS_INNER_PAD)));
        inner.set_clip_rect(rect.intersect(ui.clip_rect()));
        let full = inner.available_rect_before_wrap();
        let nav = Rect::from_min_size(full.min, Vec2::new(NAV_W, full.height()));
        let mut nav_ui = inner.new_child(egui::UiBuilder::new().max_rect(nav));
        self.draw_nav(&mut nav_ui, config.language);
        let mut content_ui = inner.new_child(egui::UiBuilder::new().max_rect(content));
        let action = self.draw_content(
            &mut content_ui,
            config,
            profiles,
            config_path,
            can_save,
            updates,
        );
        if matches!(action, Some(SettingsAction::Close)) {
            self.close();
            return (true, None);
        }
        let closed = esc_ok
            && !self.is_rebinding()
            && self.focused
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, EKey::Escape));
        if closed {
            self.close();
        }
        (closed, action)
    }

    fn draw_nav(&mut self, ui: &mut Ui, lang: Language) {
        let title_line = dotmatrix::measure("SETTINGS", TITLE_DOT_PX).y;
        let (title_rect, _) = ui.allocate_exact_size(Vec2::new(NAV_W - 8.0, title_line), Sense::hover());
        dotmatrix::paint(ui.painter(), title_rect.left_top(), "SETTINGS", TITLE_DOT_PX, TEXT);
        // Match the Keyboard page search baseline (title row + gap).
        ui.add_space((settings_search_top() - title_line).max(0.0));
        ctl::search_pill(ui, &mut self.query, t(lang, Key::SetSearchSettings));
        ui.add_space(12.0);
        let n = shortcuts::ROW_COUNT;
        for section in SECTIONS {
            let badge = (section == Section::Keyboard).then_some(n);
            if nav_row(
                ui,
                section_icon(section),
                section_meta(section, lang).0,
                badge,
                self.section == section,
            ) {
                self.section = section;
                self.query_applied.clone_from(&self.query);
            }
        }
    }

    fn draw_content(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        profiles: &[ShellProfile],
        config_path: &std::path::Path,
        can_save: bool,
        updates: &mut crate::update::UpdateState,
    ) -> Option<SettingsAction> {
        let lang = config.language;
        let (title, subtitle) = section_meta(self.section, lang);
        let reset_label = if self.section == Section::Keyboard {
            t(lang, Key::SetResetAll)
        } else {
            t(lang, Key::SetResetSection)
        };
        let mut close_page = false;
        let full = ui.max_rect();
        // Title row (~34) + optional subtitle + gap. Keyboard drops the subtitle so its
        // search field shares a top y with the nav "Search settings" box.
        let header_h = if self.section == Section::Keyboard {
            settings_search_top()
        } else {
            34.0 + 4.0 + ui_theme::SIZE_SUB + 2.0 + 10.0
        };
        let header_rect = Rect::from_min_size(full.min, Vec2::new(full.width(), header_h));
        let scroll_rect = Rect::from_min_max(
            egui::pos2(full.left(), header_rect.bottom()),
            full.right_bottom(),
        );
        let q = self.query.trim().to_lowercase();
        let show = |label: &str| q.is_empty() || label.to_lowercase().contains(&q);
        let mut action = None;
        let scroll_h = scroll_rect.height().max(0.0);
        let shot_y = self.shot_scroll_y;
        // Hard clip on the scroll band only.
        ui.scope_builder(egui::UiBuilder::new().max_rect(scroll_rect), |ui| {
            ui.set_clip_rect(scroll_rect);
            let mut area = egui::ScrollArea::vertical()
                .id_salt("settings_rows")
                .max_height(scroll_h)
                .auto_shrink([false, false]);
            if shot_y > 0.0 {
                area = area.vertical_scroll_offset(shot_y);
            }
            area.show(ui, |ui| {
                ui.set_clip_rect(scroll_rect.intersect(ui.clip_rect()));
                action = match self.section {
                    Section::Appearance => self.draw_appearance(ui, config, &show),
                    Section::Terminal => self.draw_terminal(ui, config, profiles, &show),
                    Section::Sessions => self.draw_sessions(ui, config, &show),
                    Section::Notifications => self.draw_notifications(ui, config, &show),
                    Section::Keyboard => self.draw_keyboard(ui, config),
                    Section::Files => self.draw_files(ui, config, &show),
                    Section::Updates => self.draw_updates(ui, config, config_path, updates, &show),
                };
            });
        });
        // Foreground Area: opaque header band always paints above scroll content.
        let header_id = ui.scope_id().with("settings_page_header");
        egui::Area::new(header_id)
            .order(egui::Order::Foreground)
            .fixed_pos(header_rect.min)
            .default_size(header_rect.size())
            .constrain_to(header_rect)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(header_rect.size());
                ui.set_max_size(header_rect.size());
                let (fill, _) = ui.allocate_exact_size(header_rect.size(), Sense::hover());
                ui.painter().rect_filled(fill, CornerRadius::ZERO, BG);
                let mut body = ui.new_child(egui::UiBuilder::new().max_rect(fill));
                body.horizontal_top(|ui| {
                    ui.label(RichText::new(title).size(22.0).strong().color(TEXT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        let (close_rect, close_resp) =
                            ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                        if close_resp.hovered() {
                            ui.painter().rect_filled(
                                close_rect,
                                CornerRadius::same(ui_theme::RADIUS_PILL),
                                ui_theme::HOVER,
                            );
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        paint_settings_close(
                            ui.painter(),
                            close_rect.center(),
                            ui_theme::TEXT_MUTED,
                        );
                        close_page = close_resp.clicked();
                        close_resp.on_hover_text(t(config.language, Key::CloseEsc));
                        ui.add_space(8.0);
                        if ctl::outline_button(ui, Some(Icon::LoaderCircle), reset_label).clicked()
                        {
                            self.reset_section(config);
                        }
                    });
                });
                if self.section != Section::Keyboard {
                    body.label(ui_theme::text_sub(subtitle));
                }
            });
        if self.dirty && can_save {
            let appearance = self.section == Section::Appearance;
            if let Err(e) = config.save() {
                log::warn!("settings save failed: {e}");
            } else {
                self.dirty = false;
                if appearance {
                    self.appearance_refresh = true;
                }
            }
        }
        if close_page {
            Some(SettingsAction::Close)
        } else {
            action
        }
    }

    fn reset_section(&mut self, config: &mut Config) {
        let def = Config::default();
        match self.section {
            Section::Appearance => {
                config.font_size = def.font_size;
                config.accent = def.accent;
                config.terminal_font = def.terminal_font;
                config.line_height = def.line_height;
                config.cursor_shape = def.cursor_shape;
                config.cursor_blink = def.cursor_blink;
                config.language = def.language;
                config.terminal_padding = def.terminal_padding;
                config.default_sidebar_width = def.default_sidebar_width;
                config.sidebar_width = Config::clamp_sidebar_width(def.default_sidebar_width);
                config.dim_inactive_panes = def.dim_inactive_panes;
                config.focus_pane_on_hover = def.focus_pane_on_hover;
                config.ui_animations = def.ui_animations;
                config.window_opacity = def.window_opacity;
                config.window_backdrop = def.window_backdrop;
            }
            Section::Terminal => {
                config.default_shell = def.default_shell;
                config.startup_directory = def.startup_directory;
                config.startup_custom_path = def.startup_custom_path;
                config.new_tab_directory = def.new_tab_directory;
                config.new_tab_custom_path = def.new_tab_custom_path;
                config.scrollback_lines = def.scrollback_lines;
                config.scroll_speed = def.scroll_speed;
                config.copy_on_select = def.copy_on_select;
                config.right_click = def.right_click;
                config.confirm_multiline_paste = def.confirm_multiline_paste;
                config.osc52_write = def.osc52_write;
                config.shell_integration = def.shell_integration;
                config.mouse_reporting = def.mouse_reporting;
                config.alternate_scroll = def.alternate_scroll;
                config.word_separators = def.word_separators;
                config.bell = def.bell;
                config.confirm_close_running = def.confirm_close_running;
                config.warn_quit_running = def.warn_quit_running;
            }
            Section::Sessions => {
                config.restore_sessions_on_start = def.restore_sessions_on_start;
                config.new_tab_placement = def.new_tab_placement;
                config.sidebar_default_view = def.sidebar_default_view;
                config.group_sessions_by_project = def.group_sessions_by_project;
                config.show_pinned_section = def.show_pinned_section;
                config.show_launchers = def.show_launchers;
                config.show_status_glyphs = def.show_status_glyphs;
                config.waiting_timeout_secs = def.waiting_timeout_secs;
                config.show_home_tab = def.show_home_tab;
                for l in &mut config.launchers {
                    l.enabled = true;
                }
            }
            Section::Notifications => {
                config.in_app_toasts = def.in_app_toasts;
                config.toast_duration_secs = def.toast_duration_secs;
                config.notifications = def.notifications;
                config.notify_only_unfocused = def.notify_only_unfocused;
                config.notify_agent_waiting = def.notify_agent_waiting;
                config.notify_long_job_finished = def.notify_long_job_finished;
                config.long_job_threshold_secs = def.long_job_threshold_secs;
            }
            Section::Files => {
                config.open_files_in = def.open_files_in;
                config.files_custom_editor = def.files_custom_editor;
                config.syntax_theme = def.syntax_theme;
                config.show_hidden_files = def.show_hidden_files;
                config.show_line_numbers = def.show_line_numbers;
                config.word_wrap = def.word_wrap;
                config.viewer_font_size = def.viewer_font_size;
            }
            Section::Updates => {
                config.check_updates = def.check_updates;
                config.log_level = def.log_level;
            }
            Section::Keyboard => {
                config.shortcuts.clear();
                config.ctrl_tab_behavior = def.ctrl_tab_behavior;
                self.rebind = None;
                self.rebind_conflict = None;
            }
        }
        self.dirty = true;
    }

    fn draw_appearance(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        let lang = config.language;
        let preview = t(lang, Key::SetPreview);
        let accent_color = t(lang, Key::SetAccentColor);
        let terminal_font = t(lang, Key::TerminalFont);
        let font_size = t(lang, Key::FontSize);
        let line_height = t(lang, Key::SetLineHeight);
        let cursor_shape = t(lang, Key::SetCursorShape);
        let blink_label = t(lang, Key::BlinkingCursor);
        let blink_hint = t(lang, Key::BlinkingCursorHint);
        let language_lbl = t(lang, Key::Language);
        let opacity_label = t(lang, Key::SetWindowOpacity);
        let backdrop_label = t(lang, Key::SetWindowBackdrop);
        let term_pad = t(lang, Key::SetTerminalPadding);
        let sidebar_w = t(lang, Key::SetDefaultSidebarWidth);
        let dim_inactive = t(lang, Key::SetDimInactivePanes);
        let focus_hover = t(lang, Key::SetFocusPaneOnHover);
        let ui_anim = t(lang, Key::SetUiAnimations);
        if show(preview) {
            draw_preview(ui, config);
        }
        if show(accent_color) {
            ctl::section_label(ui, t(lang, Key::SetSectionColor));
            let accent = config.accent.clone();
            ctl::row(
                ui,
                accent_color,
                t(lang, Key::SetAccentColorSub),
                |ui| {
                    if let Some(id) = ctl::swatches(ui, &accent, &SWATCHES) {
                        config.accent = id.to_string();
                        config.sanitize_accent();
                        self.dirty = true;
                    }
                },
            );
        }
        if show(terminal_font) || show(font_size) || show(line_height) {
            ctl::section_label(ui, t(lang, Key::SetSectionText));
        }
        if show(terminal_font) {
            let fonts = installed_fonts();
            let current = config.terminal_font.clone();
            ctl::row(ui, terminal_font, t(lang, Key::SetTerminalFontSub), |ui| {
                let force = self.shot_force_select == Some("term_font");
                if let Some(name) = ctl::font_select(
                    ui,
                    "term_font",
                    &current,
                    &fonts.mono,
                    &fonts.other,
                    t(lang, Key::SetFontMono),
                    t(lang, Key::SetFontOther),
                    t(lang, Key::SetFontSearch),
                    force,
                ) {
                    config.terminal_font = name;
                    self.dirty = true;
                }
            });
        }
        if show(font_size) {
            let (min, max) = (ui_theme::MIN_TERM_FONT, ui_theme::MAX_TERM_FONT);
            ctl::row(ui, font_size, t(lang, Key::SetFontSizeSub), |ui| {
                let text = format!("{:.0} px", config.font_size);
                if ctl::slider(ui, &mut config.font_size, min..=max, &text) {
                    self.dirty = true;
                }
            });
        }
        if show(line_height) {
            ctl::row(ui, line_height, t(lang, Key::SetLineHeightSub), |ui| {
                let text = format!("{:.2}", config.line_height);
                if ctl::slider(ui, &mut config.line_height, 1.0..=2.0, &text) {
                    config.line_height = Config::clamp_line_height(config.line_height);
                    self.dirty = true;
                }
            });
        }
        if show(cursor_shape) || show(blink_label) {
            ctl::section_label(ui, t(lang, Key::SetSectionCursor));
        }
        if show(cursor_shape) {
            let cursor_opts = [
                t(lang, Key::SetCursorBlock),
                t(lang, Key::SetCursorBar),
                t(lang, Key::SetCursorUnderline),
            ];
            ctl::row(ui, cursor_shape, t(lang, Key::SetCursorShapeSub), |ui| {
                if let Some(i) = ctl::segmented(ui, &cursor_opts, config.cursor_shape.segmented_index())
                {
                    config.cursor_shape = CursorShapePref::from_index(i);
                    self.dirty = true;
                }
            });
        }
        if show(blink_label) {
            ctl::row(ui, blink_label, blink_hint, |ui| {
                if ctl::toggle(ui, &mut config.cursor_blink) {
                    self.dirty = true;
                }
            });
        }
        if show(term_pad)
            || show(sidebar_w)
            || show(dim_inactive)
            || show(focus_hover)
            || show(ui_anim)
            || show(opacity_label)
            || show(backdrop_label)
            || show(language_lbl)
        {
            ctl::section_label(ui, t(lang, Key::SetSectionWindowLayout));
        }
        if show(language_lbl) {
            let current = i18n::endonym(config.language).to_string();
            let opts = vec![
                i18n::endonym(Language::En).to_string(),
                i18n::endonym(Language::Es).to_string(),
            ];
            ctl::row(ui, language_lbl, "", |ui| {
                let force = self.shot_force_select == Some("ui_language");
                if let Some(i) = ctl::select(ui, "ui_language", &current, &opts, force) {
                    let next = [Language::En, Language::Es][i];
                    if config.language != next {
                        config.language = next;
                        self.dirty = true;
                        ui.ctx().request_repaint();
                    }
                }
            });
        }
        if show(term_pad) {
            ctl::row(ui, term_pad, t(lang, Key::SetTerminalPaddingSub), |ui| {
                let text = format!("{:.0} px", config.terminal_padding);
                if ctl::slider(ui, &mut config.terminal_padding, 0.0..=24.0, &text) {
                    config.terminal_padding = Config::clamp_terminal_padding(config.terminal_padding);
                    self.dirty = true;
                }
            });
        }
        if show(sidebar_w) {
            ctl::row(ui, sidebar_w, t(lang, Key::SetDefaultSidebarWidthSub), |ui| {
                let text = format!("{:.0} px", config.default_sidebar_width);
                if ctl::slider(ui, &mut config.default_sidebar_width, 220.0..=420.0, &text) {
                    config.default_sidebar_width =
                        Config::clamp_sidebar_width(config.default_sidebar_width);
                    config.sidebar_width = config.default_sidebar_width;
                    self.dirty = true;
                }
            });
        }
        if show(dim_inactive) {
            ctl::row(ui, dim_inactive, t(lang, Key::SetDimInactivePanesSub), |ui| {
                if ctl::toggle(ui, &mut config.dim_inactive_panes) {
                    self.dirty = true;
                }
            });
        }
        if show(focus_hover) {
            ctl::row(
                ui,
                focus_hover,
                t(lang, Key::SetFocusPaneOnHoverSub),
                |ui| {
                    if ctl::toggle(ui, &mut config.focus_pane_on_hover) {
                        self.dirty = true;
                    }
                },
            );
        }
        if show(ui_anim) {
            let idx = match config.ui_animations {
                UiAnimations::On => 0,
                UiAnimations::Reduced => 1,
            };
            let anim_opts = [t(lang, Key::SetAnimOn), t(lang, Key::SetAnimReduced)];
            ctl::row(ui, ui_anim, t(lang, Key::SetUiAnimationsSub), |ui| {
                if let Some(i) = ctl::segmented(ui, &anim_opts, idx) {
                    config.ui_animations = if i == 1 {
                        UiAnimations::Reduced
                    } else {
                        UiAnimations::On
                    };
                    self.dirty = true;
                }
            });
        }
        if show(opacity_label) {
            ctl::row(
                ui,
                opacity_label,
                t(lang, Key::SetWindowOpacitySub),
                |ui| {
                    let text = format!("{:.0} %", config.window_opacity);
                    if ctl::slider(ui, &mut config.window_opacity, 70.0..=100.0, &text) {
                        config.window_opacity = Config::clamp_window_opacity(config.window_opacity);
                        self.dirty = true;
                    }
                },
            );
        }
        if show(backdrop_label) {
            let none_lbl = t(lang, Key::SetBackdropNone);
            let mica_lbl = t(lang, Key::SetBackdropMica);
            let acrylic_lbl = t(lang, Key::SetBackdropAcrylic);
            let current = match config.window_backdrop {
                WindowBackdrop::None => none_lbl,
                WindowBackdrop::Mica => mica_lbl,
                WindowBackdrop::Acrylic => acrylic_lbl,
            };
            let opts = [none_lbl.into(), mica_lbl.into(), acrylic_lbl.into()];
            ctl::row(
                ui,
                backdrop_label,
                t(lang, Key::SetWindowBackdropSub),
                |ui| {
                    if let Some(i) = ctl::select(ui, "win_backdrop", current, &opts, false) {
                        config.window_backdrop = match i {
                            1 => WindowBackdrop::Mica,
                            2 => WindowBackdrop::Acrylic,
                            _ => WindowBackdrop::None,
                        };
                        self.dirty = true;
                    }
                },
            );
        }
        None
    }

    fn draw_keyboard(&mut self, ui: &mut Ui, config: &mut Config) -> Option<SettingsAction> {
        let map = shortcuts::keymap(&config.shortcuts);
        let lang = config.language;
        let q = self.shortcut_query.trim().to_lowercase();
        let visible = |row: &shortcuts::Binding| -> bool {
            if q.is_empty() {
                return true;
            }
            let label = shortcuts::label(row.action, lang).to_lowercase();
            let group = row.group.title(lang).to_lowercase();
            let chips = row.chips.iter().flatten().cloned().collect::<Vec<_>>().join(" ").to_lowercase();
            label.contains(&q) || group.contains(&q) || chips.contains(&q)
        };
        let n = map.rows().iter().filter(|r| visible(r)).count();
        let tail = if n == 1 {
            t(lang, Key::SetShortcutsOne).into()
        } else {
            i18n::fill(lang, Key::SetShortcutsMany, "{n}", &n.to_string())
        };
        ctl::search_pill_tail(ui, &mut self.shortcut_query, t(lang, Key::SetSearchShortcuts), &tail);
        ui.add_space(6.0);
        ui.label(ui_theme::text_sub(t(lang, Key::SetNavKeyboardSub)));
        ui.add_space(8.0);
        let width = ui.available_width();
        let gap = 28.0;
        let col = ((width - gap) * 0.5).max(120.0);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
            ui.vertical(|ui| {
                ui.set_width(col);
                self.draw_key_groups(ui, config, &map, &[Group::Tabs, Group::Views], &visible);
            });
            ui.add_space(gap);
            ui.vertical(|ui| {
                ui.set_width(col);
                self.draw_key_groups(ui, config, &map, &[Group::Nav, Group::Sessions], &visible);
            });
        });
        if visible_option(&q, lang) {
            ui.add_space(8.0);
            let (current, opts) = ctrl_tab_options(lang, config.ctrl_tab_behavior);
            ctl::row(ui, t(lang, Key::SetCtrlTabBehavior), "", |ui| {
                if let Some(i) = ctl::select(ui, "ctrl_tab_behavior", &current, &opts, false) {
                    config.ctrl_tab_behavior = [CtrlTabBehavior::NextPrevious, CtrlTabBehavior::MostRecent][i];
                    self.dirty = true;
                }
            });
        }
        None
    }

    fn draw_key_groups(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        map: &Keymap,
        groups: &[Group],
        visible: &dyn Fn(&shortcuts::Binding) -> bool,
    ) {
        let lang = config.language;
        for group in groups {
            let rows: Vec<&shortcuts::Binding> = map.rows().iter().filter(|r| r.group == *group && visible(r)).collect();
            if rows.is_empty() {
                continue;
            }
            ctl::section_label(ui, group.title(lang));
            for row in rows {
                let capturing = self.rebind == Some(row.action);
                let conflict = capturing.then_some(self.rebind_conflict).flatten();
                let subtitle = conflict.map(|other| conflict_line(lang, other)).unwrap_or_default();
                let label = shortcuts::label(row.action, lang);
                let custom = row.custom;
                let rebindable = row.rebindable;
                let action = row.action;
                let chips = row.chips.clone();
                let prompt = t(lang, Key::SetPressNewShortcut);
                match shortcut_row(ui, action, &label, &subtitle, capturing, rebindable, custom, &chips, prompt) {
                    RowClick::Reset => {
                        config.shortcuts.remove(action.id());
                        if self.rebind == Some(action) {
                            self.rebind = None;
                            self.rebind_conflict = None;
                        }
                        self.dirty = true;
                    }
                    RowClick::Rebind if rebindable => {
                        self.rebind = Some(action);
                        self.rebind_conflict = None;
                    }
                    RowClick::Rebind | RowClick::None => {}
                }
            }
        }
    }
}

const SWATCHES: [ctl::Swatch; 4] = [
    ctl::Swatch { color: Color32::from_rgb(0xED, 0xED, 0xED), id: "#EDEDED" },
    ctl::Swatch { color: Color32::from_rgb(0x0F, 0x8C, 0xEC), id: "#0F8CEC" },
    ctl::Swatch { color: Color32::from_rgb(0xC4, 0xA8, 0x82), id: "#C4A882" },
    ctl::Swatch { color: Color32::from_rgb(0x8C, 0x8C, 0x8C), id: "#8C8C8C" },
];

fn catalog(lang: Language) -> Vec<(Section, String)> {
    let _ = (
        t(lang, Key::SettingsTitle),
        t(lang, Key::General),
        t(lang, Key::Shortcuts),
        t(lang, Key::FilterShortcuts),
        t(lang, Key::BundledMono),
        t(lang, Key::SetPinsHint),
    );
    let mut rows = vec![
        (Section::Appearance, t(lang, Key::SetPreview).into()),
        (Section::Appearance, t(lang, Key::SetAccentColor).into()),
        (Section::Appearance, t(lang, Key::TerminalFont).into()),
        (Section::Appearance, t(lang, Key::FontSize).into()),
        (Section::Appearance, t(lang, Key::SetLineHeight).into()),
        (Section::Appearance, t(lang, Key::SetCursorShape).into()),
        (Section::Appearance, t(lang, Key::BlinkingCursor).into()),
        (Section::Appearance, t(lang, Key::SetWindowOpacity).into()),
        (Section::Appearance, t(lang, Key::SetWindowBackdrop).into()),
        (Section::Appearance, t(lang, Key::SetTerminalPadding).into()),
        (Section::Appearance, t(lang, Key::SetDefaultSidebarWidth).into()),
        (Section::Appearance, t(lang, Key::SetDimInactivePanes).into()),
        (Section::Appearance, t(lang, Key::SetFocusPaneOnHover).into()),
        (Section::Appearance, t(lang, Key::SetUiAnimations).into()),
        (Section::Appearance, t(lang, Key::Language).into()),
        (Section::Terminal, t(lang, Key::DefaultProfile).into()),
        (Section::Terminal, t(lang, Key::ConfirmMultilinePaste).into()),
        (Section::Terminal, t(lang, Key::SetShellIntegration).into()),
        (Section::Sessions, t(lang, Key::SetPinnedSessions).into()),
        (Section::Sessions, t(lang, Key::SetPinsHint).into()),
        (Section::Notifications, t(lang, Key::SetDesktopNotifications).into()),
        (Section::Files, t(lang, Key::SetOsc52ClipboardWrite).into()),
        (Section::Updates, t(lang, Key::CheckUpdatesStartup).into()),
        (Section::Updates, t(lang, Key::ConfigFile).into()),
    ];
    for section in SECTIONS {
        rows.push((section, section_meta(section, lang).0.to_string()));
    }
    let map = shortcuts::keymap(&std::collections::BTreeMap::new());
    for row in map.rows() {
        rows.push((Section::Keyboard, shortcuts::label(row.action, lang)));
    }
    rows.push((Section::Keyboard, t(lang, Key::SetCtrlTabBehavior).into()));
    rows
}

#[derive(PartialEq, Eq)]
enum RowClick { None, Rebind, Reset }

fn visible_option(q: &str, lang: Language) -> bool {
    if q.is_empty() {
        return true;
    }
    let title = t(lang, Key::SetCtrlTabBehavior).to_lowercase();
    let next = t(lang, Key::SetCtrlTabNextPrev).to_lowercase();
    let recent = t(lang, Key::SetCtrlTabMostRecent).to_lowercase();
    title.contains(q) || next.contains(q) || recent.contains(q)
}

fn ctrl_tab_options(lang: Language, current: CtrlTabBehavior) -> (String, Vec<String>) {
    let next = t(lang, Key::SetCtrlTabNextPrev);
    let recent = t(lang, Key::SetCtrlTabMostRecent);
    let opts = vec![next.to_string(), recent.to_string()];
    let label = match current {
        CtrlTabBehavior::NextPrevious => next,
        CtrlTabBehavior::MostRecent => recent,
    };
    (label.to_string(), opts)
}

fn conflict_line(lang: Language, other: Action) -> String {
    let name = shortcuts::label(other, lang);
    i18n::fill(lang, Key::SetShortcutUsedBy, "{name}", &name)
}

#[allow(clippy::too_many_arguments)]
fn shortcut_row(
    ui: &mut Ui,
    action: Action,
    title: &str,
    subtitle: &str,
    capturing: bool,
    rebindable: bool,
    custom: bool,
    chips: &[Vec<String>],
    prompt: &str,
) -> RowClick {
    let sub = !subtitle.is_empty();
    let h = if sub { 48.0 } else { 34.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
    if capturing {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, ui_theme::SURFACE_2);
    }
    let title_g = ui.painter().layout_no_wrap(title.to_string(), egui::TextStyle::Body.resolve(ui.style()), TEXT);
    let title_y = if sub { rect.top() + 6.0 } else { rect.center().y - title_g.size().y * 0.5 };
    ui.painter().galley(egui::pos2(rect.left(), title_y), title_g, TEXT);
    if sub {
        let sub_g = ui.painter().layout_no_wrap(subtitle.to_string(), egui::TextStyle::Small.resolve(ui.style()), ui_theme::TEXT_MUTED);
        ui.painter().galley(egui::pos2(rect.left(), rect.top() + 26.0), sub_g, ui_theme::TEXT_MUTED);
    }
    let mut click = RowClick::None;
    let mut slot = ui.new_child(
        egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    slot.set_clip_rect(rect);
    if capturing {
        ctl::key_cap(&mut slot, "Esc");
        slot.label(RichText::new(prompt).size(ui_theme::SIZE_UI).color(ui_theme::TEXT_MUTED));
    } else {
        let mut first = true;
        slot.spacing_mut().item_spacing.x = 4.0;
        for group in chips.iter().rev() {
            if !first {
                slot.add_space(10.0);
            }
            first = false;
            for part in group.iter().rev() {
                let _ = ctl::key_cap(&mut slot, part);
            }
        }
        if custom {
            let (r, resp) = slot.allocate_exact_size(Vec2::splat(18.0), Sense::click());
            let g = slot.painter().layout_no_wrap("↺".into(), egui::FontId::proportional(13.0), ui_theme::TEXT_MUTED);
            slot.painter().galley(r.center() - g.size() * 0.5, g, ui_theme::TEXT_MUTED);
            if resp.clicked() {
                click = RowClick::Reset;
            }
        }
    }
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, ui_theme::BORDER));
    if rebindable && click == RowClick::None {
        let resp = ui.interact(rect, ui.scope_id().with(("rebind", action.id())), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            click = RowClick::Rebind;
        }
    }
    click
}

fn draw_preview(ui: &mut Ui, config: &Config) {
    let shape = match config.cursor_shape {
        CursorShapePref::Block => "block",
        CursorShapePref::Bar => "bar",
        CursorShapePref::Underline => "underline",
    };
    let accent =
        ui_theme::parse_hex_color(&config.accent).unwrap_or(ui_theme::accent_color());
    let caption = format!(
        "{} · {:.0} px · line height {:.1} · {} cursor",
        config.terminal_font, config.font_size, config.line_height, shape
    );
    // Fixed height: a right-to-left layout inside the scroll area takes the remaining height.
    let w = ui.available_width();
    let label_h = 16.0;
    let box_h = 112.0;
    let gap = 6.0;
    let (block, _) = ui.allocate_exact_size(Vec2::new(w, label_h + gap + box_h), Sense::hover());
    // Use the scroll area's clip, not a parent painter that still covers the header.
    let clip = ui.clip_rect();
    let painter = ui.painter().with_clip_rect(clip);
    let small = egui::TextStyle::Small.resolve(ui.style());
    let label = painter.layout_no_wrap("PREVIEW".into(), small.clone(), ui_theme::TEXT_MUTED);
    painter.galley(block.left_top(), label, ui_theme::TEXT_MUTED);
    let cap = painter.layout_no_wrap(caption, small, ui_theme::TEXT_MUTED);
    painter.galley(
        egui::pos2(block.right() - cap.size().x, block.top()),
        cap,
        ui_theme::TEXT_MUTED,
    );
    let box_rect = Rect::from_min_size(
        egui::pos2(block.left(), block.top() + label_h + gap),
        Vec2::new(w, box_h),
    );
    painter.rect_stroke(
        box_rect,
        CornerRadius::same(8),
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::epaint::StrokeKind::Inside,
    );
    let inner = box_rect.shrink(12.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(inner.intersect(clip));
    let gap = (config.font_size * (config.line_height - 1.0)).max(2.0);
    child.spacing_mut().item_spacing.y = gap;
    let font = egui::FontId::new(config.font_size, egui::FontFamily::Monospace);
    let lines: [(&str, Color32); 4] = [
        ("PS C:\\Programacion\\Terminal> cargo build --release", TEXT),
        ("PS C:\\Programacion\\Terminal> git diff --stat src/ui/sidebar.rs", TEXT),
        ("+ 42  - 7   src/ui/sidebar.rs", Color32::from_rgb(0x3D, 0xDC, 0x97)),
        ("PS C:\\Programacion\\Terminal> ", TEXT),
    ];
    for (i, (text, color)) in lines.iter().enumerate() {
        let row = child.label(RichText::new(*text).font(font.clone()).color(*color));
        if i + 1 == lines.len() {
            let r = row.rect;
            let cursor_rect = match config.cursor_shape {
                CursorShapePref::Block => egui::Rect::from_min_size(
                    egui::pos2(r.right(), r.top()),
                    egui::vec2(config.font_size * 0.55, r.height()),
                ),
                CursorShapePref::Bar => egui::Rect::from_min_size(
                    egui::pos2(r.right(), r.top() + 2.0),
                    egui::vec2(2.0, r.height() - 4.0),
                ),
                CursorShapePref::Underline => egui::Rect::from_min_max(
                    egui::pos2(r.right(), r.bottom() - 2.0),
                    egui::pos2(r.right() + config.font_size * 0.55, r.bottom()),
                ),
            };
            child.painter().rect_filled(cursor_rect, 0.0, accent);
        }
    }
}

fn nav_row(ui: &mut Ui, icon: Icon, label: &str, badge: Option<usize>, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if selected || resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(8), ui_theme::SURFACE_2);
    }
    let ig = ui.painter().layout_no_wrap(
        icon.codepoint().to_string(),
        egui::FontId::new(14.0, egui::FontFamily::Name(ui_theme::FONT_ICONS.into())),
        ui_theme::TEXT_MUTED,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 10.0, rect.center().y - ig.size().y * 0.5),
        ig,
        ui_theme::TEXT_MUTED,
    );
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::TextStyle::Body.resolve(ui.style()),
        TEXT,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 32.0, rect.center().y - galley.size().y * 0.5),
        galley,
        TEXT,
    );
    if let Some(n) = badge {
        let g = ui.painter().layout_no_wrap(
            n.to_string(),
            egui::TextStyle::Small.resolve(ui.style()),
            ui_theme::TEXT_MUTED,
        );
        ui.painter().galley(
            egui::pos2(rect.right() - g.size().x - 10.0, rect.center().y - g.size().y * 0.5),
            g,
            ui_theme::TEXT_MUTED,
        );
    }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_jumps_to_the_category_that_has_the_row() {
        let rows = [
            (Section::Appearance, "Font size"),
            (Section::Terminal, "Default profile"),
        ];
        assert_eq!(section_for_query(Section::Appearance, "profile", &rows), Section::Terminal);
        assert_eq!(section_for_query(Section::Terminal, "font", &rows), Section::Appearance);
        assert_eq!(section_for_query(Section::Appearance, "", &rows), Section::Appearance);
    }

    /// Draws the open settings pane for one frame at 1000x700.
    fn pane_frame(
        ctx: &egui::Context,
        m: &mut SettingsModal,
        cfg: &mut Config,
        updates: &mut crate::update::UpdateState,
        events: Vec<egui::Event>,
    ) {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1000.0, 700.0));
        let raw = egui::RawInput {
            screen_rect: Some(rect),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            m.draw_pane(ui, rect, cfg, &[], std::path::Path::new(""), true, updates, false);
        });
        out.textures_delta.clear();
    }

    fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn typing_goes_to_the_focused_search_box_only() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut cfg = Config::default();
        let mut updates = crate::update::UpdateState::load();
        let mut m = SettingsModal {
            open: true,
            section: Section::Keyboard,
            ..SettingsModal::default()
        };
        pane_frame(&ctx, &mut m, &mut cfg, &mut updates, vec![]);

        let center_of = |id| ctx.read_response(id).expect("search box drawn").rect.center();
        let kb = center_of(ctl::shortcuts_search_id());
        let settings = center_of(ctl::settings_search_id());
        pane_frame(&ctx, &mut m, &mut cfg, &mut updates, click_at(kb));
        pane_frame(&ctx, &mut m, &mut cfg, &mut updates, vec![]);
        assert_eq!(
            ctx.memory(|mm| mm.focused()),
            Some(ctl::shortcuts_search_id()),
            "click focuses Keyboard search"
        );
        pane_frame(&ctx, &mut m, &mut cfg, &mut updates, vec![egui::Event::Text("clo".into())]);
        assert_eq!(m.shortcut_query, "clo", "Keyboard search takes the keys");
        assert!(m.query.is_empty(), "settings search must stay empty");

        pane_frame(&ctx, &mut m, &mut cfg, &mut updates, click_at(settings));
        pane_frame(&ctx, &mut m, &mut cfg, &mut updates, vec![]);
        assert_eq!(
            ctx.memory(|mm| mm.focused()),
            Some(ctl::settings_search_id()),
            "click moves focus to settings search"
        );
        pane_frame(&ctx, &mut m, &mut cfg, &mut updates, vec![egui::Event::Text("x".into())]);
        assert_eq!(m.query, "x", "settings search takes the keys");
        assert_eq!(m.shortcut_query, "clo", "Keyboard search must not change");
    }

    #[test]
    fn screenshot_leaf_picks_a_category() {
        assert_eq!(section_from_leaf("keyboard"), Section::Keyboard);
        assert_eq!(section_from_leaf("shortcuts"), Section::Keyboard);
        assert_eq!(section_from_leaf("nope"), Section::Appearance);
    }

    #[test]
    fn settings_sources_avoid_raw_ui_labels() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = ["src/settings.rs", "src/settings_pages.rs", "src/settings_controls.rs"];
        const ALLOW: &[&str] = &[
            "SETTINGS",
            "PREVIEW",
            "PS C:",
            "cargo build",
            "git diff",
            "config.toml",
            "show(\"config\")",
            "Hack",
            "settings_rows",
            "settings_pane",
            "row_slot_w",
            "Esc",
            "block",
            "bar",
            "underline",
        ];
        for rel in files {
            let src = std::fs::read_to_string(root.join(rel)).unwrap();
            for line in src.lines() {
                let raw = line.contains("ctl::row(ui, \"")
                    || line.contains("section_label(ui, \"")
                    || ((line.contains("search_pill(") || line.contains("search_pill_tail("))
                        && line.contains(", \""))
                    || line.contains("if show(\"")
                    || line.contains("danger_text(ui, \"")
                    || line.contains("RichText::new(\"Reset")
                    || line.contains("outline_button(ui, None, \"");
                if !raw || line.contains("(ui, text, hint,") {
                    continue;
                }
                let ok = line.trim_start().starts_with("//")
                    || ALLOW.iter().any(|a| line.contains(a))
                    || line.contains("draw_preview")
                    || line.contains("shortcut_row")
                    || line.contains("key_cap");
                assert!(ok, "{rel}: raw UI string line: {line}");
            }
        }
    }

    #[test]
    fn custom_editor_row_shows_only_for_custom_editor_mode() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut updates = crate::update::UpdateState::load();
        for lang in [Language::En, Language::Es] {
            let mut has_label = |mode: crate::config::OpenFilesIn| -> bool {
                let mut cfg = Config {
                    language: lang,
                    open_files_in: mode,
                    ..Config::default()
                };
                let mut m = SettingsModal {
                    open: true,
                    section: Section::Files,
                    ..SettingsModal::default()
                };
                let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1000.0, 700.0));
                let raw = egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    m.draw_pane(ui, rect, &mut cfg, &[], std::path::Path::new(""), true, &mut updates, false);
                });
                let target = t(lang, Key::SetCustomEditor);
                let found = out.shapes.iter().any(|s| {
                    matches!(&s.shape, egui::Shape::Text(txt) if txt.galley.job.text == target)
                });
                out.textures_delta.clear();
                found
            };
            assert!(!has_label(crate::config::OpenFilesIn::AnkarViewer));
            assert!(has_label(crate::config::OpenFilesIn::CustomEditor));
        }
    }

    #[test]
    fn custom_new_tab_path_row_shows_only_for_custom_mode_and_stays_clean_without_edits() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut updates = crate::update::UpdateState::load();
        for lang in [Language::En, Language::Es] {
            let mut has_label = |mode: crate::config::NewTabDirectory| -> (bool, bool) {
                let mut cfg = Config {
                    language: lang,
                    new_tab_directory: mode,
                    new_tab_custom_path: r"C:\Projects".into(),
                    ..Config::default()
                };
                let mut m = SettingsModal {
                    open: true,
                    section: Section::Terminal,
                    ..SettingsModal::default()
                };
                let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1000.0, 900.0));
                let raw = egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    m.draw_pane(ui, rect, &mut cfg, &[], std::path::Path::new(""), true, &mut updates, false);
                });
                let target = t(lang, Key::SetCustomNewTabPath);
                let found = out.shapes.iter().any(|s| {
                    matches!(&s.shape, egui::Shape::Text(txt) if txt.galley.job.text == target)
                });
                out.textures_delta.clear();
                (found, m.dirty)
            };
            assert_eq!(has_label(crate::config::NewTabDirectory::SameAsCurrent), (false, false));
            assert_eq!(has_label(crate::config::NewTabDirectory::Home), (false, false));
            assert_eq!(has_label(crate::config::NewTabDirectory::Custom), (true, false));
        }
    }

    #[test]
    fn shell_integration_toggle_renders_without_clipping_in_en_and_es() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut updates = crate::update::UpdateState::load();
        for lang in [Language::En, Language::Es] {
            let mut cfg = Config {
                language: lang,
                ..Config::default()
            };
            let mut m = SettingsModal {
                open: true,
                section: Section::Terminal,
                ..SettingsModal::default()
            };
            let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1000.0, 900.0));
            let raw = egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                m.draw_pane(ui, rect, &mut cfg, &[], std::path::Path::new(""), true, &mut updates, false);
            });
            let target = t(lang, Key::SetShellIntegration);
            let label = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(txt) if txt.galley.job.text == target => Some(txt),
                _ => None,
            });
            let txt = label.unwrap_or_else(|| panic!("missing {target:?} in {lang:?}"));
            let right = txt.pos.x + txt.galley.rect.width();
            assert!(right <= rect.right() + 0.5, "label clipped: {right} > {}", rect.right());
            assert!(!m.dirty);
            out.textures_delta.clear();
        }
    }

    #[test]
    fn custom_startup_path_does_not_mark_dirty_when_unchanged() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut updates = crate::update::UpdateState::load();
        let mut cfg = Config {
            startup_directory: crate::config::StartupDirectory::Custom,
            startup_custom_path: r"C:\Work".into(),
            ..Config::default()
        };
        let mut m = SettingsModal {
            open: true,
            section: Section::Terminal,
            ..SettingsModal::default()
        };
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1000.0, 900.0));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| {
            m.draw_pane(ui, rect, &mut cfg, &[], std::path::Path::new(""), false, &mut updates, false);
        });
        out.textures_delta.clear();
        assert!(!m.dirty, "unchanged Custom startup path must not rewrite config.toml every frame");
    }

    #[test]
    fn reset_section_restores_all_seven_categories_to_config_defaults() {
        use crate::config::*;
        let def = Config::default();
        let mut cfg = Config {
            // Appearance
            font_size: 20.0,
            accent: "#0F8CEC".into(),
            terminal_font: "Consolas".into(),
            line_height: 1.8,
            cursor_shape: CursorShapePref::Bar,
            cursor_blink: !def.cursor_blink,
            language: if def.language == Language::En { Language::Es } else { Language::En },
            terminal_padding: 20.0,
            default_sidebar_width: 380.0,
            sidebar_width: 380.0,
            dim_inactive_panes: !def.dim_inactive_panes,
            focus_pane_on_hover: !def.focus_pane_on_hover,
            ui_animations: UiAnimations::Reduced,
            window_opacity: 80.0,
            window_backdrop: WindowBackdrop::Mica,
            // Terminal
            default_shell: "cmd".into(),
            startup_directory: StartupDirectory::Custom,
            startup_custom_path: r"C:\Start".into(),
            new_tab_directory: NewTabDirectory::Custom,
            new_tab_custom_path: r"C:\New".into(),
            scrollback_lines: 9999,
            scroll_speed: 9,
            copy_on_select: !def.copy_on_select,
            right_click: RightClickMode::Paste,
            confirm_multiline_paste: !def.confirm_multiline_paste,
            osc52_write: !def.osc52_write,
            shell_integration: !def.shell_integration,
            mouse_reporting: !def.mouse_reporting,
            alternate_scroll: !def.alternate_scroll,
            word_separators: "x".into(),
            bell: BellMode::Visual,
            confirm_close_running: !def.confirm_close_running,
            warn_quit_running: !def.warn_quit_running,
            // Sessions
            restore_sessions_on_start: !def.restore_sessions_on_start,
            new_tab_placement: NewTabPlacement::AtEnd,
            sidebar_default_view: SidebarDefaultView::Files,
            group_sessions_by_project: !def.group_sessions_by_project,
            show_pinned_section: !def.show_pinned_section,
            show_launchers: !def.show_launchers,
            show_status_glyphs: !def.show_status_glyphs,
            waiting_timeout_secs: 123,
            show_home_tab: !def.show_home_tab,
            // Notifications
            in_app_toasts: !def.in_app_toasts,
            toast_duration_secs: 12,
            notifications: !def.notifications,
            notify_only_unfocused: !def.notify_only_unfocused,
            notify_agent_waiting: !def.notify_agent_waiting,
            notify_long_job_finished: !def.notify_long_job_finished,
            long_job_threshold_secs: 120,
            // Files
            open_files_in: OpenFilesIn::DefaultApp,
            files_custom_editor: "code".into(),
            syntax_theme: "Solarized (dark)".into(),
            show_hidden_files: !def.show_hidden_files,
            show_line_numbers: !def.show_line_numbers,
            word_wrap: !def.word_wrap,
            viewer_font_size: 18.0,
            // Updates
            check_updates: !def.check_updates,
            log_level: "debug".into(),
            // Keyboard
            ctrl_tab_behavior: CtrlTabBehavior::MostRecent,
            ..Config::default()
        };
        cfg.launchers[0].enabled = false;
        cfg.shortcuts.insert(Action::NewSession.id().into(), vec!["Ctrl+Shift+Y".into()]);

        let mut m = SettingsModal {
            section: Section::Appearance,
            ..Default::default()
        };
        m.reset_section(&mut cfg);
        assert_eq!(cfg.font_size, def.font_size);
        assert_eq!(cfg.cursor_blink, def.cursor_blink);
        assert_eq!(cfg.language, def.language);
        assert_eq!(cfg.window_backdrop, def.window_backdrop);
        assert_eq!(cfg.default_shell, "cmd", "other sections untouched");

        m.section = Section::Terminal;
        m.reset_section(&mut cfg);
        assert_eq!(cfg.default_shell, def.default_shell);
        assert_eq!(cfg.bell, def.bell);
        assert_eq!(cfg.scrollback_lines, def.scrollback_lines);
        assert_eq!(cfg.osc52_write, def.osc52_write);
        assert_eq!(cfg.waiting_timeout_secs, 123, "other sections untouched");

        m.section = Section::Sessions;
        m.reset_section(&mut cfg);
        assert_eq!(cfg.waiting_timeout_secs, def.waiting_timeout_secs);
        assert_eq!(cfg.show_home_tab, def.show_home_tab);
        assert!(cfg.launchers.iter().all(|l| l.enabled));
        assert_eq!(cfg.notifications, !def.notifications, "other sections untouched");

        m.section = Section::Notifications;
        m.reset_section(&mut cfg);
        assert_eq!(cfg.notifications, def.notifications);
        assert_eq!(cfg.in_app_toasts, def.in_app_toasts);
        assert_eq!(cfg.long_job_threshold_secs, def.long_job_threshold_secs);
        assert_eq!(cfg.open_files_in, OpenFilesIn::DefaultApp, "other sections untouched");

        m.section = Section::Files;
        m.reset_section(&mut cfg);
        assert_eq!(cfg.open_files_in, def.open_files_in);
        assert_eq!(cfg.viewer_font_size, def.viewer_font_size);
        assert_eq!(cfg.syntax_theme, def.syntax_theme);
        assert_eq!(cfg.log_level, "debug", "other sections untouched");

        m.section = Section::Updates;
        m.reset_section(&mut cfg);
        assert_eq!(cfg.check_updates, def.check_updates);
        assert_eq!(cfg.log_level, def.log_level);
        assert_eq!(cfg.ctrl_tab_behavior, CtrlTabBehavior::MostRecent, "other sections untouched");

        m.section = Section::Keyboard;
        m.reset_section(&mut cfg);
        assert!(cfg.shortcuts.is_empty());
        assert_eq!(cfg.ctrl_tab_behavior, def.ctrl_tab_behavior);
    }

    #[test]
    fn nsis_installer_wiring_and_uninstall_cleanup() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let nsi = std::fs::read_to_string(root.join("installer/ankar.nsi"))
            .expect("read installer/ankar.nsi");

        let on_init_start = nsi.find("Function .onInit").expect("Function .onInit");
        let on_init_rest = &nsi[on_init_start..];
        let on_init_end = on_init_rest.find("FunctionEnd").expect("FunctionEnd for .onInit");
        let on_init_body = &on_init_rest[..on_init_end];
        assert!(
            !on_init_body.contains("Call CloseRunningAnkar"),
            ".onInit must not force-kill running Ankar before Welcome/Cancel"
        );
        assert!(on_init_body.contains("DesktopComponent"));
        assert!(on_init_body.contains("ExplorerComponent"));
        assert!(on_init_body.contains("PathComponent"));

        let core_start = nsi
            .find("Section \"$(ANKAR_SEC_CORE)\" SecCore")
            .expect("SecCore");
        let core_rest = &nsi[core_start..];
        let core_end = core_rest.find("SectionEnd").expect("SectionEnd for SecCore");
        assert!(
            core_rest[..core_end].contains("Call CloseRunningAnkar"),
            "SecCore should close running Ankar once installation starts"
        );

        let un_start = nsi.find("Section \"Uninstall\"").expect("Section Uninstall");
        let un_rest = &nsi[un_start..];
        let un_end = un_rest.find("SectionEnd").expect("SectionEnd for Uninstall");
        assert!(
            un_rest[..un_end]
                .contains("DeleteRegValue HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Run\" \"Ankar\""),
            "Uninstall must remove the Run startup registry value"
        );
    }

    #[test]
    fn portable_updates_page_hides_check_now_and_shows_disabled_note() {
        for lang in [Language::En, Language::Es] {
            let ctx = egui::Context::default();
            ui_theme::apply(&ctx);
            let mut cfg = Config {
                language: lang,
                ..Config::default()
            };
            let mut updates = crate::update::UpdateState::load();
            let mut m = SettingsModal::default();
            let expected = t(lang, Key::UpdatePortableDisabled);
            let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(820.0, 640.0));
            let raw = egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                m.draw_updates_with_portable(
                    ui,
                    &mut cfg,
                    std::path::Path::new("C:\\portable\\config.toml"),
                    &mut updates,
                    &|_| true,
                    true,
                );
            });
            out.textures_delta.clear();
            let texts: Vec<String> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(ts) => Some(ts.galley.job.text.clone()),
                    _ => None,
                })
                .collect();
            let hits = texts.iter().filter(|s| s.as_str() == expected).count();
            assert_eq!(hits, 2, "expected disabled note on both update rows for {lang:?}");
            assert!(!updates.checking());
        }
    }
}
