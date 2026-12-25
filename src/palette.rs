use crate::config::{Config, Launcher};
use crate::i18n::{t, Key, Language};
use crate::layout::Workspace;
use crate::persist::ArchivedSession;
use crate::ui_theme::{self, Icon};
use egui::{
    Align2, CornerRadius, FontFamily, FontId, Key as EKey, Modifiers, Pos2, Rect, RichText, Sense,
    Stroke, Ui, Vec2,
};

const SEARCH_H: f32 = 40.0;
const SEP_H: f32 = 1.0;
const LIST_H: f32 = 380.0;
const GROUP_H: f32 = 24.0;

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
    scroll_to_selected: bool,
    last_pointer: Option<Pos2>,
    #[cfg(test)]
    last_scroll_id: Option<egui::Id>,
}

fn palette_geom(screen: Rect) -> (Pos2, f32, f32) {
    let inner_width = (screen.width() * 0.6).clamp(360.0, 620.0);
    let top = screen.top() + 64.0;
    let left = screen.center().x - inner_width * 0.5;
    let frame_extra = (ui_theme::POPUP_INNER_PAD + ui_theme::STROKE) * 2.0;
    let max_list_h = (screen.bottom() - top - SEARCH_H - SEP_H - frame_extra - 16.0).max(80.0);
    let list_height = LIST_H.min(max_list_h);
    (Pos2::new(left, top), inner_width, list_height)
}

fn prime_palette_area_size(ctx: &egui::Context, area_id: egui::Id, size: Vec2) {
    let layer_id = egui::LayerId::new(egui::Order::Foreground, area_id);
    let mut state = egui::AreaState::load(ctx, area_id).unwrap_or_default();
    if state.size != Some(size) {
        state.size = Some(size);
        ctx.memory_mut(|m| m.areas_mut().set_state(layer_id, state));
    }
}

impl CommandPalette {
    pub fn close(&mut self, ctx: &egui::Context) {
        self.open = false;
        self.query.clear();
        self.selected = 0;
        self.scroll_to_selected = false;
        self.last_pointer = None;
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }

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

        let ctx = ui.ctx().clone();
        let (down, up, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, EKey::ArrowDown),
                i.consume_key(Modifiers::NONE, EKey::ArrowUp),
                i.consume_key(Modifiers::NONE, EKey::Enter),
                i.consume_key(Modifiers::NONE, EKey::Escape),
            )
        });
        if esc {
            self.close(&ctx);
            return None;
        }

        let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
        let pointer_moved = pointer_pos.is_some()
            && self
                .last_pointer
                .is_some_and(|prev| prev != pointer_pos.unwrap());
        self.last_pointer = pointer_pos;

        let screen = ctx.viewport_rect();
        let (pos, inner_width, list_height) = palette_geom(screen);
        let frame_extra = (ui_theme::POPUP_INNER_PAD + ui_theme::STROKE) * 2.0;
        let inner_size = Vec2::new(inner_width, SEARCH_H + SEP_H + list_height);
        let outer_size = inner_size + Vec2::splat(frame_extra);
        let area_id = egui::Id::unique("command_palette");
        prime_palette_area_size(&ctx, area_id, outer_size);

        let mut action = None;
        let mut close_now = false;
        let prev_query = self.query.clone();

        let shown = egui::Area::new(area_id)
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .default_size(outer_size)
            .show(&ctx, |ui| {
                ui_theme::popup_chrome_frame().show(ui, |ui| {
                    ui_theme::apply_popup_open_anim(ui, egui::Id::unique("command_palette_anim"));
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.set_min_size(inner_size);
                    ui.set_max_size(inner_size);

                    let (search_rect, _) =
                        ui.allocate_exact_size(Vec2::new(inner_width, SEARCH_H), Sense::hover());
                    ui.painter().text(
                        Pos2::new(search_rect.left() + 18.0, search_rect.center().y),
                        Align2::CENTER_CENTER,
                        Icon::Search.codepoint().to_string(),
                        FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                        ui_theme::TEXT_MUTED,
                    );
                    let font = FontId::proportional(ui_theme::SIZE_UI);
                    let row_h = ui.fonts_mut(|f| f.row_height(&font));
                    let field_rect = Rect::from_x_y_ranges(
                        (search_rect.left() + 34.0)..=(search_rect.right() - 12.0),
                        (search_rect.center().y - row_h * 0.5)
                            ..=(search_rect.center().y + row_h * 0.5),
                    );
                    let search_id = ui.scope_id().with("palette_search");
                    let resp = {
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt(search_id)
                                .max_rect(field_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        child.spacing_mut().interact_size.y = field_rect.height();
                        child.add(
                            egui::TextEdit::singleline(&mut self.query)
                                .id(search_id)
                                .frame(egui::Frame::NONE)
                                .margin(egui::Margin::ZERO)
                                .desired_width(field_rect.width())
                                .font(font)
                                .hint_text(
                                    RichText::new(t(config.language, Key::SearchPlaceholder))
                                        .color(ui_theme::TEXT_MUTED),
                                )
                                .text_color(ui_theme::TEXT),
                        )
                    };
                    if self.focus_search {
                        resp.request_focus();
                        self.focus_search = false;
                    }

                    if self.query != prev_query {
                        self.selected = 0;
                        self.scroll_to_selected = true;
                    }

                    let (sep, _) =
                        ui.allocate_exact_size(Vec2::new(inner_width, SEP_H), Sense::hover());
                    ui.painter().rect_filled(sep, 0.0, ui_theme::BORDER);

                    let q = self.query.to_lowercase();
                    let groups = build_groups(workspace, config, archived, &q, config.language);
                    let flat: Vec<&PaletteItem> =
                        groups.iter().flat_map(|g| g.items.iter()).collect();
                    if down || up {
                        self.scroll_to_selected = true;
                    }
                    if let Some(item) = self
                        .navigate(flat.len(), down, up, enter)
                        .and_then(|i| flat.get(i))
                    {
                        action = Some(item.action.clone());
                        close_now = true;
                    }

                    let scroll_to_selected = self.scroll_to_selected;
                    let text_font = FontId::proportional(ui_theme::SIZE_UI);
                    let sub_font = FontId::proportional(ui_theme::SIZE_UI_SMALL);
                    let icon_font =
                        FontId::new(ui_theme::MENU_ICON_PX, FontFamily::Name(ui_theme::FONT_ICONS.into()));

                    let scroll_out = egui::ScrollArea::vertical()
                        .id_salt("command_palette_list")
                        .min_scrolled_height(list_height)
                        .max_height(list_height)
                        .max_width(inner_width)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let row_w = ui.available_width().min(inner_width);
                            ui.set_min_height(list_height);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;

                            if groups.is_empty() {
                                let (empty_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(row_w, list_height),
                                    Sense::hover(),
                                );
                                ui.painter().text(
                                    empty_rect.center(),
                                    Align2::CENTER_CENTER,
                                    t(config.language, Key::NoResults),
                                    text_font.clone(),
                                    ui_theme::TEXT_MUTED,
                                );
                                return;
                            }

                            let mut flat_i = 0usize;
                            for group in &groups {
                                let (heading_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(row_w, GROUP_H),
                                    Sense::hover(),
                                );
                                ui.painter().text(
                                    Pos2::new(heading_rect.left() + 12.0, heading_rect.center().y + 2.0),
                                    Align2::LEFT_CENTER,
                                    group.heading.to_uppercase(),
                                    sub_font.clone(),
                                    ui_theme::TEXT_MUTED,
                                );
                                for item in &group.items {
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(row_w, ui_theme::MENU_ROW_H),
                                        Sense::click(),
                                    );
                                    if pointer_moved && resp.hovered() {
                                        self.selected = flat_i;
                                    }
                                    if resp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    let selected = flat_i == self.selected;
                                    if selected {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(ui_theme::RADIUS_ROW),
                                            ui_theme::HOVER,
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::same(ui_theme::RADIUS_ROW),
                                            Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
                                            egui::StrokeKind::Inside,
                                        );
                                        if scroll_to_selected {
                                            ui.scroll_to_rect(rect, None);
                                        }
                                    }
                                    let mut label_x = rect.left() + 12.0;
                                    if let Some(ic) = item.icon {
                                        ui.painter().text(
                                            Pos2::new(
                                                label_x + ui_theme::MENU_ICON_PX * 0.5,
                                                rect.center().y,
                                            ),
                                            Align2::CENTER_CENTER,
                                            ic.codepoint().to_string(),
                                            icon_font.clone(),
                                            ui_theme::TEXT,
                                        );
                                        label_x += ui_theme::MENU_ICON_PX + 8.0;
                                    }
                                    ui.painter().text(
                                        Pos2::new(label_x, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        &item.label,
                                        text_font.clone(),
                                        ui_theme::TEXT,
                                    );
                                    if !item.shortcut.is_empty() {
                                        ui.painter().text(
                                            Pos2::new(rect.right() - 12.0, rect.center().y),
                                            Align2::RIGHT_CENTER,
                                            &item.shortcut,
                                            sub_font.clone(),
                                            ui_theme::TEXT_MUTED,
                                        );
                                    }
                                    if resp.clicked() {
                                        action = Some(item.action.clone());
                                        close_now = true;
                                    }
                                    flat_i += 1;
                                }
                            }
                        });
                    #[cfg(test)]
                    {
                        self.last_scroll_id = Some(scroll_out.id);
                    }
                    self.scroll_to_selected = false;
                });
            });

        if close_now {
            self.close(&ctx);
            return action;
        }
        let clicked_away = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !shown.response.rect.contains(p))
        });
        if clicked_away {
            self.close(&ctx);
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

    fn run_palette(
        ctx: &egui::Context,
        palette: &mut CommandPalette,
        ws: &Workspace,
        config: &Config,
        screen: Vec2,
        events: Vec<egui::Event>,
    ) -> (Option<PaletteAction>, Rect) {
        let mut act = None;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            events,
            focused: true,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            act = palette.draw(ui, ws, config, &[]);
        });
        out.textures_delta.clear();
        let state = egui::AreaState::load(ctx, egui::Id::unique("command_palette"))
            .expect("palette area state");
        let rect = state.rect();
        (act, rect)
    }

    #[test]
    fn box_size_stays_fixed_with_many_one_and_no_results() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let ws = crate::layout::tests::bare(&[("shell", false), ("agent", false)]);
        let config = Config::default();
        let screen = Vec2::new(1280.0, 720.0);
        let mut p = CommandPalette {
            open: true,
            ..Default::default()
        };

        let (_, rect_many) = run_palette(&ctx, &mut p, &ws, &config, screen, vec![]);
        p.query = "debug".into();
        let (_, rect_one) = run_palette(&ctx, &mut p, &ws, &config, screen, vec![]);
        p.query = "zzzzzz".into();
        let (_, rect_none) = run_palette(&ctx, &mut p, &ws, &config, screen, vec![]);

        let (_, inner_w, list_h) = palette_geom(Rect::from_min_size(Pos2::ZERO, screen));
        assert_eq!(list_h, 380.0);
        let extra = (ui_theme::POPUP_INNER_PAD + ui_theme::STROKE) * 2.0;
        let expected_w = inner_w + extra;
        let expected_h = SEARCH_H + SEP_H + list_h + extra;
        for r in [rect_many, rect_one, rect_none] {
            assert!((r.width() - expected_w).abs() < 1.0, "got {r:?}, expected w={expected_w}");
            assert!((r.height() - expected_h).abs() < 1.0, "got {r:?}, expected h={expected_h}");
        }
        assert_eq!(rect_many.size(), rect_one.size());
        assert_eq!(rect_one.size(), rect_none.size());

        let (_, _, short_list_h) =
            palette_geom(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 360.0)));
        assert!(short_list_h < 380.0 && short_list_h >= 80.0);
    }

    #[test]
    fn click_on_row_label_text_runs_command() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let ws = crate::layout::tests::bare(&[("shell", false)]);
        let config = Config::default();
        let screen = Vec2::new(1280.0, 720.0);
        let mut p = CommandPalette {
            open: true,
            ..Default::default()
        };
        let (pos, _, _) = palette_geom(Rect::from_min_size(Pos2::ZERO, screen));
        let click_pos = Pos2::new(
            pos.x + ui_theme::POPUP_INNER_PAD + 80.0,
            pos.y + ui_theme::POPUP_INNER_PAD + SEARCH_H + SEP_H + GROUP_H + ui_theme::MENU_ROW_H * 0.5,
        );
        let _ = run_palette(&ctx, &mut p, &ws, &config, screen, vec![]);
        let (act, _) = run_palette(
            &ctx,
            &mut p,
            &ws,
            &config,
            screen,
            vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert!(matches!(act, Some(PaletteAction::NewTab)), "got {act:?}");
        assert!(!p.open);
    }

    #[test]
    fn arrow_navigation_scrolls_selected_row_into_view() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let names: Vec<(&str, bool)> = (0..12).map(|_| ("tab", false)).collect();
        let ws = crate::layout::tests::bare(&names);
        let config = Config::default();
        let screen = Vec2::new(1280.0, 720.0);
        let mut p = CommandPalette {
            open: true,
            ..Default::default()
        };
        let _ = run_palette(&ctx, &mut p, &ws, &config, screen, vec![]);
        for _ in 0..18 {
            let _ = run_palette(
                &ctx,
                &mut p,
                &ws,
                &config,
                screen,
                vec![egui::Event::Key {
                    key: EKey::ArrowDown,
                    physical_key: Some(EKey::ArrowDown),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        assert_eq!(p.selected, 18);
        let scroll_id = p.last_scroll_id.expect("scroll id recorded");
        let offset_y = egui::scroll_area::State::load(&ctx, scroll_id)
            .map(|s| s.clamped_offset().y)
            .unwrap_or(0.0);
        assert!(offset_y > 0.0, "expected scroll offset > 0, got {offset_y}");
    }

    #[test]
    fn stationary_mouse_does_not_override_arrow_selection() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let ws = crate::layout::tests::bare(&[("shell", false)]);
        let config = Config::default();
        let screen = Vec2::new(1280.0, 720.0);
        let (pos, _, _) = palette_geom(Rect::from_min_size(Pos2::ZERO, screen));
        let row_y = |idx: usize| {
            pos.y
                + ui_theme::POPUP_INNER_PAD
                + SEARCH_H
                + SEP_H
                + GROUP_H
                + ui_theme::MENU_ROW_H * (idx as f32 + 0.5)
        };
        let row2 = Pos2::new(pos.x + 120.0, row_y(2));
        let row4 = Pos2::new(pos.x + 120.0, row_y(4));
        let mut p = CommandPalette {
            open: true,
            ..Default::default()
        };
        // First frame initializes last_pointer without stealing row 0.
        let _ = run_palette(
            &ctx,
            &mut p,
            &ws,
            &config,
            screen,
            vec![egui::Event::PointerMoved(row2)],
        );
        assert_eq!(p.selected, 0);
        // ArrowDown with pointer still at row2 moves to row 1 and stays there.
        let _ = run_palette(
            &ctx,
            &mut p,
            &ws,
            &config,
            screen,
            vec![egui::Event::Key {
                key: EKey::ArrowDown,
                physical_key: Some(EKey::ArrowDown),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(p.selected, 1);
        // Another frame with pointer still at row2 must keep selected == 1.
        let _ = run_palette(&ctx, &mut p, &ws, &config, screen, vec![]);
        assert_eq!(p.selected, 1);
        // Moving the pointer to row4 selects row 4.
        let _ = run_palette(
            &ctx,
            &mut p,
            &ws,
            &config,
            screen,
            vec![egui::Event::PointerMoved(row4)],
        );
        assert_eq!(p.selected, 4);
    }
}
