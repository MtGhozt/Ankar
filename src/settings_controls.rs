//! Settings controls: black fill, 1 px #262626, #181818 only for hover or selected.

use crate::ui_theme::{self, Icon, BORDER, NEEDS, TEXT, TEXT_MUTED};
use egui::{Color32, CornerRadius, CursorIcon, FontFamily, FontId, Rect, Response, RichText, Sense, Stroke, Ui, Vec2};

const CTRL_H: f32 = 28.0;
const ROW_PAD_V: f32 = 10.0;
const RADIUS: u8 = 8;
const TOGGLE_W: f32 = 36.0;
const TOGGLE_H: f32 = 20.0;
const TOGGLE_KNOB_R: f32 = 6.0;
const TOGGLE_ANIM_SEC: f32 = 0.15;
const SEG_H: f32 = 26.0;
const KEY_CAP_H: f32 = 20.0;
const KEY_CAP_MIN_W: f32 = 22.0;
const KEY_CAP_GAP: f32 = 4.0;
const TOGGLE_TRACK_ON: Color32 = Color32::from_rgb(0xED, 0xED, 0xED);
const TOGGLE_KNOB_OFF: Color32 = Color32::from_rgb(0x4A, 0x4A, 0x4A);

fn hand(ui: &Ui, resp: &Response) {
    if resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
}
fn outline(ui: &Ui, rect: Rect, radius: u8) {
    ui.painter().rect_stroke(rect, CornerRadius::same(radius), Stroke::new(ui_theme::STROKE, BORDER), egui::epaint::StrokeKind::Inside);
}
fn icon_galley(ui: &Ui, kind: Icon, size: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout_no_wrap(kind.codepoint().to_string(), FontId::new(size, FontFamily::Name(ui_theme::FONT_ICONS.into())), color)
}
pub fn section_label(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text.to_uppercase()).size(ui_theme::SIZE_SUB).color(TEXT_MUTED));
    ui.add_space(2.0);
}
pub fn row(ui: &mut Ui, title: &str, subtitle: &str, control: impl FnOnce(&mut Ui)) {
    let sub = !subtitle.is_empty();
    let h = if sub { 52.0 } else { 40.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
    let painter = ui.painter();
    let title_g = painter.layout_no_wrap(title.to_string(), egui::TextStyle::Body.resolve(ui.style()), TEXT);
    let title_y = if sub { rect.top() + ROW_PAD_V } else { rect.center().y - title_g.size().y * 0.5 };
    let title_h = title_g.size().y;
    painter.galley(egui::pos2(rect.left(), title_y), title_g, TEXT);
    if sub {
        let sub_g = painter.layout_no_wrap(subtitle.to_string(), egui::TextStyle::Small.resolve(ui.style()), TEXT_MUTED);
        painter.galley(egui::pos2(rect.left(), rect.top() + ROW_PAD_V + title_h + 4.0), sub_g, TEXT_MUTED);
    }
    // Right-align on the next frame: this frame's content width is the slot width, left-to-right inside it.
    let max_w = ui.available_width().min(280.0);
    let id = ui.auto_id_with("row_slot_w");
    let used = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(max_w).clamp(1.0, max_w);
    let slot_h = (rect.height() - ROW_PAD_V * 2.0).max(CTRL_H).min(rect.height());
    let right = Rect::from_center_size(
        egui::pos2(rect.right() - used * 0.5, rect.center().y),
        Vec2::new(used, slot_h),
    );
    let mut slot = ui.new_child(
        egui::UiBuilder::new().max_rect(right).layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    slot.set_clip_rect(right);
    control(&mut slot);
    let w = slot.min_rect().width().clamp(1.0, max_w);
    ui.data_mut(|d| d.insert_temp(id, w));
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, BORDER));
}
pub fn toggle(ui: &mut Ui, on: &mut bool) -> bool {
    let id = ui.auto_id_with("toggle");
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(TOGGLE_W, TOGGLE_H), Sense::click());
    hand(ui, &resp);
    let changed = resp.clicked();
    if changed {
        *on = !*on;
    }
    let t = if ui_theme::motion::reduced_motion() {
        if *on { 1.0 } else { 0.0 }
    } else {
        ui.ctx().animate_bool_with_time_and_easing(id, *on, TOGGLE_ANIM_SEC, ui_theme::motion::ease_out_cubic)
    };
    let painter = ui.painter();
    let track = CornerRadius::same(10);
    let track_fill = ui_theme::mix_color(Color32::BLACK, TOGGLE_TRACK_ON, t);
    painter.rect_filled(rect, track, track_fill);
    if t < 0.999 {
        painter.rect_stroke(rect, track, Stroke::new(ui_theme::STROKE, BORDER), egui::epaint::StrokeKind::Inside);
    }
    let pad = TOGGLE_KNOB_R + 2.0;
    let knob_left = rect.left() + pad;
    let knob_right = rect.right() - pad;
    let knob_x = knob_left + (knob_right - knob_left) * t;
    let knob_color = ui_theme::mix_color(TOGGLE_KNOB_OFF, Color32::BLACK, t);
    painter.circle_filled(egui::pos2(knob_x, rect.center().y), TOGGLE_KNOB_R, knob_color);
    changed
}
pub fn slider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, value_text: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(120.0, 18.0), Sense::click_and_drag());
    let mut changed = false;
    if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged()) {
        let t = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let next = range.start() + t * (range.end() - range.start());
        if (next - *value).abs() > f32::EPSILON { *value = next; changed = true; }
    }
    let span = range.end() - range.start();
    let t = if span > 0.0 { ((*value - range.start()) / span).clamp(0.0, 1.0) } else { 0.0 };
    let y = rect.center().y;
    ui.painter().hline(rect.x_range(), y, Stroke::new(1.0, BORDER));
    ui.painter().circle_filled(egui::pos2(rect.left() + t * rect.width(), y), 6.0, TEXT);
    ui.label(RichText::new(value_text).size(ui_theme::SIZE_UI).color(TEXT));
    changed
}
pub fn segmented(ui: &mut Ui, labels: &[&str], selected: usize) -> Option<usize> {
    ui.set_max_width(ui.available_width());
    let mut picked = None;
    egui::Frame::NONE
        .stroke(Stroke::new(ui_theme::STROKE, BORDER))
        .corner_radius(CornerRadius::same(ui_theme::RADIUS_PILL))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.set_min_height(SEG_H - 4.0);
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                for (i, label) in labels.iter().enumerate() {
                    let fill = if i == selected { ui_theme::SURFACE_2 } else { Color32::TRANSPARENT };
                    let resp = egui::Frame::NONE
                        .fill(fill)
                        .corner_radius(CornerRadius::same(ui_theme::RADIUS_PILL))
                        .inner_margin(egui::Margin::symmetric(10, 3))
                        .show(ui, |ui| ui.label(RichText::new(*label).size(ui_theme::SIZE_UI).color(TEXT)))
                        .response
                        .interact(Sense::click());
                    hand(ui, &resp);
                    if resp.clicked() {
                        picked = Some(i);
                    }
                }
            });
        });
    picked
}
pub fn select(ui: &mut Ui, id: &str, current: &str, options: &[String], force_open: bool) -> Option<usize> {
    let style = egui::TextStyle::Body.resolve(ui.style());
    let measure = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), style.clone(), TEXT).size().x;
    let content_w = options
        .iter()
        .map(|o| measure(o.as_str()))
        .fold(measure(current), f32::max);
    let width = 140.0_f32.max(content_w + 28.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, CTRL_H), Sense::click());
    hand(ui, &resp);
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    outline(ui, rect, RADIUS);
    let galley = ui.painter().layout_no_wrap(current.to_string(), egui::TextStyle::Body.resolve(ui.style()), TEXT);
    ui.painter().galley(egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y * 0.5), galley, TEXT);
    let ig = icon_galley(ui, Icon::ChevronDown, 14.0, TEXT_MUTED);
    ui.painter().galley(egui::pos2(rect.right() - 18.0, rect.center().y - ig.size().y * 0.5), ig, TEXT_MUTED);
    let popup_id = ui.make_persistent_id(id);
    let mut open = ui.data(|d| d.get_temp::<bool>(popup_id).unwrap_or(false));
    if force_open {
        open = true;
    } else if resp.clicked() {
        open = !open;
    }
    let mut picked = None;
    if open {
        egui::Area::new(popup_id.with("menu")).order(egui::Order::Foreground).fixed_pos(rect.left_bottom()).show(ui.ctx(), |ui| {
            egui::Frame::NONE.fill(Color32::BLACK).stroke(Stroke::new(ui_theme::STROKE, BORDER)).corner_radius(CornerRadius::same(RADIUS)).inner_margin(4).show(ui, |ui| {
                ui.set_min_width(width);
                ui.set_width(width);
                for (i, opt) in options.iter().enumerate() {
                    ui.set_min_width(width);
                    if ui.selectable_label(opt == current, opt.as_str()).clicked() { picked = Some(i); }
                }
            });
        });
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            open = false;
        }
        if picked.is_some() || (ui.input(|i| i.pointer.any_click()) && !resp.clicked()) { open = false; }
    }
    ui.data_mut(|d| d.insert_temp(popup_id, open));
    picked
}
pub fn underline_text(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    let resp = ui.add(egui::TextEdit::singleline(text).hint_text(hint).frame(egui::Frame::NONE).desired_width(160.0));
    ui.painter().hline(resp.rect.x_range(), resp.rect.bottom(), Stroke::new(1.0, BORDER));
    resp
}
pub struct Swatch { pub color: Color32, pub id: &'static str }
pub fn swatches(ui: &mut Ui, selected: &str, items: &[Swatch]) -> Option<&'static str> {
    let mut picked = None;
    ui.spacing_mut().item_spacing.x = 8.0;
    for item in items {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
        hand(ui, &resp);
        if item.id.eq_ignore_ascii_case(selected) { ui.painter().circle_stroke(rect.center(), 10.0, Stroke::new(1.5, TEXT)); }
        ui.painter().circle_filled(rect.center(), 7.0, item.color);
        if resp.clicked() { picked = Some(item.id); }
    }
    picked
}
pub fn outline_button(ui: &mut Ui, icon: Option<Icon>, label: &str) -> Response {
    let resp = egui::Frame::NONE.stroke(Stroke::new(ui_theme::STROKE, BORDER)).corner_radius(CornerRadius::same(ui_theme::RADIUS_PILL)).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // This header is right-to-left, and `horizontal` follows that. Put the label
            // first so the icon still lands on the left. A nested layout grew the row.
            let text = RichText::new(label).size(ui_theme::SIZE_UI).color(TEXT);
            if ui.layout().prefer_right_to_left() {
                ui.label(text);
                if let Some(icon) = icon { ui.label(ui_theme::icon(icon, 14.0, TEXT)); }
            } else {
                if let Some(icon) = icon { ui.label(ui_theme::icon(icon, 14.0, TEXT)); }
                ui.label(text);
            }
        });
    }).response.interact(Sense::click());
    hand(ui, &resp);
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    resp
}
pub fn key_cap(ui: &mut Ui, text: &str) -> Response {
    ui.spacing_mut().item_spacing.x = KEY_CAP_GAP;
    let font = FontId::new(ui_theme::SIZE_KBD, FontFamily::Monospace);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), TEXT);
    let inner_w = galley.size().x.max(KEY_CAP_MIN_W - 8.0);
    let size = Vec2::new(inner_w + 8.0, KEY_CAP_H);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        Color32::BLACK,
        Stroke::new(1.0, BORDER),
        egui::epaint::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(rect.center().x - galley.size().x * 0.5, rect.center().y - galley.size().y * 0.5),
        galley,
        TEXT,
    );
    resp
}
pub fn danger_text(ui: &mut Ui, label: &str) -> Response {
    let resp = ui.add(egui::Label::new(RichText::new(label).color(NEEDS)).sense(Sense::click()));
    hand(ui, &resp);
    resp
}

pub fn search_pill(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    search_pill_tail(ui, text, hint, "")
}

pub fn search_pill_tail(ui: &mut Ui, text: &mut String, hint: &str, tail: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), CTRL_H), Sense::hover());
    outline(ui, rect, ui_theme::RADIUS_PILL);
    let ig = icon_galley(ui, Icon::Search, 14.0, TEXT_MUTED);
    ui.painter().galley(egui::pos2(rect.left() + 10.0, rect.center().y - ig.size().y * 0.5), ig, TEXT_MUTED);
    let tail_w = if tail.is_empty() {
        0.0
    } else {
        ui.painter().layout_no_wrap(tail.to_string(), egui::TextStyle::Small.resolve(ui.style()), TEXT_MUTED).size().x + 14.0
    };
    if tail_w > 0.0 {
        let g = ui.painter().layout_no_wrap(tail.to_string(), egui::TextStyle::Small.resolve(ui.style()), TEXT_MUTED);
        ui.painter().galley(egui::pos2(rect.right() - 10.0 - g.size().x, rect.center().y - g.size().y * 0.5), g, TEXT_MUTED);
    }
    let edit = Rect::from_min_max(
        egui::pos2(rect.left() + 28.0, rect.center().y - 10.0),
        egui::pos2(rect.right() - 8.0 - tail_w, rect.center().y + 10.0),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(edit)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.add(
        egui::TextEdit::singleline(text)
            .hint_text(RichText::new(hint).color(TEXT_MUTED))
            .frame(egui::Frame::NONE)
            .desired_width(edit.width()),
    );
    resp
}
