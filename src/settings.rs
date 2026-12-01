//! Settings & keyboard shortcuts modal (Ctrl+, or title-bar gear).

use crate::config::Config;
use crate::shell::ShellProfile;
use crate::shortcuts::reference_shortcuts;
use crate::ui_theme::{self, Icon};
use egui::{Color32, CornerRadius, CursorIcon, Key, Modifiers, Response, RichText, Sense, Stroke, Ui, Vec2};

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
                                ui.label(ui_theme::text_title("Settings & shortcuts"));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let close = ui.small_button(ui_theme::icon(
                                            Icon::X,
                                            14.0,
                                            ui_theme::TEXT_MUTED,
                                        ));
                                        pointing_hand_on_hover(ui, &close);
                                        if close.clicked() {
                                            self.close();
                                        }
                                    },
                                );
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                tab_chip(ui, "Shortcuts", self.shortcuts_tab, || {
                                    self.shortcuts_tab = true;
                                });
                                tab_chip(ui, "General", !self.shortcuts_tab, || {
                                    self.shortcuts_tab = false;
                                });
                            });
                            ui.add_space(8.0);
                            egui::ScrollArea::vertical()
                                .max_height(h - 88.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if self.shortcuts_tab {
                                        draw_shortcuts(ui, &mut self.shortcut_filter);
                                    } else {
                                        action = draw_general(
                                            ui,
                                            config,
                                            profiles,
                                            config_path,
                                            can_save,
                                            &mut self.dirty,
                                        );
                                    }
                                });
                        });
                    })
            })
            .response
            .rect;

        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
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
        ui_theme::SURFACE_SEL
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
        .corner_radius(CornerRadius::same(ui_theme::RADIUS_ROW))
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| ui.label(RichText::new(label).size(ui_theme::SIZE_TITLE).color(text)))
        .response
        .interact(Sense::click());
    pointing_hand_on_hover(ui, &resp);
    if resp.clicked() {
        on_click();
    }
}

fn draw_shortcuts(ui: &mut Ui, filter: &mut String) {
    ui.horizontal(|ui| {
        ui.label(ui_theme::icon(Icon::Search, 14.0, ui_theme::TEXT_MUTED));
        ui.add(
            egui::TextEdit::singleline(filter)
                .hint_text("Filter shortcuts…")
                .desired_width(f32::INFINITY),
        );
    });
    ui.add_space(10.0);
    let q = filter.trim().to_lowercase();
    let mut last_group = "";
    for row in reference_shortcuts() {
        if !q.is_empty()
            && !row.label.to_lowercase().contains(&q)
            && !row.chord.to_lowercase().contains(&q)
            && !row.group.to_lowercase().contains(&q)
        {
            continue;
        }
        if row.group != last_group {
            last_group = row.group;
            ui.add_space(6.0);
            ui.label(ui_theme::text_sub(row.group));
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            ui.set_min_height(22.0);
            ui.add_enabled(false, egui::Label::new(ui_theme::text_title(row.label)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !row.chord.is_empty() {
                    kbd_chip(ui, row.chord);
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
) -> Option<SettingsAction> {
    let mut action = None;
    ui.label(ui_theme::text_sub("Default shell profile (new tabs)"));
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
    ui.label(ui_theme::text_sub("Terminal font"));
    ui.horizontal(|ui| {
        ui.label(ui_theme::text_title("Hack"));
        ui.label(ui_theme::text_sub("(bundled monospace)"));
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(ui_theme::text_sub("Size (px)"));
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
    ui.label(ui_theme::text_sub("Config file"));
    ui.horizontal_wrapped(|ui| {
        let name = config_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "config.toml".into());
        ui.label(ui_theme::text_sub(config_path.display().to_string()));
        let open_fs = ui.button(format!("Open {name}"));
        pointing_hand_on_hover(ui, &open_fs);
        if open_fs.clicked() {
            action = Some(SettingsAction::OpenConfigInExplorer);
        }
        let open_view = ui.button("View in Ankar");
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
