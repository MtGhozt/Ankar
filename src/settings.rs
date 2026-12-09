//! Settings & shortcuts pane (Ctrl+, or title-bar gear). Same right split slot as agent usage.

use crate::config::Config;
use crate::dotmatrix;
use crate::i18n::{self, t, Key, Language};
use crate::shell::ShellProfile;
use crate::shortcuts::reference_shortcuts;
use crate::ui_theme::{self, Icon, BG, TEXT};
use egui::{
    Color32, CornerRadius, CursorIcon, Key as EKey, Modifiers, Rect, Response, RichText, Sense, Stroke, TextStyle,
    Ui, Vec2,
};

const SETTINGS_HEADER_SUBTITLE_GAP: f32 = 4.0;
const BOOL_BOX: f32 = 14.0;

fn pointing_hand_on_hover(ui: &Ui, resp: &Response) {
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

pub(crate) const SETTINGS_PANE_MIN_W: f32 = 420.0;

const TITLE_DOT_PX: f32 = 16.0 / 7.0;

#[derive(Default)]
pub struct SettingsModal {
    pub open: bool,
    /// Opened this frame: the app moves the pane to the active tab and closes the other panes.
    pub just_opened: bool,
    /// Last click landed in the pane: Esc closes it instead of reaching the terminal.
    pub focused: bool,
    shortcuts_tab: bool,
    shortcut_filter: String,
    dirty: bool,
}

pub enum SettingsAction {
    OpenConfigInExplorer,
    OpenConfigInViewer,
}

/// Dot-matrix title, subtitle row, and close. Returns true when close was clicked.
pub(crate) fn draw_settings_header(ui: &mut Ui, width: f32, language: Language) -> bool {
    let title_line = dotmatrix::measure("SETTINGS", TITLE_DOT_PX).y;
    let subtitle = t(language, Key::SettingsTitle);
    let sub_h = ui.text_style_height(&TextStyle::Small);
    let header_h = title_line + SETTINGS_HEADER_SUBTITLE_GAP + sub_h;
    let header_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(width, header_h));
    let mut closed = false;
    ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt("settings_header")
            .max_rect(header_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Min)),
        |ui| {
            ui.scope_builder(
                egui::UiBuilder::new()
                    .id_salt("settings_title_col")
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.set_max_width((width - 40.0).max(120.0));
                    let (title_rect, _) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), title_line), Sense::hover());
                    let title = t(language, Key::Settings).to_uppercase();
                    dotmatrix::paint(
                        ui.painter(),
                        title_rect.left_top(),
                        &title,
                        TITLE_DOT_PX,
                        TEXT,
                    );
                    ui.add_space(SETTINGS_HEADER_SUBTITLE_GAP);
                    ui.label(ui_theme::text_sub(subtitle));
                },
            );
            ui.allocate_ui_with_layout(
                Vec2::new((width * 0.3).max(36.0), title_line),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    let close = ui
                        .small_button(ui_theme::icon(Icon::X, 14.0, ui_theme::TEXT_MUTED))
                        .on_hover_text(t(language, Key::CloseEsc));
                    pointing_hand_on_hover(ui, &close);
                    ui_theme::paint_focus_if_keyboard(ui.painter(), &close);
                    if close.clicked() {
                        closed = true;
                    }
                },
            );
        },
    );
    closed
}

fn bool_setting(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let row_h = BOOL_BOX.max(ui.text_style_height(&TextStyle::Body));
    let (rect, mut resp) = ui.allocate_at_least(Vec2::new(ui.available_width(), row_h), Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let box_rect =
        Rect::from_center_size(egui::pos2(rect.left() + BOOL_BOX * 0.5, rect.center().y), Vec2::splat(BOOL_BOX));
    let painter = ui.painter();
    let radius = CornerRadius::same(3);
    if *value {
        painter.rect_filled(box_rect, radius, ui_theme::SURFACE_2);
        painter.rect_stroke(
            box_rect,
            radius,
            Stroke::new(ui_theme::STROKE, ui_theme::TEXT),
            egui::epaint::StrokeKind::Inside,
        );
        let c = box_rect.center();
        painter.line_segment(
            [
                egui::pos2(box_rect.left() + 3.0, c.y),
                egui::pos2(c.x - 1.0, box_rect.bottom() - 3.5),
            ],
            Stroke::new(1.5, ui_theme::TEXT),
        );
        painter.line_segment(
            [
                egui::pos2(c.x - 1.0, box_rect.bottom() - 3.5),
                egui::pos2(box_rect.right() - 2.5, box_rect.top() + 3.0),
            ],
            Stroke::new(1.5, ui_theme::TEXT),
        );
    } else {
        painter.rect_stroke(
            box_rect,
            radius,
            Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
            egui::epaint::StrokeKind::Inside,
        );
    }
    let label_galley = {
        let font_id = TextStyle::Body.resolve(ui.style());
        painter.layout_no_wrap(label.to_string(), font_id, ui_theme::TEXT)
    };
    let label_pos = egui::pos2(
        box_rect.right() + 8.0,
        rect.center().y - label_galley.size().y * 0.5,
    );
    painter.galley(label_pos, label_galley, ui_theme::TEXT);
    pointing_hand_on_hover(ui, &resp);
    resp
}

impl SettingsModal {
    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open = true;
            self.just_opened = true;
            self.focused = true;
        }
    }

    /// Screenshot tool: open Settings on Shortcuts (`keyboard` / `shortcuts`) or General.
    pub fn open_section(&mut self, shortcuts: bool) {
        self.open = true;
        self.just_opened = true;
        self.focused = true;
        self.shortcuts_tab = shortcuts;
    }

    /// Esc closes the pane. Returns true when it closed.
    pub fn esc(&mut self) -> bool {
        self.close();
        true
    }

    /// Draws the pane into `rect`. Returns `(closed, action)`.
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

        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(22.0)));
        inner.set_clip_rect(rect.intersect(ui.clip_rect()));

        let mut closed = false;
        let mut action = None;
        egui::ScrollArea::vertical()
            .id_salt("settings_page")
            .auto_shrink([false, false])
            .show(&mut inner, |ui| {
                let width = ui.available_width();
                if draw_settings_header(ui, width, config.language) {
                    closed = true;
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    tab_chip(ui, t(config.language, Key::Shortcuts), self.shortcuts_tab, || {
                        self.shortcuts_tab = true;
                    });
                    tab_chip(ui, t(config.language, Key::General), !self.shortcuts_tab, || {
                        self.shortcuts_tab = false;
                    });
                });
                ui.add_space(12.0);
                if self.shortcuts_tab {
                    draw_shortcuts(ui, &mut self.shortcut_filter, config.language);
                } else {
                    action = draw_general(
                        ui,
                        config,
                        profiles,
                        config_path,
                        can_save,
                        &mut self.dirty,
                        updates,
                    );
                }
            });

        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, EKey::Escape)) && self.focused {
            closed = true;
        }
        if closed {
            self.close();
        }
        (closed, action)
    }

    pub fn close(&mut self) {
        self.open = false;
        self.just_opened = false;
        self.focused = false;
        self.shortcut_filter.clear();
    }
}

fn tab_chip(ui: &mut Ui, label: &str, active: bool, on_click: impl FnOnce()) {
    let fill = if active {
        ui_theme::SURFACE_2
    } else {
        Color32::TRANSPARENT
    };
    let text = if active {
        ui_theme::TEXT
    } else {
        ui_theme::TEXT_MUTED
    };
    let resp = egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(ui_theme::STROKE, ui_theme::CHIP_BORDER))
        .corner_radius(CornerRadius::same(ui_theme::RADIUS_PILL))
        .inner_margin(egui::Margin::symmetric(12, 5))
        .show(ui, |ui| ui.label(RichText::new(label).size(ui_theme::SIZE_TITLE).color(text)))
        .response
        .interact(Sense::click());
    pointing_hand_on_hover(ui, &resp);
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    let enter = ui.input(|i| i.key_pressed(EKey::Enter));
    if resp.clicked() || (ui_theme::keyboard_focused(&resp) && enter) {
        on_click();
    }
}

fn chord_text(lang: Language, chord: &str) -> &str {
    match chord {
        "Double-click tab title" => t(lang, Key::DoubleClickTitle),
        "Drag tab" => t(lang, Key::DragTab),
        other => other,
    }
}

fn draw_shortcuts(ui: &mut Ui, filter: &mut String, lang: Language) {
    ui.horizontal(|ui| {
        ui.label(ui_theme::icon(Icon::Search, 14.0, ui_theme::TEXT_MUTED));
        ui.add(
            egui::TextEdit::singleline(filter)
                .hint_text(t(lang, Key::FilterShortcuts))
                .desired_width(f32::INFINITY),
        );
    });
    ui.add_space(10.0);
    let q = filter.trim().to_lowercase();
    let mut last_group = None;
    for row in reference_shortcuts() {
        let label = t(lang, row.label);
        let group = t(lang, row.group);
        let chord = chord_text(lang, row.chord);
        if !q.is_empty()
            && !label.to_lowercase().contains(&q)
            && !chord.to_lowercase().contains(&q)
            && !group.to_lowercase().contains(&q)
        {
            continue;
        }
        if last_group != Some(row.group) {
            last_group = Some(row.group);
            ui.add_space(6.0);
            ui.label(ui_theme::text_sub(group.to_uppercase()));
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            ui.set_min_height(22.0);
            ui.add_enabled(false, egui::Label::new(ui_theme::text_title(label)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !chord.is_empty() {
                    kbd_chip(ui, chord);
                }
            });
        });
    }
}

fn kbd_chip(ui: &mut Ui, text: &str) {
    egui::Frame::NONE
        .stroke(Stroke::new(1.0, ui_theme::BORDER))
        .corner_radius(CornerRadius::same(ui_theme::RADIUS_KBD))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| ui.label(ui_theme::text_kbd(text)));
}

fn draw_general(
    ui: &mut Ui,
    config: &mut Config,
    profiles: &[ShellProfile],
    config_path: &std::path::Path,
    can_save: bool,
    dirty: &mut bool,
    updates: &mut crate::update::UpdateState,
) -> Option<SettingsAction> {
    let mut action = None;
    let lang = config.language;
    ui.label(ui_theme::text_sub(t(lang, Key::Language).to_uppercase()));
    let lang_box = egui::ComboBox::from_id_salt("ui_language")
        .selected_text(i18n::endonym(config.language))
        .show_ui(ui, |ui| {
            for choice in [Language::En, Language::Es] {
                let pick = ui.selectable_value(&mut config.language, choice, i18n::endonym(choice));
                pointing_hand_on_hover(ui, &pick);
                if pick.changed() {
                    *dirty = true;
                }
            }
        });
    pointing_hand_on_hover(ui, &lang_box.response);
    ui.add_space(12.0);
    ui.label(ui_theme::text_sub(t(lang, Key::DefaultProfile).to_uppercase()));
    let current = config.default_shell.clone();
    let shell_box = egui::ComboBox::from_id_salt("default_shell")
        .selected_text(
            profiles
                .iter()
                .find(|p| p.id == current)
                .map(|p| p.name.as_str())
                .unwrap_or(&current),
        )
        .show_ui(ui, |ui| {
            for p in profiles {
                let pick = ui.selectable_value(&mut config.default_shell, p.id.clone(), p.name.as_str());
                pointing_hand_on_hover(ui, &pick);
                if pick.changed() {
                    *dirty = true;
                }
            }
        });
    pointing_hand_on_hover(ui, &shell_box.response);
    ui.add_space(12.0);
    ui.label(ui_theme::text_sub(t(lang, Key::TerminalFont).to_uppercase()));
    ui.horizontal(|ui| {
        ui.label(ui_theme::text_title("Hack"));
        ui.label(ui_theme::text_sub(t(lang, Key::BundledMono)));
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(ui_theme::text_sub(t(lang, Key::FontSize)));
        let mut size = config.font_size;
        let size_resp = ui.add(
            egui::DragValue::new(&mut size)
                .range(ui_theme::MIN_TERM_FONT..=ui_theme::MAX_TERM_FONT)
                .speed(0.25),
        );
        pointing_hand_on_hover(ui, &size_resp);
        if size_resp.changed() {
            config.font_size = size;
            *dirty = true;
        }
    });
    ui.add_space(12.0);
    let mut confirm_paste = config.confirm_multiline_paste;
    let paste_toggle = bool_setting(ui, &mut confirm_paste, t(lang, Key::ConfirmMultilinePaste));
    pointing_hand_on_hover(ui, &paste_toggle);
    if paste_toggle.changed() {
        config.confirm_multiline_paste = confirm_paste;
        *dirty = true;
    }
    ui.add_space(6.0);
    let mut check_updates = config.check_updates;
    let toggle = bool_setting(ui, &mut check_updates, t(lang, Key::CheckUpdatesStartup));
    pointing_hand_on_hover(ui, &toggle);
    if toggle.changed() {
        config.check_updates = check_updates;
        *dirty = true;
    }
    ui.add_space(6.0);
    updates.draw_settings(ui, lang);
    ui.add_space(12.0);
    ui.label(ui_theme::text_sub(t(lang, Key::ConfigFile).to_uppercase()));
    ui.horizontal_wrapped(|ui| {
        let name = config_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "config.toml".into());
        ui.label(ui_theme::text_sub(config_path.display().to_string()));
        let open_fs = ui.button(i18n::fill(lang, Key::OpenNamed, "{name}", &name));
        pointing_hand_on_hover(ui, &open_fs);
        if open_fs.clicked() {
            action = Some(SettingsAction::OpenConfigInExplorer);
        }
        let open_view = ui.button(t(lang, Key::ViewInAnkar));
        pointing_hand_on_hover(ui, &open_view);
        if open_view.clicked() {
            action = Some(SettingsAction::OpenConfigInViewer);
        }
    });
    if *dirty && can_save {
        if let Err(e) = config.save() {
            log::warn!("settings save failed: {e}");
        } else {
            *dirty = false;
        }
    }
    action
}
