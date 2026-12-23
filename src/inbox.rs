//! Notifications inbox: the tab bar's tray icon opens a small panel listing past
//! notifications (agent done, sessions that exited with an error), newest first, at most 100,
//! in memory only. Clicking one focuses its tab and marks it read.

use crate::i18n::{self, Key as I18nKey, Language};
use crate::ui_theme::{self, Icon};
use egui::{Align2, CornerRadius, FontFamily, FontId, Key, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const MAX_ITEMS: usize = 100;
const WIDTH: f32 = 340.0;
const PAD_Y: f32 = 8.0;
const LINE_GAP: f32 = 3.0;

fn state_label(kind: Kind, lang: Language) -> &'static str {
    match kind {
        Kind::NeedsYou => i18n::t(lang, I18nKey::NeedsYou),
        Kind::Done => i18n::t(lang, I18nKey::Done),
        Kind::Error => i18n::t(lang, I18nKey::Exited),
    }
}

fn kind_color(kind: Kind) -> egui::Color32 {
    match kind {
        Kind::NeedsYou => ui_theme::NEEDS,
        Kind::Done | Kind::Error => ui_theme::TEXT_MUTED,
    }
}

/// Stacked row: pad + line1 + gap + line2 + gap + line3 + pad.
pub(crate) fn inbox_row_height(line1: f32, line2: f32, line3: f32) -> f32 {
    PAD_Y + line1 + LINE_GAP + line2 + LINE_GAP + line3 + PAD_Y
}

fn relative_inbox_time(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86_400)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    NeedsYou,
    Done,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    pub tab_id: u64,
    pub tab_name: String,
    pub text: String,
    pub turn: Option<Duration>,
    /// When it was pushed (for relative age).
    pub at: Instant,
    pub read: bool,
}

#[derive(Default)]
pub struct Inbox {
    items: VecDeque<Item>,
    open: bool,
    /// Filter chip: every tab, or only the active one.
    this_tab_only: bool,
}

impl Inbox {
    pub fn push(&mut self, kind: Kind, tab_id: u64, tab_name: &str, text: String) {
        self.push_turn(kind, tab_id, tab_name, text, None);
    }

    pub fn push_turn(
        &mut self,
        kind: Kind,
        tab_id: u64,
        tab_name: &str,
        text: String,
        turn: Option<Duration>,
    ) {
        self.items.push_front(Item {
            kind,
            tab_id,
            tab_name: tab_name.to_owned(),
            text,
            turn,
            at: Instant::now(),
            read: false,
        });
        self.items.truncate(MAX_ITEMS);
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Unread notifications — drives the tab-bar badge dot.
    pub fn has_items(&self) -> bool {
        self.items.iter().any(|i| !i.read)
    }

    pub fn has_needs_you(&self) -> bool {
        self.items.iter().any(|i| !i.read && i.kind == Kind::NeedsYou)
    }

    /// Newest first; only `active_tab`'s when the filter says so.
    fn visible(&self, active_tab: Option<u64>) -> impl Iterator<Item = &Item> {
        let only = self.this_tab_only.then_some(active_tab).flatten();
        self.items.iter().filter(move |i| only.is_none_or(|id| i.tab_id == id))
    }

    fn mark_read(&mut self, tab_id: u64, text: &str) {
        if let Some(item) = self.items.iter_mut().find(|i| i.tab_id == tab_id && i.text == text && !i.read) {
            item.read = true;
        }
    }

    /// Draws the panel under `icon` (its right edge aligned); returns the tab to focus.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        icon: Rect,
        active_tab: Option<u64>,
        lang: Language,
    ) -> Option<u64> {
        if !self.open {
            return None;
        }
        let mut focus = None;
        let mut clicked_text: Option<String> = None;
        let mut close = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let inbox_id = egui::Id::unique("notifications_inbox");
        let now = Instant::now();
        let area = egui::Area::new(inbox_id)
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(Pos2::new(icon.right(), icon.bottom() + 6.0))
            .show(ctx, |ui| {
                ui_theme::popup_chrome_frame()
                    .show(ui, |ui| {
                        ui_theme::apply_popup_open_anim(ui, inbox_id);
                        ui.set_width(WIDTH);
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Notifications").size(13.0).color(ui_theme::TEXT));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let x = ui.add(egui::Button::new(ui_theme::icon(Icon::X, 13.0, ui_theme::TEXT_MUTED)).frame(false));
                                if x.on_hover_text("Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                        let label = if self.this_tab_only { "This tab" } else { "All tabs" };
                        let chip = egui::Button::new(egui::RichText::new(label).size(ui_theme::SIZE_UI_SMALL).color(ui_theme::TEXT_MUTED))
                            .fill(ui_theme::BG)
                            .stroke(Stroke::new(1.0, ui_theme::CHIP_BORDER))
                            .corner_radius(CornerRadius::same(ui_theme::RADIUS_PILL));
                        if ui.add(chip).on_hover_text("Show notifications from all tabs or only this one").clicked() {
                            self.this_tab_only = !self.this_tab_only;
                        }
                        let items: Vec<Item> = self.visible(active_tab).cloned().collect();
                        if items.is_empty() {
                            ui.add_space(18.0);
                            ui.vertical_centered(|ui| ui.label(ui_theme::text_sub("No notifications")));
                            ui.add_space(18.0);
                            return;
                        }
                        egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for item in &items {
                                if row(ui, item, lang, now).clicked() {
                                    focus = Some(item.tab_id);
                                    clicked_text = Some(item.text.clone());
                                }
                            }
                        });
                    });
            });
        let clicked_away = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !icon.contains(p))
        });
        if let (Some(tab_id), Some(text)) = (focus, clicked_text.as_deref()) {
            self.mark_read(tab_id, text);
        }
        if close || clicked_away || focus.is_some() {
            self.open = false;
        }
        focus
    }
}

fn row(ui: &mut egui::Ui, item: &Item, lang: Language, now: Instant) -> egui::Response {
    let state = state_label(item.kind, lang);
    let age = relative_inbox_time(now.saturating_duration_since(item.at));
    let font_sm = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
    let font_body = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let state_galley = ui.fonts_mut(|f| f.layout_no_wrap(state.to_owned(), font_sm.clone(), ui_theme::TEXT_MUTED));
    let msg_galley = ui.fonts_mut(|f| f.layout_no_wrap(item.text.clone(), font_body, ui_theme::TEXT));
    let name_galley = ui.fonts_mut(|f| {
        f.layout_no_wrap(turn_line_text(item), font_sm.clone(), ui_theme::TEXT_FAINT)
    });
    let age_galley = ui.fonts_mut(|f| f.layout_no_wrap(age, font_sm, ui_theme::TEXT_FAINT));
    let state_h = state_galley.size().y;
    let msg_h = msg_galley.size().y;
    let name_h = name_galley.size().y;
    let age_w = age_galley.size().x;
    let h = inbox_row_height(state_h, msg_h, name_h);
    let w = ui.available_width().max(WIDTH - 16.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let p = ui.painter().with_clip_rect(rect);
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::HOVER);
    }
    let dot = kind_color(item.kind);
    let line1_y = rect.top() + PAD_Y;
    p.circle_filled(Pos2::new(rect.left() + 10.0, line1_y + state_h * 0.5), 3.0, dot);
    let text_x = rect.left() + 22.0;
    p.galley(Pos2::new(text_x, line1_y), state_galley, ui_theme::TEXT_MUTED);
    p.galley(
        Pos2::new(rect.right() - 8.0 - age_w, line1_y),
        age_galley,
        ui_theme::TEXT_FAINT,
    );
    let line2_y = line1_y + state_h + LINE_GAP;
    p.galley(Pos2::new(text_x, line2_y), msg_galley, ui_theme::TEXT);
    let line3_y = line2_y + msg_h + LINE_GAP;
    p.galley(Pos2::new(text_x, line3_y), name_galley, ui_theme::TEXT_FAINT);
    resp.on_hover_text("Go to tab")
}

fn turn_line_text(item: &Item) -> String {
    match item.turn.and_then(crate::status::format_turn_duration) {
        Some(turn) => format!("{} · {turn}", item.tab_name),
        None => item.tab_name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_notifications_are_labelled_done_not_waiting() {
        assert_eq!(state_label(Kind::Done, Language::En), "Done");
        assert_eq!(state_label(Kind::Done, Language::Es), "Listo");
        assert_eq!(state_label(Kind::NeedsYou, Language::En), "Needs you");
        assert_eq!(state_label(Kind::NeedsYou, Language::Es), "Te necesita");
        assert_eq!(kind_color(Kind::NeedsYou), ui_theme::NEEDS);
        assert_eq!(kind_color(Kind::Done), ui_theme::TEXT_MUTED);
        assert_eq!(kind_color(Kind::Error), ui_theme::TEXT_MUTED);
    }

    #[test]
    fn inbox_tab_line_includes_a_turn_duration_when_available() {
        let item = |turn| Item {
            kind: Kind::Done,
            tab_id: 1,
            tab_name: "agent".into(),
            text: "done".into(),
            at: Instant::now(),
            read: false,
            turn,
        };
        assert_eq!(turn_line_text(&item(None)), "agent");
        assert_eq!(
            turn_line_text(&item(Some(Duration::from_secs(252)))),
            "agent · 4m 12s"
        );
    }

    #[test]
    fn only_unread_needs_you_items_set_the_red_inbox_badge() {
        let mut inbox = Inbox::default();
        inbox.push(Kind::Done, 1, "tab", "done".into());
        assert!(inbox.has_items());
        assert!(!inbox.has_needs_you());
        inbox.push(Kind::NeedsYou, 1, "tab", "needs you".into());
        assert!(inbox.has_needs_you());
        inbox.mark_read(1, "needs you");
        assert!(!inbox.has_needs_you());
        assert!(inbox.has_items(), "unread done items keep the neutral badge");
    }

    #[test]
    fn newest_first_capped_at_100_and_filtered_by_tab() {
        let mut inbox = Inbox::default();
        for i in 0..105u64 {
            inbox.push(Kind::Done, i % 2, "tab", format!("n{i}"));
        }
        assert_eq!(inbox.items.len(), MAX_ITEMS);
        assert_eq!(inbox.visible(Some(1)).next().unwrap().text, "n104", "newest first, all tabs");
        assert_eq!(inbox.items.back().unwrap().text, "n5", "oldest dropped");
        inbox.this_tab_only = true;
        assert!(inbox.visible(Some(1)).all(|i| i.tab_id == 1));
        assert_eq!(inbox.visible(Some(1)).count(), 50);
        assert_eq!(inbox.visible(None).count(), 100, "no active tab: nothing to filter by");
    }

    #[test]
    fn click_marks_item_read_and_clears_badge() {
        let mut inbox = Inbox::default();
        inbox.push(Kind::Done, 1, "opencode", "opencode finished working".into());
        assert!(inbox.has_items());
        inbox.mark_read(1, "opencode finished working");
        assert!(!inbox.has_items());
        assert!(inbox.items[0].read);
    }

    #[test]
    fn the_panel_draws_empty_and_full_and_esc_closes_it() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let icon = Rect::from_min_size(Pos2::new(900.0, 8.0), Vec2::splat(22.0));
        let mut inbox = Inbox::default();
        let frame = |inbox: &mut Inbox, events: Vec<egui::Event>| {
            let raw = egui::RawInput { events, ..Default::default() };
            let mut focus = None;
            let mut out = ctx.run_ui(raw, |ui| {
                focus = inbox.show(ui.ctx(), icon, Some(1), Language::En);
            });
            out.textures_delta.clear();
            focus
        };
        inbox.toggle();
        assert_eq!(frame(&mut inbox, Vec::new()), None);
        inbox.push(Kind::Error, 1, "pwsh", "pwsh exited with code 1".into());
        inbox.push(Kind::Done, 2, "Claude", "Claude finished working".into());
        assert_eq!(frame(&mut inbox, Vec::new()), None);
        assert!(inbox.is_open());
        let esc = egui::Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        frame(&mut inbox, vec![esc]);
        assert!(!inbox.is_open());
    }
}
