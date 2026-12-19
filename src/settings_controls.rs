//! Settings controls: black fill, 1 px #262626, #181818 only for hover or selected.

use crate::ui_theme::{self, Icon, BORDER, NEEDS, SURFACE_2, TEXT, TEXT_MUTED};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Margin, Rect,
    Response, RichText, Sense, Stroke, Ui, Vec2,
};

pub(crate) const CTRL_H: f32 = 28.0;
/// Shared settings search field height (~28 px).
pub(crate) const SEARCH_H: f32 = CTRL_H;
/// Cap for Keyboard "Search shortcuts" so it does not span the content column.
pub(crate) const SEARCH_MAX_W: f32 = 360.0;
const ROW_PAD_V: f32 = 10.0;
const RADIUS: u8 = 8;
/// Corner radius for settings search pills (matches other controls).
pub(crate) const SEARCH_RADIUS: u8 = RADIUS;

#[inline]
pub fn settings_search_id() -> egui::Id {
    egui::Id::unique("settings_search")
}

#[inline]
pub fn shortcuts_search_id() -> egui::Id {
    egui::Id::unique("keyboard_search")
}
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
    let mut text_w = title_g.size().x;
    painter.galley(egui::pos2(rect.left(), title_y), title_g, TEXT);
    if sub {
        let sub_g = painter.layout_no_wrap(subtitle.to_string(), egui::TextStyle::Small.resolve(ui.style()), TEXT_MUTED);
        text_w = text_w.max(sub_g.size().x);
        painter.galley(egui::pos2(rect.left(), rect.top() + ROW_PAD_V + title_h + 4.0), sub_g, TEXT_MUTED);
    }
    // Right-align on the next frame: this frame's content width is the slot width, left-to-right inside it.
    // The slot takes whatever the text leaves free so wide (Spanish) controls are not clipped.
    let max_w = (rect.width() - text_w - 24.0).max(280.0).min(ui.available_width());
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
    let width = 140.0_f32.max(content_w + 28.0).min(ui.available_width().max(140.0));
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
        // Popup width matches the control; rows are full-width (hover fill, check on the right).
        let popup_w = rect.width();
        egui::Area::new(popup_id.with("menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.left_bottom())
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(Color32::BLACK)
                    .stroke(Stroke::new(ui_theme::STROKE, BORDER))
                    .corner_radius(CornerRadius::same(RADIUS))
                    .inner_margin(4)
                    .show(ui, |ui| {
                        ui.set_min_width(popup_w);
                        ui.set_max_width(popup_w);
                        ui.set_width(popup_w);
                        for (i, opt) in options.iter().enumerate() {
                            if select_row(ui, opt, opt == current).clicked() {
                                picked = Some(i);
                            }
                        }
                    });
            });
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            open = false;
        }
        if picked.is_some() || (ui.input(|i| i.pointer.any_click()) && !resp.clicked()) {
            open = false;
        }
    }
    ui.data_mut(|d| d.insert_temp(popup_id, open));
    picked
}

fn select_row(ui: &mut Ui, label: &str, checked: bool) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(4), SURFACE_2);
    }
    let text_right = if checked { rect.right() - 18.0 } else { rect.right() - 6.0 };
    let clip = rect.with_max_x(text_right);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), egui::TextStyle::Body.resolve(ui.style()), TEXT);
    ui.painter().with_clip_rect(clip).galley(
        egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
        galley,
        TEXT,
    );
    if checked {
        let c = egui::pos2(rect.right() - 10.0, rect.center().y);
        let stroke = Stroke::new(1.5, TEXT);
        ui.painter()
            .line_segment([egui::pos2(c.x - 4.0, c.y), egui::pos2(c.x - 1.0, c.y + 3.0)], stroke);
        ui.painter()
            .line_segment([egui::pos2(c.x - 1.0, c.y + 3.0), egui::pos2(c.x + 4.0, c.y - 3.0)], stroke);
    }
    hand(ui, &resp);
    resp
}

/// ~26 px outline pill for dense settings rows.
pub fn outline_pill(ui: &mut Ui, label: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::TextStyle::Body.resolve(ui.style()),
        TEXT,
    );
    let size = Vec2::new((galley.size().x + 20.0).max(48.0), 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    hand(ui, &resp);
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    outline(ui, rect, ui_theme::RADIUS_PILL);
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        TEXT,
    );
    resp
}

pub fn mono_value(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(ui_theme::SIZE_UI)
            .color(TEXT_MUTED)
            .family(FontFamily::Monospace),
    );
}

const FONT_MENU_W: f32 = 220.0;
const FONT_POPUP_MAX: f32 = 300.0;
const FONT_ROW_H: f32 = 24.0;

/// Compact searchable family list. Returns the chosen family name.
#[allow(clippy::too_many_arguments)]
pub fn font_select(
    ui: &mut Ui,
    id: &str,
    current: &str,
    mono: &[String],
    other: &[String],
    mono_label: &str,
    other_label: &str,
    search_hint: &str,
    force_open: bool,
) -> Option<String> {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(FONT_MENU_W, CTRL_H), Sense::click());
    hand(ui, &resp);
    ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
    outline(ui, rect, RADIUS);
    let style = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(current.to_string(), style, TEXT);
    let text_clip = rect.with_max_x(rect.right() - 22.0);
    ui.painter().with_clip_rect(text_clip).galley(
        egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y * 0.5),
        galley,
        TEXT,
    );
    let ig = icon_galley(ui, Icon::ChevronDown, 14.0, TEXT_MUTED);
    ui.painter().galley(egui::pos2(rect.right() - 18.0, rect.center().y - ig.size().y * 0.5), ig, TEXT_MUTED);

    let popup_id = ui.make_persistent_id(id);
    let mut open = ui.data(|d| d.get_temp::<bool>(popup_id).unwrap_or(false));
    let was_open = open;
    if force_open {
        open = true;
    } else if resp.clicked() {
        open = !open;
    }
    let just_opened = open && !was_open;
    let mut picked = None;
    if open {
        let q_id = popup_id.with("q");
        let hi_id = popup_id.with("hi");
        let search_id = popup_id.with("search");
        let mut query = ui.data(|d| d.get_temp::<String>(q_id).unwrap_or_default());
        let mut hi = ui.data(|d| d.get_temp::<usize>(hi_id).unwrap_or(0));
        let prev_query = query.clone();
        if just_opened {
            query.clear();
        }
        let key_up = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
        let key_down = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
        let key_enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let escape = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        ui.memory_mut(|m| m.request_focus(search_id));

        let screen = ui.ctx().viewport_rect();
        let below = screen.bottom() - rect.bottom() - 4.0;
        let above = rect.top() - screen.top() - 4.0;
        let up = below < FONT_POPUP_MAX + 24.0 && above > below;
        let room = (if up { above } else { below }).clamp(120.0, FONT_POPUP_MAX) - 8.0;
        let (pos, pivot) = if up {
            (rect.left_top(), egui::Align2::LEFT_BOTTOM)
        } else {
            (rect.left_bottom(), egui::Align2::LEFT_TOP)
        };
        let shown = egui::Area::new(popup_id.with("menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .pivot(pivot)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(Color32::BLACK)
                    .stroke(Stroke::new(ui_theme::STROKE, BORDER))
                    .corner_radius(CornerRadius::same(RADIUS))
                    .inner_margin(4)
                    .show(ui, |ui| {
                        ui.set_max_height(room);
                        ui.set_min_width(FONT_MENU_W - 8.0);
                        ui.set_width(FONT_MENU_W - 8.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        font_search(ui, &mut query, search_hint, search_id);
                        ui.add_space(4.0);
                        let list_max = (ui.available_height() - 4.0).max(48.0);
                        let q = query.trim().to_lowercase();
                        let mut faces: Vec<&str> = Vec::new();
                        let mut rows: Vec<FontRow<'_>> = Vec::new();
                        push_font_group(&mut rows, &mut faces, mono_label, mono, &q);
                        push_font_group(&mut rows, &mut faces, other_label, other, &q);
                        if just_opened {
                            hi = faces.iter().position(|n| n.eq_ignore_ascii_case(current)).unwrap_or(0);
                        } else if query != prev_query {
                            hi = 0;
                        }
                        if key_down {
                            hi = hi.saturating_add(1);
                        }
                        if key_up {
                            hi = hi.saturating_sub(1);
                        }
                        if !faces.is_empty() {
                            hi = hi.min(faces.len() - 1);
                        }
                        let pointer = ui.input(|i| i.pointer.delta().length() > 0.0);
                        let mut clicked = None;
                        egui::ScrollArea::vertical().max_height(list_max).auto_shrink([false, true]).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let mut face_i = 0usize;
                            for row in &rows {
                                match row {
                                    FontRow::Head(label) => {
                                        ui.add_space(4.0);
                                        ui.label(RichText::new(*label).size(ui_theme::SIZE_SUB).color(TEXT_MUTED));
                                    }
                                    FontRow::Face(name) => {
                                        let i = face_i;
                                        face_i += 1;
                                        let on = i == hi;
                                        let hit = font_row(ui, name, on, name.eq_ignore_ascii_case(current));
                                        if hit.hovered() && pointer && !key_up && !key_down {
                                            hi = i;
                                        }
                                        if hit.clicked() {
                                            clicked = Some((*name).to_string());
                                        }
                                        if on && (key_up || key_down || just_opened) {
                                            ui.scroll_to_rect(hit.rect, Some(egui::Align::Center));
                                        }
                                    }
                                }
                            }
                        });
                        if clicked.is_none() && key_enter {
                            clicked = faces.get(hi).map(|n| (*n).to_string());
                        }
                        clicked
                    })
                    .inner
            });
        picked = shown.inner;
        let outside = ui.input(|i| i.pointer.any_click())
            && !resp.clicked()
            && !shown.response.rect.contains(ui.input(|i| i.pointer.interact_pos().unwrap_or_default()));
        if picked.is_some() || outside || escape {
            open = false;
        }
        if force_open {
            open = true;
        }
        ui.data_mut(|d| {
            d.insert_temp(q_id, query);
            d.insert_temp(hi_id, hi);
        });
    }
    ui.data_mut(|d| d.insert_temp(popup_id, open));
    picked
}

enum FontRow<'a> {
    Head(&'a str),
    Face(&'a str),
}

fn push_font_group<'a>(rows: &mut Vec<FontRow<'a>>, faces: &mut Vec<&'a str>, label: &'a str, names: &'a [String], q: &str) {
    let mut added = false;
    for name in names {
        if q.is_empty() || name.to_lowercase().contains(q) {
            if !added {
                rows.push(FontRow::Head(label));
                added = true;
            }
            rows.push(FontRow::Face(name));
            faces.push(name);
        }
    }
}

fn font_search(ui: &mut Ui, text: &mut String, hint: &str, id: egui::Id) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), CTRL_H), Sense::hover());
    outline(ui, rect, ui_theme::RADIUS_PILL);
    let ig = icon_galley(ui, Icon::Search, 14.0, TEXT_MUTED);
    ui.painter().galley(egui::pos2(rect.left() + 10.0, rect.center().y - ig.size().y * 0.5), ig, TEXT_MUTED);
    let edit = Rect::from_min_max(
        egui::pos2(rect.left() + 28.0, rect.center().y - 10.0),
        egui::pos2(rect.right() - 8.0, rect.center().y + 10.0),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new().max_rect(edit).layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .hint_text(RichText::new(hint).color(TEXT_MUTED))
            .frame(egui::Frame::NONE)
            .desired_width(edit.width()),
    );
}

fn font_row(ui: &mut Ui, name: &str, highlighted: bool, checked: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), FONT_ROW_H), Sense::click());
    if highlighted || resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(4), SURFACE_2);
    }
    let text_right = if checked { rect.right() - 18.0 } else { rect.right() - 6.0 };
    let clip = rect.with_max_x(text_right);
    let galley = ui.painter().layout_no_wrap(name.to_string(), egui::TextStyle::Body.resolve(ui.style()), TEXT);
    ui.painter().with_clip_rect(clip).galley(
        egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
        galley,
        TEXT,
    );
    if checked {
        let c = egui::pos2(rect.right() - 10.0, rect.center().y);
        let stroke = Stroke::new(1.5, TEXT);
        ui.painter().line_segment([egui::pos2(c.x - 4.0, c.y), egui::pos2(c.x - 1.0, c.y + 3.0)], stroke);
        ui.painter().line_segment([egui::pos2(c.x - 1.0, c.y + 3.0), egui::pos2(c.x + 4.0, c.y - 3.0)], stroke);
    }
    hand(ui, &resp);
    resp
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
    search_pill_sized(ui, text, hint, "", settings_search_id(), ui.available_width())
}

/// How much width the trailing count may use without clipping `hint`.
pub(crate) fn search_pill_tail_width(ui: &Ui, field_w: f32, hint: &str, tail: &str) -> f32 {
    if tail.is_empty() {
        return 0.0;
    }
    let hint_w = ui
        .painter()
        .layout_no_wrap(hint.to_string(), egui::TextStyle::Body.resolve(ui.style()), TEXT_MUTED)
        .size()
        .x;
    let raw_tail = ui
        .painter()
        .layout_no_wrap(tail.to_string(), egui::TextStyle::Small.resolve(ui.style()), TEXT_MUTED)
        .size()
        .x
        + 14.0;
    // icon pad 28 + right pad 8
    let edit_budget = (field_w - 28.0 - 8.0).max(0.0);
    if edit_budget >= hint_w + raw_tail {
        raw_tail
    } else {
        // Prefer a full placeholder over the count.
        0.0
    }
}

pub fn search_pill_tail(ui: &mut Ui, text: &mut String, hint: &str, tail: &str) -> Response {
    let w = ui.available_width().min(SEARCH_MAX_W);
    search_pill_sized(ui, text, hint, tail, shortcuts_search_id(), w)
}

fn search_pill_sized(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    tail: &str,
    edit_id: egui::Id,
    width: f32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, SEARCH_H), Sense::click());
    outline(ui, rect, SEARCH_RADIUS);
    let ig = icon_galley(ui, Icon::Search, 14.0, TEXT_MUTED);
    ui.painter().galley(
        egui::pos2(rect.left() + 10.0, rect.center().y - ig.size().y * 0.5),
        ig,
        TEXT_MUTED,
    );
    let tail_w = search_pill_tail_width(ui, rect.width(), hint, tail);
    if tail_w > 0.0 {
        let g = ui
            .painter()
            .layout_no_wrap(tail.to_string(), egui::TextStyle::Small.resolve(ui.style()), TEXT_MUTED);
        ui.painter().galley(
            egui::pos2(rect.right() - 10.0 - g.size().x, rect.center().y - g.size().y * 0.5),
            g,
            TEXT_MUTED,
        );
    }
    let edit = Rect::from_min_max(
        egui::pos2(rect.left() + 28.0, rect.top()),
        egui::pos2(rect.right() - 8.0 - tail_w, rect.bottom()),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(edit_id.with("edit_ui"))
            .max_rect(edit)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    let edit_resp = child.add(
        egui::TextEdit::singleline(text)
            .id(edit_id)
            .hint_text(RichText::new(hint).color(TEXT_MUTED))
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .align(Align2::LEFT_CENTER)
            .desired_width(edit.width()),
    );
    // One click must own keys: drop the sibling search focus before taking ours.
    if resp.clicked() && !edit_resp.has_focus() {
        let other = if edit_id == settings_search_id() {
            shortcuts_search_id()
        } else {
            settings_search_id()
        };
        ui.memory_mut(|m| m.surrender_focus(other));
        edit_resp.request_focus();
    }
    edit_resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_search_drops_tail_so_placeholder_fits() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let wide = search_pill_tail_width(ui, 320.0, "Search shortcuts", "24 shortcuts");
            assert!(wide > 0.0, "wide field keeps the count");
            let narrow = search_pill_tail_width(ui, 100.0, "Search shortcuts", "24 shortcuts");
            assert_eq!(narrow, 0.0, "narrow field drops the count so the hint is not cut off");
        });
        out.textures_delta.clear();
    }
}
