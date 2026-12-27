use crate::config::{Config, Launcher};
use crate::i18n::{t, Key, Language};
use crate::layout::Workspace;
use crate::persist::ArchivedSession;
use crate::shortcuts::{self, Action as ShortcutAction};
use crate::ui_theme::{self, Icon};
use egui::{
    Align2, CornerRadius, FontFamily, FontId, Key as EKey, Modifiers, Pos2, Rect, RichText, Sense,
    Stroke, Ui, Vec2,
};

const SEARCH_H: f32 = 40.0;
const SEP_H: f32 = 1.0;
const LIST_H: f32 = 380.0;
const GROUP_H: f32 = 24.0;

/// Actions intentionally omitted from the palette:
/// - `CommandPalette`: opens this menu itself.
/// - `JumpTab`: requires a 1-9 digit; sessions are listed directly below Actions.
/// - `OpenLink`: mouse Ctrl+Click gesture with no menu target.
pub(crate) const EXCLUDED_ACTIONS: &[ShortcutAction] = &[
    ShortcutAction::CommandPalette,
    ShortcutAction::JumpTab,
    ShortcutAction::OpenLink,
];

#[derive(Clone, Debug)]
pub enum PaletteAction {
    Shortcut(ShortcutAction),
    OpenScrollbackViewer,
    OpenLogFolder,
    ColorCheck,
    FocusTab(usize),
    OpenProfile(String),
    RunLauncher(Launcher),
    RestoreArchived(usize),
}

struct PaletteItem {
    label: String,
    search_text: String,
    icon: Option<Icon>,
    shortcut: String,
    action: PaletteAction,
    enabled: bool,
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
    return_focus: Option<(u64, u64)>,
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
    pub fn open_for(&mut self, focus: Option<(u64, u64)>) {
        self.open = true;
        self.focus_search = true;
        self.selected = 0;
        self.scroll_to_selected = false;
        self.last_pointer = None;
        self.return_focus = focus;
    }

    pub fn take_return_focus(&mut self) -> Option<(u64, u64)> {
        self.return_focus.take()
    }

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
                        if item.enabled {
                            action = Some(item.action.clone());
                            close_now = true;
                        }
                    }

                    let scroll_to_selected = self.scroll_to_selected;
                    let text_font = FontId::proportional(ui_theme::SIZE_UI);
                    let sub_font = FontId::proportional(ui_theme::SIZE_UI_SMALL);
                    let icon_font =
                        FontId::new(ui_theme::MENU_ICON_PX, FontFamily::Name(ui_theme::FONT_ICONS.into()));

                    #[cfg_attr(not(test), allow(unused_variables))]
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
                                    if item.enabled && resp.hovered() {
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
                                    let fg = if item.enabled {
                                        ui_theme::TEXT
                                    } else {
                                        ui_theme::TEXT_FAINT
                                    };
                                    let shortcut_fg = if item.enabled {
                                        ui_theme::TEXT_MUTED
                                    } else {
                                        ui_theme::TEXT_FAINT
                                    };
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
                                            fg,
                                        );
                                        label_x += ui_theme::MENU_ICON_PX + 8.0;
                                    }
                                    ui.painter().text(
                                        Pos2::new(label_x, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        &item.label,
                                        text_font.clone(),
                                        fg,
                                    );
                                    if !item.shortcut.is_empty() {
                                        ui.painter().text(
                                            Pos2::new(rect.right() - 12.0, rect.center().y),
                                            Align2::RIGHT_CENTER,
                                            &item.shortcut,
                                            sub_font.clone(),
                                            shortcut_fg,
                                        );
                                    }
                                    if item.enabled && resp.clicked() {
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

fn matches_query(query: &str, haystack_lower: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    query
        .split_whitespace()
        .all(|word| haystack_lower.contains(&word.to_lowercase()))
}

fn bilingual_search_key(key: Key) -> String {
    format!("{} {}", t(Language::En, key), t(Language::Es, key)).to_lowercase()
}

fn action_icon(action: ShortcutAction) -> Option<Icon> {
    match action {
        ShortcutAction::NewSession => Some(Icon::Plus),
        ShortcutAction::CloseTab => Some(Icon::X),
        ShortcutAction::ToggleSidebar => Some(Icon::PanelLeft),
        ShortcutAction::FilesSidebar => Some(Icon::Folder),
        ShortcutAction::AgentStats => Some(Icon::ChartColumn),
        ShortcutAction::PinActive => Some(Icon::Pin),
        ShortcutAction::ScrollbackSearch | ShortcutAction::FocusSessionSearch => Some(Icon::Search),
        _ => None,
    }
}

fn action_enabled(action: ShortcutAction, workspace: &Workspace, config: &Config) -> bool {
    match action {
        ShortcutAction::NewSession
        | ShortcutAction::AgentStats
        | ShortcutAction::Settings
        | ShortcutAction::FilesSidebar
        | ShortcutAction::ToggleSidebar
        | ShortcutAction::FocusSessionSearch
        | ShortcutAction::NewTabMenu
        | ShortcutAction::SaveWorkspace => true,
        ShortcutAction::CloseTab => {
            !workspace.showing_home
                && workspace.active_tab().is_some_and(|tab| {
                    crate::layout::collect_leaves(&tab.layout).len() > 1 || !tab.pinned
                })
        }
        ShortcutAction::NextTab | ShortcutAction::PrevTab => {
            workspace.tabs.len() > 1 || (workspace.showing_home && !workspace.tabs.is_empty())
        }
        ShortcutAction::JumpWaitingAgent => workspace.next_waiting_agent().is_some(),
        ShortcutAction::SplitRight
        | ShortcutAction::SplitDown
        | ShortcutAction::ScrollbackSearch
        | ShortcutAction::PinActive => !workspace.showing_home && workspace.active_tab().is_some(),
        ShortcutAction::NextPane | ShortcutAction::PrevPane => {
            !workspace.showing_home
                && workspace
                    .active_tab()
                    .is_some_and(|tab| crate::layout::collect_leaves(&tab.layout).len() > 1)
        }
        ShortcutAction::TogglePaneZoom => {
            !workspace.showing_home && workspace.active_tab().is_some_and(|tab| {
                crate::layout::collect_leaves(&tab.layout).len() > 1 || tab.zoomed_pane.is_some()
            })
        }
        ShortcutAction::HintMode => {
            !workspace.showing_home
                && workspace
                    .active_tab()
                    .and_then(|tab| tab.sessions.get(&tab.focused_pane))
                    .is_some_and(|s| !s.is_exited())
        }
        ShortcutAction::PrevCommand | ShortcutAction::NextCommand => {
            !workspace.showing_home
                && workspace
                    .active_tab()
                    .and_then(|tab| tab.sessions.get(&tab.focused_pane))
                    .is_some_and(|s| s.has_command_marks())
        }
        ShortcutAction::CopyLastCommandOutput => {
            !workspace.showing_home
                && workspace
                    .active_tab()
                    .and_then(|tab| tab.sessions.get(&tab.focused_pane))
                    .is_some_and(|s| s.has_copyable_command_output())
        }
        ShortcutAction::ZoomIn => config.font_size < ui_theme::MAX_TERM_FONT,
        ShortcutAction::ZoomOut => config.font_size > ui_theme::MIN_TERM_FONT,
        ShortcutAction::ResetZoom => {
            (config.font_size - ui_theme::DEFAULT_TERM_FONT).abs() > f32::EPSILON
        }
        ShortcutAction::CommandPalette | ShortcutAction::JumpTab | ShortcutAction::OpenLink => false,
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
    let map = shortcuts::keymap(&config.shortcuts);

    let active_split = !workspace.showing_home
        && workspace
            .active_tab()
            .is_some_and(|tab| crate::layout::collect_leaves(&tab.layout).len() > 1);

    let mut actions: Vec<PaletteItem> = map
        .rows()
        .iter()
        .filter(|row| !EXCLUDED_ACTIONS.contains(&row.action))
        .map(|row| {
            let (label, search_text) = if row.action == ShortcutAction::CloseTab && active_split {
                (
                    t(lang, Key::ClosePane).to_string(),
                    format!(
                        "{} {} split unsplit dividir",
                        t(Language::En, Key::ClosePane),
                        t(Language::Es, Key::ClosePane)
                    )
                    .to_lowercase(),
                )
            } else {
                (
                    shortcuts::label(row.action, lang),
                    format!(
                        "{} {}",
                        shortcuts::label(row.action, Language::En),
                        shortcuts::label(row.action, Language::Es)
                    )
                    .to_lowercase(),
                )
            };
            PaletteItem {
                label,
                search_text,
                icon: action_icon(row.action),
                shortcut: row.shortcut_label(),
                action: PaletteAction::Shortcut(row.action),
                enabled: action_enabled(row.action, workspace, config),
            }
        })
        .collect();

    actions.push(PaletteItem {
        label: t(lang, Key::OpenScrollbackViewer).into(),
        search_text: bilingual_search_key(Key::OpenScrollbackViewer),
        icon: None,
        shortcut: String::new(),
        action: PaletteAction::OpenScrollbackViewer,
        enabled: !workspace.showing_home
            && workspace
                .active_tab()
                .and_then(|tab| tab.sessions.get(&tab.focused_pane))
                .is_some(),
    });
    actions.push(PaletteItem {
        label: t(lang, Key::OpenLogFolder).into(),
        search_text: bilingual_search_key(Key::OpenLogFolder),
        icon: Some(Icon::Folder),
        shortcut: String::new(),
        action: PaletteAction::OpenLogFolder,
        enabled: true,
    });
    actions.push(PaletteItem {
        label: t(lang, Key::DebugColors).into(),
        search_text: bilingual_search_key(Key::DebugColors),
        icon: None,
        shortcut: String::new(),
        action: PaletteAction::ColorCheck,
        enabled: true,
    });

    actions.retain(|i| matches_query(q, &i.search_text));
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
        let search_text = label.to_lowercase();
        if matches_query(q, &search_text) {
            sessions.push(PaletteItem {
                label,
                search_text,
                icon: Some(Icon::Terminal),
                shortcut: String::new(),
                action: PaletteAction::FocusTab(i),
                enabled: true,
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
        let search_text = p.name.to_lowercase();
        if matches_query(q, &search_text) {
            profiles.push(PaletteItem {
                label: p.name.clone(),
                search_text,
                icon: Some(Icon::Terminal),
                shortcut: String::new(),
                action: PaletteAction::OpenProfile(p.id.clone()),
                enabled: true,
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
    for l in config.launchers.iter().filter(|l| l.enabled) {
        let search_text = l.name.to_lowercase();
        if matches_query(q, &search_text) {
            launchers.push(PaletteItem {
                label: l.name.clone(),
                search_text,
                icon: Some(Icon::from_name(&l.icon).unwrap_or(Icon::Bot)),
                shortcut: String::new(),
                action: PaletteAction::RunLauncher(l.clone()),
                enabled: true,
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
        let search_text = a.name.to_lowercase();
        if matches_query(q, &search_text) {
            arch.push(PaletteItem {
                label: a.name.clone(),
                search_text,
                icon: Some(Icon::Archive),
                shortcut: String::new(),
                action: PaletteAction::RestoreArchived(i),
                enabled: true,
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
            .find(|item| {
                matches!(
                    item.action,
                    PaletteAction::Shortcut(ShortcutAction::JumpWaitingAgent)
                )
            })
            .unwrap();
        assert_eq!(item.label, "Jump to next waiting agent");
        assert_eq!(item.shortcut, "Ctrl+Shift+U");
        let hint = groups
            .iter()
            .flat_map(|group| &group.items)
            .find(|item| matches!(item.action, PaletteAction::Shortcut(ShortcutAction::HintMode)))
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
        assert!((80.0..380.0).contains(&short_list_h));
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
        assert!(
            matches!(act, Some(PaletteAction::Shortcut(ShortcutAction::NewSession))),
            "got {act:?}"
        );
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

    #[test]
    fn every_shortcut_action_is_in_palette_or_excluded() {
        let ws = crate::layout::tests::bare(&[("shell", false)]);
        let config = Config::default();
        let map = shortcuts::keymap(&config.shortcuts);
        let groups = build_groups(&ws, &config, &[], "", Language::En);
        let present: Vec<ShortcutAction> = groups
            .iter()
            .flat_map(|g| &g.items)
            .filter_map(|item| match item.action {
                PaletteAction::Shortcut(a) => Some(a),
                _ => None,
            })
            .collect();
        for row in map.rows() {
            let in_menu = present.contains(&row.action);
            let excluded = EXCLUDED_ACTIONS.contains(&row.action);
            assert!(
                in_menu ^ excluded,
                "action {:?}: in_menu={in_menu}, excluded={excluded}",
                row.action
            );
        }
    }

    #[test]
    fn custom_rebound_shortcut_is_displayed() {
        let ws = crate::layout::tests::bare(&[("shell", false)]);
        let mut config = Config::default();
        config
            .shortcuts
            .insert("split_right".into(), vec!["Ctrl+Alt+R".into()]);
        let groups = build_groups(&ws, &config, &[], "", Language::En);
        let item = groups
            .iter()
            .flat_map(|g| &g.items)
            .find(|i| matches!(i.action, PaletteAction::Shortcut(ShortcutAction::SplitRight)))
            .unwrap();
        assert_eq!(item.shortcut, "Ctrl+Alt+R");
    }

    #[test]
    fn search_matches_words_in_any_order_and_both_languages() {
        let ws = crate::layout::tests::bare(&[("shell", false)]);
        let config = Config::default();
        for lang in [Language::En, Language::Es] {
            for q in ["split", "dividir", "right split", "derecha dividir"] {
                let groups = build_groups(&ws, &config, &[], q, lang);
                let found = groups.iter().flat_map(|g| &g.items).any(|i| {
                    matches!(i.action, PaletteAction::Shortcut(ShortcutAction::SplitRight))
                });
                assert!(found, "lang={lang:?} query={q:?} did not find SplitRight");
            }
        }
    }

    #[test]
    fn disabled_action_does_nothing_on_click_or_enter() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut ws = crate::layout::tests::bare(&[("shell", false)]);
        let config = Config::default();
        let screen = Vec2::new(1280.0, 720.0);

        let groups = build_groups(&ws, &config, &[], "toggle pane zoom", Language::En);
        assert!(!groups[0].items[0].enabled, "single pane should disable zoom");

        let mut p = CommandPalette {
            open: true,
            query: "toggle pane zoom".into(),
            ..Default::default()
        };
        let (pos, _, _) = palette_geom(Rect::from_min_size(Pos2::ZERO, screen));
        let click_pos = Pos2::new(
            pos.x + ui_theme::POPUP_INNER_PAD + 80.0,
            pos.y + ui_theme::POPUP_INNER_PAD + SEARCH_H + SEP_H + GROUP_H + ui_theme::MENU_ROW_H * 0.5,
        );
        let _ = run_palette(&ctx, &mut p, &ws, &config, screen, vec![]);
        let (enter_act, _) = run_palette(
            &ctx,
            &mut p,
            &ws,
            &config,
            screen,
            vec![egui::Event::Key {
                key: EKey::Enter,
                physical_key: Some(EKey::Enter),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(enter_act.is_none());
        assert!(p.open);

        let (click_act, _) = run_palette(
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
        assert!(click_act.is_none());
        assert!(p.open);

        // With two panes, TogglePaneZoom is enabled.
        ws.tabs[0].layout = crate::layout::LayoutNode::Split {
            direction: crate::layout::SplitDir::Vertical,
            ratio: 0.5,
            first: Box::new(crate::layout::LayoutNode::Leaf(1)),
            second: Box::new(crate::layout::LayoutNode::Leaf(2)),
        };
        let two_pane_groups = build_groups(&ws, &config, &[], "toggle pane zoom", Language::En);
        assert!(two_pane_groups[0].items[0].enabled);
    }

    #[test]
    fn close_tab_shows_close_pane_and_matches_split_when_split_en_and_es() {
        let mut ws = crate::layout::tests::bare(&[("Shell", false)]);
        let config = Config::default();

        for (lang, tab_label, pane_label) in [
            (Language::En, "Close tab", "Close pane"),
            (Language::Es, "Cerrar pestaña", "Cerrar panel"),
        ] {
            // Single pane: Close tab / Cerrar pestaña, not matched by "split".
            let one_all = build_groups(&ws, &config, &[], "", lang);
            let close_one = one_all[0]
                .items
                .iter()
                .find(|i| matches!(i.action, PaletteAction::Shortcut(ShortcutAction::CloseTab)))
                .unwrap();
            assert_eq!(close_one.label, tab_label);
            assert_eq!(close_one.shortcut, "Ctrl+Shift+W");
            let one_split = build_groups(&ws, &config, &[], "split", lang);
            let has_close_one = one_split.iter().flat_map(|g| &g.items).any(|i| {
                matches!(i.action, PaletteAction::Shortcut(ShortcutAction::CloseTab))
            });
            assert!(!has_close_one);

            // Split pane: Close pane / Cerrar panel, matched by "split", "unsplit", and "dividir".
            ws.tabs[0].layout = crate::layout::LayoutNode::Split {
                direction: crate::layout::SplitDir::Vertical,
                ratio: 0.5,
                first: Box::new(crate::layout::LayoutNode::Leaf(1)),
                second: Box::new(crate::layout::LayoutNode::Leaf(2)),
            };
            for q in ["split", "unsplit", "dividir"] {
                let groups = build_groups(&ws, &config, &[], q, lang);
                let close_split = groups
                    .iter()
                    .flat_map(|g| &g.items)
                    .find(|i| matches!(i.action, PaletteAction::Shortcut(ShortcutAction::CloseTab)))
                    .expect("Close pane should match split query");
                assert_eq!(close_split.label, pane_label);
                assert_eq!(close_split.shortcut, "Ctrl+Shift+W");
            }
            ws.tabs[0].layout = crate::layout::LayoutNode::Leaf(1);
        }
    }

    #[test]
    fn command_mark_actions_appear_in_palette_en_es_and_are_disabled_without_marks() {
        let ws = crate::layout::tests::bare(&[("Shell", false)]);
        let config = Config::default();
        for (lang, prev, next, copy) in [
            (
                Language::En,
                "Previous command",
                "Next command",
                "Copy last command output",
            ),
            (
                Language::Es,
                "Comando anterior",
                "Comando siguiente",
                "Copiar salida del último comando",
            ),
        ] {
            let groups = build_groups(&ws, &config, &[], "", lang);
            let items: Vec<&PaletteItem> = groups.iter().flat_map(|g| &g.items).collect();
            for (action, label) in [
                (ShortcutAction::PrevCommand, prev),
                (ShortcutAction::NextCommand, next),
                (ShortcutAction::CopyLastCommandOutput, copy),
            ] {
                let item = items
                    .iter()
                    .find(|i| matches!(i.action, PaletteAction::Shortcut(a) if a == action))
                    .unwrap_or_else(|| panic!("missing {action:?} in {lang:?}"));
                assert_eq!(item.label, label);
                assert!(!item.enabled, "{action:?} should be disabled without marks");
            }
        }
    }

    #[test]
    fn disabled_launcher_is_omitted_from_palette() {
        let ws = crate::layout::tests::bare(&[("a", false)]);
        let mut cfg = Config::default();
        let disabled = cfg.launchers[0].name.clone();
        cfg.launchers[0].enabled = false;
        let groups = build_groups(&ws, &cfg, &[], "", Language::En);
        let launcher_labels: Vec<&str> = groups
            .iter()
            .filter(|g| g.heading == t(Language::En, Key::Launchers))
            .flat_map(|g| &g.items)
            .map(|i| i.label.as_str())
            .collect();
        assert!(!launcher_labels.contains(&disabled.as_str()));
    }

    #[test]
    fn e2e_osc133_cycle_jump_copy_and_alt_screen_disables_palette_action() {
        let mut session = crate::terminal::TerminalSession::spawn_test_harness();
        let mut stream = Vec::new();
        stream.extend_from_slice(b"\x1b]133;A\x07$ \x1b]133;B\x07echo first\r\n\x1b]133;C\x07first line\r\n\x1b]133;D;0\x07");
        for i in 0..30 {
            stream.extend_from_slice(format!("pad {i}\r\n").as_bytes());
        }
        stream.extend_from_slice(b"\x1b]133;A\x07$ \x1b]133;B\x07echo err\r\n\x1b]133;C\x07err line\r\n\x1b]133;D;1\x07");
        session.test_feed_bytes(&stream);

        assert!(session.has_command_marks());
        assert_eq!(session.last_command_output().as_deref(), Some("err line"));
        assert!(session.jump_command(true), "should jump to earlier command mark");
        assert!(session.jump_command(false), "should jump back toward latest mark");

        let mut ws = crate::layout::tests::bare(&[("shell", false)]);
        let pane_id = ws.tabs[0].focused_pane;
        ws.tabs[0].sessions.insert(pane_id, session);
        let cfg = Config::default();

        let enabled_in_palette = |ws: &Workspace| {
            build_groups(ws, &cfg, &[], "", Language::En)
                .iter()
                .flat_map(|g| &g.items)
                .find(|i| matches!(i.action, PaletteAction::Shortcut(ShortcutAction::CopyLastCommandOutput)))
                .expect("CopyLastCommandOutput item")
                .enabled
        };
        assert!(enabled_in_palette(&ws));

        ws.tabs[0]
            .sessions
            .get_mut(&pane_id)
            .unwrap()
            .test_feed_bytes(b"\x1b[?1049h");
        assert!(ws.tabs[0].sessions[&pane_id].last_command_output().is_none());
        assert!(!enabled_in_palette(&ws));
    }

    #[test]
    fn e2e_every_shortcut_action_wired_in_en_and_es() {
        let ws = crate::layout::tests::bare(&[("shell", false)]);
        let config = Config::default();
        let map = shortcuts::keymap(&config.shortcuts);
        for lang in [Language::En, Language::Es] {
            let groups = build_groups(&ws, &config, &[], "", lang);
            let present: Vec<ShortcutAction> = groups
                .iter()
                .flat_map(|g| &g.items)
                .filter_map(|item| match item.action {
                    PaletteAction::Shortcut(a) => Some(a),
                    _ => None,
                })
                .collect();
            for row in map.rows() {
                let in_menu = present.contains(&row.action);
                let excluded = EXCLUDED_ACTIONS.contains(&row.action);
                assert!(
                    in_menu ^ excluded,
                    "lang={lang:?} action={:?}: in_menu={in_menu}, excluded={excluded}",
                    row.action
                );
            }
        }
    }
}
