use crate::config::{Config, Launcher};
use crate::i18n::{t, Key, Language};
use crate::layout::Workspace;
use crate::persist::ArchivedSession;
use crate::ui_theme::{self, Icon};
use egui::{CornerRadius, Key as EKey, RichText, Sense, Stroke, Ui, Vec2};

#[derive(Clone, Debug)]
pub enum PaletteAction {
    FocusTab(usize),
    OpenProfile(String),
    RunLauncher(Launcher),
    ToggleSidebar,
    ToggleFiles,
    ToggleStats,
    NewTab,
    PinActive,
    OpenLogFolder,
    ColorCheck,
    RestoreArchived(usize),
    TogglePaneZoom,
    JumpWaitingAgent,
    HintMode,
    OpenScrollbackViewer,
}

struct PaletteItem {
    label: String,
    icon: Option<Icon>,
    shortcut: String,
    action: PaletteAction,
}

struct PaletteGroup {
    heading: &'static str,
    items: Vec<PaletteItem>,
}

#[derive(Default)]
pub struct CommandPalette {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    /// Request the query field once when the palette opens (not every frame).
    pub focus_search: bool,
}

impl CommandPalette {
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        workspace: &Workspace,
        config: &Config,
        archived: &[ArchivedSession],
    ) -> Option<PaletteAction> {
        if !self.open {
            return None;
        }

        let mut action = None;
        let screen = ui.ctx().viewport_rect();
        let width = (screen.width() * 0.6).clamp(360.0, 620.0);
        let top = screen.top() + 64.0;
        let left = screen.center().x - width * 0.5;

        let shown = egui::Area::new(egui::Id::unique("command_palette"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(left, top))
            .show(ui.ctx(), |ui| {
                ui_theme::popup_chrome_frame()
                    .show(ui, |ui| {
                        ui_theme::apply_popup_open_anim(ui, egui::Id::unique("command_palette_anim"));
                        ui.set_min_width(width);
                        ui.set_max_width(width);

                        ui.horizontal(|ui| {
                            ui.set_min_height(40.0);
                            ui.add_space(12.0);
                            ui.label(ui_theme::icon(Icon::Search, 14.0, ui_theme::TEXT_MUTED));
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.query)
                                    .frame(egui::Frame::NONE)
                                    .desired_width(width - 48.0)
                                    .hint_text(t(config.language, Key::SearchPlaceholder))
                                    .text_color(ui_theme::TEXT),
                            );
                            if self.focus_search {
                                resp.request_focus();
                                self.focus_search = false;
                            }
                        });
                        let (sep, _) =
                            ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
                        ui.painter().rect_filled(sep, 0.0, ui_theme::BORDER);

                        if ui.input(|i| i.key_pressed(EKey::Escape)) {
                            self.open = false;
                            self.query.clear();
                            self.selected = 0;
                        }

                        let q = self.query.to_lowercase();
                        let groups = build_groups(workspace, config, archived, &q, config.language);

                        let flat: Vec<&PaletteItem> =
                            groups.iter().flat_map(|g| g.items.iter()).collect();
                        let (down, up, enter) = ui.input(|i| {
                            (
                                i.key_pressed(EKey::ArrowDown),
                                i.key_pressed(EKey::ArrowUp),
                                i.key_pressed(EKey::Enter),
                            )
                        });
                        if let Some(item) = self
                            .navigate(flat.len(), down, up, enter)
                            .and_then(|i| flat.get(i))
                        {
                            action = Some(item.action.clone());
                            self.open = false;
                            self.query.clear();
                            self.selected = 0;
                        }

                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            let mut flat_i = 0usize;
                            for group in &groups {
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(12.0);
                                    ui.label(ui_theme::text_sub(group.heading.to_uppercase()));
                                });
                                for item in &group.items {
                                    let selected = flat_i == self.selected;
                                    let fill = if selected {
                                        ui_theme::SURFACE_SEL
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    };
                                    let row = egui::Frame::NONE
                                        .fill(fill)
                                        .corner_radius(CornerRadius::same(ui_theme::RADIUS_ROW))
                                        .inner_margin(egui::Margin::symmetric(8, 0))
                                        .show(ui, |ui| {
                                            ui.set_min_height(ui_theme::MENU_ROW_H);
                                            ui.horizontal(|ui| {
                                                if let Some(ic) = item.icon {
                                                    ui.label(ui_theme::icon(
                                                        ic,
                                                        ui_theme::MENU_ICON_PX,
                                                        ui_theme::TEXT,
                                                    ));
                                                    ui.add_space(8.0);
                                                }
                                                ui.label(
                                                    RichText::new(item.label.clone())
                                                        .size(ui_theme::SIZE_UI)
                                                        .color(ui_theme::TEXT),
                                                );
                                                if !item.shortcut.is_empty() {
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.label(ui_theme::text_sub(
                                                                item.shortcut.clone(),
                                                            ));
                                                        },
                                                    );
                                                }
                                            });
                                        });
                                    let resp = row.response.interact(Sense::click());
                                    if resp.hovered() {
                                        self.selected = flat_i;
                                    }
                                    if flat_i == self.selected {
                                        ui.painter().rect_stroke(
                                            resp.rect,
                                            CornerRadius::same(ui_theme::RADIUS_ROW),
                                            Stroke::new(ui_theme::STROKE, ui_theme::TEXT),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
                                    if resp.clicked()
                                        || (ui_theme::keyboard_focused(&resp)
                                            && ui.input(|i| i.key_pressed(EKey::Enter)))
                                    {
                                        action = Some(item.action.clone());
                                        self.open = false;
                                        self.query.clear();
                                        self.selected = 0;
                                    }
                                    flat_i += 1;
                                }
                            }
                        });
                    });
            });
        if shown.response.clicked_elsewhere() && ui.input(|i| i.pointer.any_click()) {
            self.open = false;
            self.query.clear();
        }
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if esc {
            self.open = false;
            self.query.clear();
        }

        action
    }

    /// Keeps `selected` inside the filtered list, moves it, and returns the row Enter picks.
    fn navigate(&mut self, total: usize, down: bool, up: bool, enter: bool) -> Option<usize> {
        if total == 0 {
            self.selected = 0;
            return None;
        }
        self.selected = self.selected.min(total - 1);
        if down {
            self.selected = (self.selected + 1) % total;
        }
        if up {
            self.selected = (self.selected + total - 1) % total;
        }
        enter.then_some(self.selected)
    }
}

fn build_groups(
    workspace: &Workspace,
    config: &Config,
    archived: &[ArchivedSession],
    q: &str,
    lang: Language,
) -> Vec<PaletteGroup> {
    let mut groups = Vec::new();

    let mut actions = vec![
        PaletteItem {
            label: t(lang, Key::NewTab).into(),
            icon: Some(Icon::Plus),
            shortcut: "Ctrl+Shift+T".into(),
            action: PaletteAction::NewTab,
        },
        PaletteItem {
            label: t(lang, Key::JumpWaitingAgent).into(),
            icon: None,
            shortcut: "Ctrl+Shift+U".into(),
            action: PaletteAction::JumpWaitingAgent,
        },
        PaletteItem {
            label: t(lang, Key::HintMode).into(),
            icon: None,
            shortcut: "Ctrl+Shift+Space".into(),
            action: PaletteAction::HintMode,
        },
        PaletteItem {
            label: t(lang, Key::OpenScrollbackViewer).into(),
            icon: None,
            shortcut: String::new(),
            action: PaletteAction::OpenScrollbackViewer,
        },
        PaletteItem {
            label: t(lang, Key::ToggleSidebar).into(),
            icon: Some(Icon::PanelLeft),
            shortcut: "Ctrl+Shift+B".into(),
            action: PaletteAction::ToggleSidebar,
        },
        PaletteItem {
            label: t(lang, Key::ToggleFiles).into(),
            icon: Some(Icon::Folder),
            shortcut: "Ctrl+Shift+O".into(),
            action: PaletteAction::ToggleFiles,
        },
        PaletteItem {
            label: t(lang, Key::AgentUsage).into(),
            icon: Some(Icon::ChartColumn),
            shortcut: "Ctrl+Shift+I".into(),
            action: PaletteAction::ToggleStats,
        },
        PaletteItem {
            label: t(lang, Key::PinActive).into(),
            icon: Some(Icon::Pin),
            shortcut: "Ctrl+Shift+P".into(),
            action: PaletteAction::PinActive,
        },
        PaletteItem {
            label: t(lang, Key::TogglePaneZoom).into(),
            icon: None,
            shortcut: "Ctrl+Shift+Z".into(),
            action: PaletteAction::TogglePaneZoom,
        },
        PaletteItem {
            label: t(lang, Key::OpenLogFolder).into(),
            icon: Some(Icon::Folder),
            shortcut: String::new(),
            action: PaletteAction::OpenLogFolder,
        },
        PaletteItem {
            label: t(lang, Key::DebugColors).into(),
            icon: None,
            shortcut: String::new(),
            action: PaletteAction::ColorCheck,
        },
    ];
    actions.retain(|i| q.is_empty() || i.label.to_lowercase().contains(q));
    if !actions.is_empty() {
        groups.push(PaletteGroup {
            heading: t(lang, Key::Actions),
            items: actions,
        });
    }

    let mut sessions = Vec::new();
    for (i, tab) in workspace.tabs.iter().enumerate() {
        let label = format!(
            "{} ({})",
            tab.session_name,
            tab.command.as_deref().unwrap_or(&tab.profile_id)
        );
        if q.is_empty() || label.to_lowercase().contains(q) {
            sessions.push(PaletteItem {
                label,
                icon: Some(Icon::Terminal),
                shortcut: String::new(),
                action: PaletteAction::FocusTab(i),
            });
        }
    }
    if !sessions.is_empty() {
        groups.push(PaletteGroup {
            heading: t(lang, Key::Sessions),
            items: sessions,
        });
    }

    let mut profiles = Vec::new();
    for p in &workspace.profiles {
        if q.is_empty() || p.name.to_lowercase().contains(q) {
            profiles.push(PaletteItem {
                label: p.name.clone(),
                icon: Some(Icon::Terminal),
                shortcut: String::new(),
                action: PaletteAction::OpenProfile(p.id.clone()),
            });
        }
    }
    if !profiles.is_empty() {
        groups.push(PaletteGroup {
            heading: t(lang, Key::Profiles),
            items: profiles,
        });
    }

    let mut launchers = Vec::new();
    for l in &config.launchers {
        if q.is_empty() || l.name.to_lowercase().contains(q) {
            launchers.push(PaletteItem {
                label: l.name.clone(),
                icon: Some(Icon::from_name(&l.icon).unwrap_or(Icon::Bot)),
                shortcut: String::new(),
                action: PaletteAction::RunLauncher(l.clone()),
            });
        }
    }
    if !launchers.is_empty() {
        groups.push(PaletteGroup {
            heading: t(lang, Key::Launchers),
            items: launchers,
        });
    }

    let mut arch = Vec::new();
    for (i, a) in archived.iter().enumerate() {
        if q.is_empty() || a.name.to_lowercase().contains(q) {
            arch.push(PaletteItem {
                label: a.name.clone(),
                icon: Some(Icon::Archive),
                shortcut: String::new(),
                action: PaletteAction::RestoreArchived(i),
            });
        }
    }
    if !arch.is_empty() {
        groups.push(PaletteGroup {
            heading: t(lang, Key::Archived),
            items: arch,
        });
    }

    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrowing_filter_clamps_selection_and_enter_picks_the_match() {
        let mut p = CommandPalette { selected: 5, ..Default::default() };
        assert_eq!(p.navigate(1, false, false, false), None);
        assert_eq!(p.selected, 0);
        assert_eq!(p.navigate(1, false, false, true), Some(0));
    }

    #[test]
    fn empty_results_do_not_panic_or_pick() {
        let mut p = CommandPalette { selected: 3, ..Default::default() };
        assert_eq!(p.navigate(0, true, false, false), None);
        assert_eq!(p.navigate(0, false, true, true), None);
        assert_eq!(p.selected, 0);
    }

    #[test]
    fn up_down_wrap_within_bounds() {
        let mut p = CommandPalette::default();
        p.navigate(3, false, true, false);
        assert_eq!(p.selected, 2);
        p.navigate(3, true, false, false);
        assert_eq!(p.selected, 0);
        p.navigate(3, true, false, false);
        assert_eq!(p.navigate(3, false, false, true), Some(1));
    }

    #[test]
    fn actions_include_jump_to_the_next_waiting_agent() {
        let workspace = crate::layout::tests::bare(&[("agent", false)]);
        let groups = build_groups(&workspace, &Config::default(), &[], "", Language::En);
        let item = groups
            .iter()
            .flat_map(|group| &group.items)
            .find(|item| matches!(item.action, PaletteAction::JumpWaitingAgent))
            .unwrap();
        assert_eq!(item.label, "Jump to next waiting agent");
        assert_eq!(item.shortcut, "Ctrl+Shift+U");
        let hint = groups
            .iter()
            .flat_map(|group| &group.items)
            .find(|item| matches!(item.action, PaletteAction::HintMode))
            .unwrap();
        assert_eq!(hint.label, "Hint mode");
        assert_eq!(hint.shortcut, "Ctrl+Shift+Space");
    }

    #[test]
    fn actions_include_open_scrollback_in_english_and_spanish() {
        let workspace = crate::layout::tests::bare(&[("terminal", false)]);
        for (lang, label) in [
            (Language::En, "Open scrollback in viewer"),
            (Language::Es, "Abrir historial en el visor"),
        ] {
            let groups = build_groups(&workspace, &Config::default(), &[], "", lang);
            let action = groups
                .iter()
                .flat_map(|group| &group.items)
                .find(|item| matches!(item.action, PaletteAction::OpenScrollbackViewer))
                .unwrap();
            assert_eq!(action.label, label);
        }
    }
}
