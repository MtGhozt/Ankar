//! Settings page. Full central area; the sessions sidebar hides while it is open.

use crate::config::{Config, CursorShapePref, UiAnimations, WindowBackdrop};
use crate::term_fonts::monospace_font_names;
use crate::dotmatrix;
use crate::i18n::{self, t, Key, Language};
use crate::settings_controls as ctl;
use crate::shell::ShellProfile;
use crate::shortcuts::reference_shortcuts;
use crate::ui_theme::{self, Icon, BG, TEXT};
use egui::{Color32, CornerRadius, Key as EKey, Modifiers, Rect, RichText, Sense, Stroke, Ui, Vec2};

const NAV_W: f32 = 200.0;
pub(crate) const SETTINGS_PANE_MIN_W: f32 = 420.0;
const TITLE_DOT_PX: f32 = 16.0 / 7.0;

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

fn section_meta(section: Section) -> (&'static str, &'static str) {
    match section {
        Section::Appearance => ("Appearance", "Colors, fonts, cursor and window."),
        Section::Terminal => ("Terminal", "Shell profile and paste."),
        Section::Sessions => ("Sessions & Sidebar", "Projects, pins and the session list."),
        Section::Notifications => ("Notifications", "Toasts when a long job finishes."),
        Section::Keyboard => ("Keyboard", "Click a shortcut to rebind it. Esc cancels."),
        Section::Files => ("Files", "Viewer and links."),
        Section::Updates => ("Updates & About", "Update check and the config file."),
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
    files_ignore: String,
    dirty: bool,
    appearance_refresh: bool,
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
            files_ignore: String::new(),
            dirty: false,
            appearance_refresh: false,
        }
    }
}

pub enum SettingsAction {
    OpenConfigInExplorer,
    OpenConfigInViewer,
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
        if self.focused {
            ui.memory_mut(|m| m.request_focus(id));
        }
        ui.painter().rect_filled(rect, CornerRadius::ZERO, BG);
        let catalog = catalog(config.language);
        let refs: Vec<(Section, &str)> = catalog.iter().map(|(s, l)| (*s, l.as_str())).collect();
        if self.query != self.query_applied {
            self.section = section_for_query(self.section, &self.query, &refs);
            self.query_applied.clone_from(&self.query);
        }
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(16.0)));
        inner.set_clip_rect(rect.intersect(ui.clip_rect()));
        let full = inner.available_rect_before_wrap();
        let nav = Rect::from_min_size(full.min, Vec2::new(NAV_W, full.height()));
        let content = Rect::from_min_max(egui::pos2(nav.right() + 28.0, full.top()), full.max);
        let mut nav_ui = inner.new_child(egui::UiBuilder::new().max_rect(nav));
        self.draw_nav(&mut nav_ui);
        let mut content_ui = inner.new_child(egui::UiBuilder::new().max_rect(content));
        let action = self.draw_content(
            &mut content_ui,
            config,
            profiles,
            config_path,
            can_save,
            updates,
        );
        let closed = ui.input_mut(|i| i.consume_key(Modifiers::NONE, EKey::Escape)) && self.focused;
        if closed {
            self.close();
        }
        (closed, action)
    }

    fn draw_nav(&mut self, ui: &mut Ui) {
        let title_line = dotmatrix::measure("SETTINGS", TITLE_DOT_PX).y;
        let (title_rect, _) = ui.allocate_exact_size(Vec2::new(NAV_W - 8.0, title_line), Sense::hover());
        dotmatrix::paint(ui.painter(), title_rect.left_top(), "SETTINGS", TITLE_DOT_PX, TEXT);
        ui.add_space(14.0);
        ctl::search_pill(ui, &mut self.query, "Search settings");
        ui.add_space(12.0);
        let n = reference_shortcuts().len();
        for section in SECTIONS {
            let badge = (section == Section::Keyboard).then_some(n);
            if nav_row(
                ui,
                section_icon(section),
                section_meta(section).0,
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
        let (title, subtitle) = section_meta(self.section);
        let reset_label = if self.section == Section::Keyboard {
            "Reset all"
        } else {
            "Reset section"
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(22.0).strong().color(TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ctl::outline_button(ui, Some(Icon::LoaderCircle), reset_label).clicked() {
                    self.reset_section(config);
                }
            });
        });
        ui.label(ui_theme::text_sub(subtitle));
        ui.add_space(8.0);
        let q = self.query.trim().to_lowercase();
        let show = |label: &str| q.is_empty() || label.to_lowercase().contains(&q);
        let mut action = None;
        egui::ScrollArea::vertical()
            .id_salt("settings_rows")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                action = match self.section {
                    Section::Appearance => self.draw_appearance(ui, config, &show),
                    Section::Terminal => self.draw_terminal(ui, config, profiles, &show),
                    Section::Sessions => {
                        if show("Pinned sessions") {
                            ctl::row(ui, "Pinned sessions", "Pins stay on the left of the tab strip.", |_| {});
                        }
                        None
                    }
                    Section::Notifications => self.draw_notifications(ui, config, &show),
                    Section::Keyboard => self.draw_keyboard(ui, config.language, &show),
                    Section::Files => self.draw_files(ui, config, &show),
                    Section::Updates => self.draw_updates(ui, config, config_path, updates, &show),
                };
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
        action
    }

    fn reset_section(&mut self, config: &mut Config) {
        match self.section {
            Section::Appearance => {
                config.font_size = ui_theme::DEFAULT_TERM_FONT;
                config.accent = "#EDEDED".into();
                config.terminal_font = "Hack".into();
                config.line_height = 1.2;
                config.cursor_shape = CursorShapePref::Block;
                config.cursor_blink = false;
                config.terminal_padding = 12.0;
                config.default_sidebar_width = 300.0;
                config.sidebar_width = Config::clamp_sidebar_width(300.0);
                config.dim_inactive_panes = true;
                config.focus_pane_on_hover = false;
                config.ui_animations = UiAnimations::On;
                config.window_opacity = 100.0;
                config.window_backdrop = WindowBackdrop::None;
                self.dirty = true;
            }
            Section::Terminal => {
                config.confirm_multiline_paste = false;
                self.dirty = true;
            }
            Section::Notifications => {
                config.notifications = true;
                self.dirty = true;
            }
            Section::Files => {
                config.osc52_write = true;
                self.files_ignore.clear();
                self.dirty = true;
            }
            Section::Updates => {
                config.check_updates = true;
                self.dirty = true;
            }
            Section::Keyboard | Section::Sessions => {}
        }
    }

    fn draw_appearance(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        if show("Preview") {
            draw_preview(ui, config);
        }
        if show("Accent color") {
            ctl::section_label(ui, "Color");
            let accent = config.accent.clone();
            ctl::row(
                ui,
                "Accent color",
                "Focus rings, selection and cursor tint. Red stays reserved for needs you.",
                |ui| {
                    if let Some(id) = ctl::swatches(ui, &accent, &SWATCHES) {
                        config.accent = id.to_string();
                        config.sanitize_accent();
                        self.dirty = true;
                    }
                },
            );
        }
        if show("Terminal font") || show("Font size") || show("Line height") {
            ctl::section_label(ui, "Text");
        }
        if show("Terminal font") {
            let fonts: Vec<String> = monospace_font_names().to_vec();
            let current = if fonts.iter().any(|f| f.eq_ignore_ascii_case(&config.terminal_font)) {
                config.terminal_font.clone()
            } else {
                fonts.first().cloned().unwrap_or_else(|| "Hack".into())
            };
            ctl::row(ui, "Terminal font", "Monospace font used in terminal panes.", |ui| {
                if let Some(i) = ctl::select(ui, "term_font", &current, &fonts) {
                    if let Some(name) = fonts.get(i) {
                        config.terminal_font.clone_from(name);
                        self.dirty = true;
                    }
                }
            });
        }
        if show("Font size") {
            let (min, max) = (ui_theme::MIN_TERM_FONT, ui_theme::MAX_TERM_FONT);
            ctl::row(ui, "Font size", "Also Ctrl+= / Ctrl+- / Ctrl+0.", |ui| {
                let text = format!("{:.0} px", config.font_size);
                if ctl::slider(ui, &mut config.font_size, min..=max, &text) {
                    self.dirty = true;
                }
            });
        }
        if show("Line height") {
            ctl::row(ui, "Line height", "Space between terminal rows.", |ui| {
                let text = format!("{:.2}", config.line_height);
                if ctl::slider(ui, &mut config.line_height, 1.0..=2.0, &text) {
                    config.line_height = Config::clamp_line_height(config.line_height);
                    self.dirty = true;
                }
            });
        }
        let blink_label = t(config.language, Key::BlinkingCursor);
        let blink_hint = t(config.language, Key::BlinkingCursorHint);
        let language = t(config.language, Key::Language);
        if show("Cursor shape") || show(blink_label) {
            ctl::section_label(ui, "Cursor");
        }
        if show("Cursor shape") {
            ctl::row(ui, "Cursor shape", "Used unless the program sets its own.", |ui| {
                if let Some(i) =
                    ctl::segmented(ui, &["Block", "Bar", "Underline"], config.cursor_shape.segmented_index())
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
        let opacity_label = "Window opacity";
        let backdrop_label = "Window backdrop";
        if show("Terminal padding")
            || show("Default sidebar width")
            || show("Dim inactive panes")
            || show("Focus pane on hover")
            || show("UI animations")
            || show(opacity_label)
            || show(backdrop_label)
            || show(language)
        {
            ctl::section_label(ui, "Window & layout");
        }
        if show("Terminal padding") {
            ctl::row(ui, "Terminal padding", "Inset before the first terminal column.", |ui| {
                let text = format!("{:.0} px", config.terminal_padding);
                if ctl::slider(ui, &mut config.terminal_padding, 0.0..=24.0, &text) {
                    config.terminal_padding = Config::clamp_terminal_padding(config.terminal_padding);
                    self.dirty = true;
                }
            });
        }
        if show("Default sidebar width") {
            ctl::row(ui, "Default sidebar width", "Width the sidebar opens with.", |ui| {
                let text = format!("{:.0} px", config.default_sidebar_width);
                if ctl::slider(ui, &mut config.default_sidebar_width, 220.0..=480.0, &text) {
                    config.default_sidebar_width =
                        Config::clamp_sidebar_width(config.default_sidebar_width);
                    config.sidebar_width = config.default_sidebar_width;
                    self.dirty = true;
                }
            });
        }
        if show("Dim inactive panes") {
            ctl::row(ui, "Dim inactive panes", "Unfocused splits draw dimmer.", |ui| {
                if ctl::toggle(ui, &mut config.dim_inactive_panes) {
                    self.dirty = true;
                }
            });
        }
        if show("Focus pane on hover") {
            ctl::row(
                ui,
                "Focus pane on hover",
                "Move keyboard focus when the pointer enters a split.",
                |ui| {
                    if ctl::toggle(ui, &mut config.focus_pane_on_hover) {
                        self.dirty = true;
                    }
                },
            );
        }
        if show("UI animations") {
            let idx = match config.ui_animations {
                UiAnimations::On => 0,
                UiAnimations::Reduced => 1,
            };
            ctl::row(ui, "UI animations", "Panel slides, toasts and status dots.", |ui| {
                if let Some(i) = ctl::segmented(ui, &["On", "Reduced"], idx) {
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
                "Whole-window alpha via a layered window; UI text is drawn opaque in the buffer.",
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
            let current = match config.window_backdrop {
                WindowBackdrop::None => "None",
                WindowBackdrop::Mica => "Mica",
                WindowBackdrop::Acrylic => "Acrylic",
            };
            let opts = ["None".into(), "Mica".into(), "Acrylic".into()];
            ctl::row(
                ui,
                backdrop_label,
                "Windows 11 Mica or Acrylic behind the client area (DWM).",
                |ui| {
                    if let Some(i) = ctl::select(ui, "win_backdrop", current, &opts) {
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
        if show(language) {
            let current = i18n::endonym(config.language).to_string();
            let opts = vec![
                i18n::endonym(Language::En).to_string(),
                i18n::endonym(Language::Es).to_string(),
            ];
            ctl::row(ui, language, "", |ui| {
                if let Some(i) = ctl::select(ui, "ui_language", &current, &opts) {
                    config.language = [Language::En, Language::Es][i];
                    self.dirty = true;
                }
            });
        }
        None
    }

    fn draw_terminal(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        profiles: &[ShellProfile],
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        let profile = t(config.language, Key::DefaultProfile);
        let paste = t(config.language, Key::ConfirmMultilinePaste);
        if show(profile) {
            let current = profiles
                .iter()
                .find(|p| p.id == config.default_shell)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| config.default_shell.clone());
            let opts: Vec<String> = profiles.iter().map(|p| p.name.clone()).collect();
            ctl::row(ui, profile, "Shell used for a new session.", |ui| {
                if let Some(i) = ctl::select(ui, "default_shell", &current, &opts) {
                    if let Some(p) = profiles.get(i) {
                        config.default_shell = p.id.clone();
                        self.dirty = true;
                    }
                }
            });
        }
        if show(paste) {
            ctl::row(ui, paste, "", |ui| {
                if ctl::toggle(ui, &mut config.confirm_multiline_paste) {
                    self.dirty = true;
                }
            });
        }
        None
    }

    fn draw_notifications(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        if show("Desktop notifications") {
            ctl::row(
                ui,
                "Desktop notifications",
                "Toast when a long job finishes while Ankar is unfocused.",
                |ui| {
                    if ctl::toggle(ui, &mut config.notifications) {
                        self.dirty = true;
                    }
                },
            );
        }
        None
    }

    fn draw_keyboard(
        &mut self,
        ui: &mut Ui,
        lang: Language,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        let n = reference_shortcuts().len();
        ctl::search_pill(ui, &mut self.query, "Search shortcuts");
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(ui_theme::text_sub(format!("{n} shortcuts")));
            });
        });
        ui.add_space(8.0);
        let mut last = None;
        for row in reference_shortcuts() {
            let label = t(lang, row.label);
            if !show(label) {
                continue;
            }
            if last != Some(row.group) {
                last = Some(row.group);
                ctl::section_label(ui, t(lang, row.group));
            }
            let chord = chord_text(lang, row.chord);
            ctl::row(ui, label, "", |ui| {
                for part in chord.split('+') {
                    let part = part.trim();
                    if !part.is_empty() {
                        ctl::key_cap(ui, part);
                    }
                }
            });
        }
        None
    }

    fn draw_files(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        if show("Ignore pattern") {
            ctl::row(ui, "Ignore pattern", "Not saved yet.", |ui| {
                ctl::underline_text(ui, &mut self.files_ignore, "glob");
            });
        }
        if show("OSC 52 clipboard write") {
            ctl::row(
                ui,
                "OSC 52 clipboard write",
                "Programs may write the clipboard. Reads stay refused.",
                |ui| {
                    if ctl::toggle(ui, &mut config.osc52_write) {
                        self.dirty = true;
                    }
                },
            );
        }
        None
    }

    fn draw_updates(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        config_path: &std::path::Path,
        updates: &mut crate::update::UpdateState,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        let mut action = None;
        let check = t(config.language, Key::CheckUpdatesStartup);
        if show(check) {
            ctl::row(ui, check, "", |ui| {
                if ctl::toggle(ui, &mut config.check_updates) {
                    self.dirty = true;
                }
            });
            updates.draw_settings(ui, config.language);
            ui.add_space(8.0);
        }
        let file = t(config.language, Key::ConfigFile);
        if show(file) || show("config") {
            ctl::section_label(ui, file);
            ui.label(ui_theme::text_sub(config_path.display().to_string()));
            ui.horizontal(|ui| {
                let name = config_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "config.toml".into());
                if ctl::outline_button(
                    ui,
                    None,
                    &i18n::fill(config.language, Key::OpenNamed, "{name}", &name),
                )
                .clicked()
                {
                    action = Some(SettingsAction::OpenConfigInExplorer);
                }
                if ctl::outline_button(ui, None, t(config.language, Key::ViewInAnkar)).clicked() {
                    action = Some(SettingsAction::OpenConfigInViewer);
                }
            });
        }
        action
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
        t(lang, Key::TerminalFont),
        t(lang, Key::BundledMono),
        t(lang, Key::FontSize),
    );
    let mut rows = vec![
        (Section::Appearance, "Preview".into()),
        (Section::Appearance, "Accent color".into()),
        (Section::Appearance, "Terminal font".into()),
        (Section::Appearance, "Font size".into()),
        (Section::Appearance, "Line height".into()),
        (Section::Appearance, "Cursor shape".into()),
        (Section::Appearance, t(lang, Key::BlinkingCursor).into()),
        (Section::Appearance, "Window opacity".into()),
        (Section::Appearance, "Window backdrop".into()),
        (Section::Appearance, "Terminal padding".into()),
        (Section::Appearance, "Default sidebar width".into()),
        (Section::Appearance, "Dim inactive panes".into()),
        (Section::Appearance, "Focus pane on hover".into()),
        (Section::Appearance, "UI animations".into()),
        (Section::Appearance, t(lang, Key::Language).into()),
        (Section::Terminal, t(lang, Key::DefaultProfile).into()),
        (Section::Terminal, t(lang, Key::ConfirmMultilinePaste).into()),
        (Section::Sessions, "Pinned sessions".into()),
        (Section::Notifications, "Desktop notifications".into()),
        (Section::Files, "Ignore pattern".into()),
        (Section::Files, "OSC 52 clipboard write".into()),
        (Section::Updates, t(lang, Key::CheckUpdatesStartup).into()),
        (Section::Updates, t(lang, Key::ConfigFile).into()),
    ];
    for section in SECTIONS {
        rows.push((section, section_meta(section).0.to_string()));
    }
    for row in reference_shortcuts() {
        rows.push((Section::Keyboard, t(lang, row.label).to_string()));
    }
    rows
}

fn chord_text(lang: Language, chord: &str) -> &str {
    match chord {
        "Double-click tab title" => t(lang, Key::DoubleClickTitle),
        "Drag tab" => t(lang, Key::DragTab),
        other => other,
    }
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
    let painter = ui.painter();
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
    child.set_clip_rect(inner);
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

    #[test]
    fn screenshot_leaf_picks_a_category() {
        assert_eq!(section_from_leaf("keyboard"), Section::Keyboard);
        assert_eq!(section_from_leaf("shortcuts"), Section::Keyboard);
        assert_eq!(section_from_leaf("nope"), Section::Appearance);
    }
}
