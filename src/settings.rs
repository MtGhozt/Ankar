//! Settings & keyboard shortcuts modal (Ctrl+, or title-bar gear).

use crate::config::Config;
use crate::i18n::{self, t, Key, Language};
use crate::shell::ShellProfile;
use crate::shortcuts::reference_shortcuts;
use crate::ui_theme::{self, Icon};
use egui::{Color32, CornerRadius, CursorIcon, Key as EKey, Modifiers, Response, RichText, Sense, Stroke, Ui, Vec2};

fn pointing_hand_on_hover(ui: &Ui, resp: &Response) {
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

#[derive(Default)]
pub struct SettingsModal {
    pub open: bool,
    shortcuts_tab: bool,
    shortcut_filter: String,
    dirty: bool,
    /// Opening click is still in this frame's pointer input.
    block_outside_close: bool,
}

pub enum SettingsAction {
    OpenConfigInExplorer,
    OpenConfigInViewer,
}

impl SettingsModal {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.block_outside_close = true;
        } else {
            self.shortcut_filter.clear();
            self.block_outside_close = false;
        }
    }

    pub fn draw(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        profiles: &[ShellProfile],
        config_path: &std::path::Path,
        can_save: bool,
        updates: &mut crate::update::UpdateState,
    ) -> Option<SettingsAction> {
        if !self.open {
            return None;
        }
        let block_outside = std::mem::take(&mut self.block_outside_close);

        let screen = ui.ctx().viewport_rect();
        let w = (screen.width() * 0.55).clamp(420.0, 720.0);
        let h = (screen.height() * 0.62).clamp(360.0, 620.0);
        let pos = screen.center() - Vec2::new(w * 0.5, h * 0.5);

        let mut action = None;
        let modal_id = ui.scope_id().with("ankar_settings");
        let modal_rect = egui::Area::new(modal_id)
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(ui_theme::SURFACE_1)
                    .stroke(Stroke::new(1.0, ui_theme::BORDER))
                    .corner_radius(CornerRadius::same(ui_theme::RADIUS_POPUP))
                    .shadow(ui_theme::popup_shadow())
                    .inner_margin(14.0)
                    .show(ui, |ui| {
                        ui.set_min_width(w);
                        ui.set_max_width(w);
                        ui.set_min_height(h);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(ui_theme::text_title(t(config.language, Key::SettingsTitle)));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let close = ui
                                            .small_button(ui_theme::icon(
                                                Icon::X,
                                                14.0,
                                                ui_theme::TEXT_MUTED,
                                            ))
                                            .on_hover_text(t(config.language, Key::CloseEsc));
                                        pointing_hand_on_hover(ui, &close);
                                        ui_theme::paint_focus_if_keyboard(ui.painter(), &close);
                                        if close.clicked() {
                                            self.close();
                                        }
                                    },
                                );
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                tab_chip(ui, t(config.language, Key::Shortcuts), self.shortcuts_tab, || {
                                    self.shortcuts_tab = true;
                                });
                                tab_chip(ui, t(config.language, Key::General), !self.shortcuts_tab, || {
                                    self.shortcuts_tab = false;
                                });
                            });
                            ui.add_space(8.0);
                            egui::ScrollArea::vertical()
                                .max_height(h - 88.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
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
                        });
                    })
            })
            .response
            .rect;

        if block_outside {
            ui.memory_mut(|m| m.request_focus(modal_id));
        }

        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, EKey::Escape)) {
            self.close();
        }
        if !block_outside
            && ui.ctx().input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !modal_rect.contains(p))
            })
        {
            self.close();
        }
        action
    }

    fn close(&mut self) {
        self.open = false;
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
    let paste_toggle = ui.checkbox(&mut confirm_paste, t(lang, Key::ConfirmMultilinePaste));
    pointing_hand_on_hover(ui, &paste_toggle);
    if paste_toggle.changed() {
        config.confirm_multiline_paste = confirm_paste;
        *dirty = true;
    }
    ui.add_space(6.0);
    let mut check_updates = config.check_updates;
    let toggle = ui.checkbox(&mut check_updates, t(lang, Key::CheckUpdatesStartup));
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
