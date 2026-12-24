//! Stats page charts: TOKENS BY DAY and WHEN THEY WORK. Painter rects and short texts only.

use super::format::format_tokens;
use super::panel::{ordered_range_days, BAR_IN, BAR_OUT, CARD_BORDER, MUTED};
use super::tables::agent_bar_color;
use super::{AgentFilter, DayBucket, StatsSnapshot};
use crate::i18n::{self, Key, Language};
use egui::{pos2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, Ui, Vec2};

/// Tokens chart: plot height, the label column on the left, the date row below.
const PLOT_H: f32 = 118.0;
const LABEL_W: f32 = 36.0;
const DATES_H: f32 = 16.0;
/// The zero line sits at 60 % of the plot: input goes up, output goes down.
const ZERO_FRAC: f32 = 0.6;

/// Old fixed layout used as the ratio reference for scaling.
const HEAT_REF_CELL: f32 = 12.0;
const HEAT_REF_GAP: f32 = 2.0;
const HEAT_CELL_MIN: f32 = 9.0;
const HEAT_CELL_MAX: f32 = 14.0;
const HEAT_LABEL_W: f32 = 14.0;
const HEAT_HOURS_H: f32 = 14.0;
const HEAT_LEGEND_H: f32 = 16.0;
const HEAT_DAY_FONT: f32 = 10.0;
const HEAT_HOUR_FONT: f32 = 9.0;
const HEAT_LEGEND_FONT: f32 = 10.0;
const HEAT_LEGEND_SQ: f32 = 10.0;
const HEAT_LEGEND_STEP: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct HeatmapLayout {
    cell: f32,
    gap: f32,
    label_w: f32,
    grid_w: f32,
    block_w: f32,
    grid_h: f32,
    hours_h: f32,
    legend_h: f32,
    total_h: f32,
}

fn heatmap_layout(width: f32) -> HeatmapLayout {
    let width = width.max(0.0);
    let gap_ratio = HEAT_REF_GAP / HEAT_REF_CELL;
    let denom = 24.0 + 23.0 * gap_ratio;
    let cell = ((width - HEAT_LABEL_W) / denom).clamp(HEAT_CELL_MIN, HEAT_CELL_MAX);
    let gap = (cell * gap_ratio).clamp(2.0, 3.0);
    let grid_w = 24.0 * cell + 23.0 * gap;
    let grid_h = 7.0 * (cell + gap) - gap;
    HeatmapLayout {
        cell,
        gap,
        label_w: HEAT_LABEL_W,
        grid_w,
        block_w: grid_w,
        grid_h,
        hours_h: HEAT_HOURS_H,
        legend_h: HEAT_LEGEND_H,
        total_h: grid_h + HEAT_HOURS_H + HEAT_LEGEND_H,
    }
}

pub(super) fn tokens_card_min_h() -> f32 {
    16.0 + 8.0 + PLOT_H + DATES_H
}

pub(super) fn heatmap_card_min_h(width: f32) -> f32 {
    16.0 + 8.0 + heatmap_layout(width).total_h
}

/// Output bars use ~60% brightness of the same agent colour so input and output stay distinct.
pub(super) fn dim_output_color(c: Color32) -> Color32 {
    let dim = |ch: u8| (ch as f32 * 0.6).round() as u8;
    Color32::from_rgb(dim(c.r()), dim(c.g()), dim(c.b()))
}

struct DaySlot {
    day: String,
    input: u64,
    output: u64,
    /// Ordered by the AGENTS table, filtered by `snap.filter` when set.
    by_agent: Vec<(String, u64, u64)>,
}

/// One slot per entry of `ordered`; days without data are zeros.
fn day_slots(ordered: &[String], snap: &StatsSnapshot) -> Vec<DaySlot> {
    let map: std::collections::HashMap<&str, &DayBucket> =
        snap.days.iter().map(|d| (d.day.as_str(), d)).collect();
    ordered
        .iter()
        .map(|d| match map.get(d.as_str()) {
            Some(b) => {
                let mut by_agent: Vec<(String, u64, u64)> = Vec::new();
                for a in &snap.agents {
                    let canon = super::canonical_tool(&a.name).name;
                    if let Some((_, inp, out)) = b
                        .by_agent
                        .iter()
                        .find(|(n, _, _)| super::canonical_tool(n).name == canon)
                    {
                        if (*inp > 0 || *out > 0)
                            && AgentFilter::allows(snap.filter.as_ref(), super::Source::Ankar, canon)
                        {
                            by_agent.push((canon.to_string(), *inp, *out));
                        }
                    }
                }
                for (n, inp, out) in &b.by_agent {
                    let canon = super::canonical_tool(n).name;
                    if (*inp > 0 || *out > 0)
                        && !by_agent.iter().any(|(have, _, _)| have == canon)
                        && AgentFilter::allows(snap.filter.as_ref(), super::Source::Ankar, canon)
                    {
                        by_agent.push((canon.to_string(), *inp, *out));
                    }
                }
                DaySlot {
                    day: d.clone(),
                    input: b.input,
                    output: b.output,
                    by_agent,
                }
            }
            None => DaySlot {
                day: d.clone(),
                input: 0,
                output: 0,
                by_agent: Vec::new(),
            },
        })
        .collect()
}

/// Slot under `x` when `n` equal slots span `[left, left + width)`.
fn slot_at(x: f32, left: f32, width: f32, n: usize) -> Option<usize> {
    if n == 0 || width <= 0.0 || x < left || x >= left + width {
        return None;
    }
    Some((((x - left) / width * n as f32) as usize).min(n - 1))
}

/// Heatmap step 0..=4: 0 only for no events; otherwise four equal buckets of `max`.
fn heat_level(n: u32, max: u32) -> u8 {
    if n == 0 || max == 0 {
        return 0;
    }
    1 + ((n as u64 * 4 - 1) / max as u64).min(3) as u8
}

const HEAT_LO: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
const HEAT_HI: Color32 = Color32::from_rgb(0xED, 0xED, 0xED);

fn lerp_channel(a: u8, b: u8, t: f32) -> u8 {
    ((a as f32) + (b as f32 - a as f32) * t).round() as u8
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    Color32::from_rgb(
        lerp_channel(a.r(), b.r(), t),
        lerp_channel(a.g(), b.g(), t),
        lerp_channel(a.b(), b.b(), t),
    )
}

fn heat_color(level: u8) -> Color32 {
    if level == 0 {
        return HEAT_LO;
    }
    let t = (level as f32 / 4.0).clamp(0.0, 1.0);
    lerp_color(HEAT_LO, HEAT_HI, t)
}

/// Busiest `(weekday Mon=0, hour, events)`; the first one wins a tie.
pub(super) fn peak_activity(a: &[[u32; 24]; 7]) -> (usize, usize, u32) {
    let mut best = (0usize, 0usize, 0u32);
    for (wd, row) in a.iter().enumerate() {
        for (h, &n) in row.iter().enumerate() {
            if n > best.2 {
                best = (wd, h, n);
            }
        }
    }
    best
}

/// Cell `(weekday, hour)` under `(x, y)` relative to the first cell's top-left corner.
fn heat_cell_at(x: f32, y: f32, cell_w: f32, cell_h: f32, gap: f32) -> Option<(usize, usize)> {
    if x < 0.0 || y < 0.0 {
        return None;
    }
    let (px, py) = (cell_w + gap, cell_h + gap);
    let (h, wd) = ((x / px) as usize, (y / py) as usize);
    let inside = x - h as f32 * px < cell_w && y - wd as f32 * py < cell_h;
    (inside && h < 24 && wd < 7).then_some((wd, h))
}

fn section_title(ui: &mut Ui, title: &str, right: &str, width: f32) {
    super::panel::title_row(ui, width, title, right);
    ui.add_space(8.0);
}

pub(super) fn draw_tokens_by_day(
    ui: &mut Ui,
    snap: &StatsSnapshot,
    width: f32,
    lang: Language,
    first_load: bool,
) {
    if first_load || !super::tokens_known(snap) {
        section_title(ui, i18n::t(lang, Key::StatsTokensByDay), "", width);
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(width, PLOT_H + DATES_H),
            Sense::hover(),
        );
        let msg = if first_load {
            i18n::t(lang, Key::StatsLoading)
        } else {
            i18n::t(lang, Key::StatsTokensUnavailable)
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            msg,
            FontId::proportional(11.0),
            MUTED,
        );
        return;
    }
    let days_with = snap.days.iter().filter(|d| d.input + d.output > 0).count();
    let ordered: Vec<String> = match snap.range.days() {
        Some(d) => ordered_range_days(d as usize),
        None => snap.days.iter().map(|d| d.day.clone()).collect(),
    };
    let avg = (snap.tokens.input + snap.tokens.output)
        .checked_div(days_with as u64)
        .unwrap_or(0);
    let right = i18n::fill_many(
        lang,
        Key::StatsTokensDaySummary,
        &[
            ("{active}", &days_with.to_string()),
            ("{total}", &ordered.len().max(days_with).to_string()),
            ("{avg}", &format_tokens(avg)),
        ],
    );
    section_title(ui, i18n::t(lang, Key::StatsTokensByDay), &right, width);

    let slots = day_slots(&ordered, snap);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(width, PLOT_H + DATES_H),
        Sense::hover(),
    );
    let plot = Rect::from_min_size(
        pos2(rect.left() + LABEL_W, rect.top()),
        Vec2::new((rect.width() - LABEL_W).max(1.0), PLOT_H),
    );
    let zero_y = plot.top() + PLOT_H * ZERO_FRAC;
    let max_in = slots.iter().map(|s| s.input).max().unwrap_or(0);
    let max_out = slots.iter().map(|s| s.output).max().unwrap_or(0);
    let n = slots.len();
    let hovered = resp
        .hover_pos()
        .and_then(|p| slot_at(p.x, plot.left(), plot.width(), n));

    let in_lbl = i18n::t(lang, Key::StatsColInput);
    let out_lbl = i18n::t(lang, Key::StatsColOutput);
    let painter = ui.painter();
    painter.hline(plot.x_range(), zero_y, Stroke::new(1.0, CARD_BORDER));
    let small = FontId::proportional(10.0);
    painter.text(rect.left_top(), Align2::LEFT_TOP, format_tokens(max_in), small.clone(), MUTED);
    painter.text(
        rect.left_top() + Vec2::new(0.0, 12.0),
        Align2::LEFT_TOP,
        in_lbl,
        FontId::proportional(9.0),
        MUTED,
    );
    let bottom = plot.bottom();
    painter.text(
        pos2(rect.left(), bottom - 11.0),
        Align2::LEFT_BOTTOM,
        format_tokens(max_out),
        small.clone(),
        MUTED,
    );
    painter.text(
        pos2(rect.left(), bottom),
        Align2::LEFT_BOTTOM,
        out_lbl,
        FontId::proportional(9.0),
        BAR_OUT,
    );

    let pitch = plot.width() / n.max(1) as f32;
    let bar_w = (pitch - if pitch > 4.0 { 2.0 } else { 1.0 }).max(1.0);
    let (up_h, down_h) = (zero_y - plot.top() - 2.0, bottom - zero_y - 2.0);
    for (i, slot) in slots.iter().enumerate() {
        let x = plot.left() + i as f32 * pitch;
        if hovered == Some(i) {
            let col = Rect::from_min_max(pos2(x, plot.top()), pos2(x + pitch, bottom));
            painter.rect_filled(col, CornerRadius::ZERO, Color32::from_white_alpha(8));
        }
        let up = if max_in > 0 && slot.input > 0 {
            (slot.input as f32 / max_in as f32 * up_h).max(1.0)
        } else {
            0.0
        };
        let down = if max_out > 0 && slot.output > 0 {
            (slot.output as f32 / max_out as f32 * down_h).max(1.0)
        } else {
            0.0
        };
        if slot.by_agent.is_empty() {
            if up > 0.0 {
                painter.rect_filled(
                    Rect::from_min_max(pos2(x, zero_y - up), pos2(x + bar_w, zero_y)),
                    CornerRadius::ZERO,
                    BAR_IN,
                );
            }
            if down > 0.0 {
                painter.rect_filled(
                    Rect::from_min_max(pos2(x, zero_y), pos2(x + bar_w, zero_y + down)),
                    CornerRadius::ZERO,
                    BAR_OUT,
                );
            }
        } else {
            let in_sum: u64 = slot.by_agent.iter().map(|a| a.1).sum();
            let out_sum: u64 = slot.by_agent.iter().map(|a| a.2).sum();
            if up > 0.0 && in_sum > 0 {
                let mut cur_y = zero_y;
                let top_y = zero_y - up;
                let last_idx = slot.by_agent.iter().rposition(|a| a.1 > 0);
                for (idx, (agent, inp, _)) in slot.by_agent.iter().enumerate() {
                    if *inp == 0 {
                        continue;
                    }
                    let next_y = if Some(idx) == last_idx {
                        top_y
                    } else {
                        (cur_y - (*inp as f32 / in_sum as f32 * up)).max(top_y)
                    };
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x, next_y), pos2(x + bar_w, cur_y)),
                        CornerRadius::ZERO,
                        agent_bar_color(agent),
                    );
                    cur_y = next_y;
                }
            }
            if down > 0.0 && out_sum > 0 {
                let mut cur_y = zero_y;
                let bot_y = zero_y + down;
                let last_idx = slot.by_agent.iter().rposition(|a| a.2 > 0);
                for (idx, (agent, _, out)) in slot.by_agent.iter().enumerate() {
                    if *out == 0 {
                        continue;
                    }
                    let next_y = if Some(idx) == last_idx {
                        bot_y
                    } else {
                        (cur_y + (*out as f32 / out_sum as f32 * down)).min(bot_y)
                    };
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x, cur_y), pos2(x + bar_w, next_y)),
                        CornerRadius::ZERO,
                        dim_output_color(agent_bar_color(agent)),
                    );
                    cur_y = next_y;
                }
            }
        }
    }

    // Dates: first, middle, today.
    let y = bottom + 4.0;
    let date_font = FontId::proportional(10.0);
    if let Some(first) = slots.first() {
        painter.text(pos2(plot.left(), y), Align2::LEFT_TOP, super::panel::short_day(&first.day), date_font.clone(), MUTED);
    }
    if n > 2 {
        painter.text(pos2(plot.center().x, y), Align2::CENTER_TOP, super::panel::short_day(&slots[n / 2].day), date_font.clone(), MUTED);
    }
    if let Some(last) = slots.last().filter(|_| n > 1) {
        let label = if last.day == super::panel::today_str() {
            i18n::t(lang, Key::Today).into()
        } else {
            super::panel::short_day(&last.day)
        };
        painter.text(pos2(plot.right(), y), Align2::RIGHT_TOP, label, date_font, MUTED);
    }

    if let Some(slot) = hovered.and_then(|i| slots.get(i)) {
        let mut tip = format!(
            "{}\n{in_lbl} {}\n{out_lbl} {}",
            super::panel::short_day(&slot.day),
            format_tokens(slot.input),
            format_tokens(slot.output),
        );
        for (agent, inp, out) in &slot.by_agent {
            tip.push_str(&format!("\n{agent}: {} / {}", format_tokens(*inp), format_tokens(*out)));
        }
        resp.on_hover_text_at_pointer(tip);
    }
}

pub(super) fn draw_heatmap(
    ui: &mut Ui,
    snap: &StatsSnapshot,
    width: f32,
    lang: Language,
    first_load: bool,
) {
    let layout = heatmap_layout(width);
    if first_load {
        section_title(
            ui,
            i18n::t(lang, Key::StatsWhenTheyWork),
            "",
            width,
        );
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, layout.total_h), Sense::hover());
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            i18n::t(lang, Key::StatsLoading),
            FontId::proportional(11.0),
            MUTED,
        );
        return;
    }
    let (best_wd, best_h, best_n) = peak_activity(&snap.activity);
    let right = if best_n > 0 {
        i18n::fill_many(
            lang,
            Key::StatsMostActive,
            &[
                ("{day}", i18n::weekday_short(lang, best_wd)),
                ("{hour}", &format!("{best_h:02}")),
            ],
        )
    } else {
        String::new()
    };
    section_title(ui, i18n::t(lang, Key::StatsWhenTheyWork), &right, width);

    let lay = heatmap_layout(width);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, lay.total_h), Sense::hover());
    let content_w = lay.label_w + lay.grid_w;
    let block_left = rect.left() + (width - content_w) * 0.5;
    let origin = pos2(block_left + lay.label_w, rect.top());
    let grid_right = origin.x + lay.grid_w;
    let max = snap.activity.iter().flat_map(|r| r.iter()).copied().max().unwrap_or(0);
    let hovered = resp
        .hover_pos()
        .and_then(|p| heat_cell_at(p.x - origin.x, p.y - origin.y, lay.cell, lay.cell, lay.gap));

    let dot_r = lay.cell * 0.38;
    let painter = ui.painter();
    for (wd, row) in snap.activity.iter().enumerate() {
        let y = origin.y + wd as f32 * (lay.cell + lay.gap);
        let initial = i18n::weekday_short(lang, wd).chars().next().unwrap_or('?');
        painter.text(
            pos2(block_left, y + lay.cell * 0.5),
            Align2::LEFT_CENTER,
            initial.to_string(),
            FontId::proportional(HEAT_DAY_FONT),
            MUTED,
        );
        for (h, &n) in row.iter().enumerate() {
            let x = origin.x + h as f32 * (lay.cell + lay.gap);
            let center = pos2(x + lay.cell * 0.5, y + lay.cell * 0.5);
            let level = heat_level(n, max);
            painter.circle_filled(center, dot_r, heat_color(level));
            if hovered == Some((wd, h)) {
                painter.circle_stroke(center, dot_r, Stroke::new(1.0, MUTED));
            }
        }
    }
    for h in [0usize, 6, 12, 18] {
        painter.text(
            pos2(
                origin.x + h as f32 * (lay.cell + lay.gap),
                origin.y + lay.grid_h + 2.0,
            ),
            Align2::LEFT_TOP,
            h.to_string(),
            FontId::proportional(HEAT_HOUR_FONT),
            MUTED,
        );
    }

    // Legend: less ■■■■■ more (under grid, grid-right aligned)
    let ly = origin.y + lay.grid_h + lay.hours_h + lay.legend_h * 0.5;
    let font = FontId::proportional(HEAT_LEGEND_FONT);
    let more = i18n::t(lang, Key::StatsMore);
    let half_sq = HEAT_LEGEND_SQ * 0.5;
    let mut x = painter
        .text(pos2(grid_right, ly), Align2::RIGHT_CENTER, more, font.clone(), MUTED)
        .left()
        - lay.gap;
    let leg_r = HEAT_LEGEND_SQ * 0.38;
    for level in (0..5u8).rev() {
        painter.circle_filled(pos2(x - half_sq, ly), leg_r, heat_color(level));
        x -= HEAT_LEGEND_STEP;
    }
    painter.text(
        pos2(x - lay.gap, ly),
        Align2::RIGHT_CENTER,
        i18n::t(lang, Key::StatsLess),
        font,
        MUTED,
    );

    if let Some((wd, h)) = hovered {
        resp.on_hover_text_at_pointer(format!(
            "{} {h:02}:00 · {} events",
            i18n::weekday_short(lang, wd),
            snap.activity[wd][h]
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heatmap_cell_size_scales_with_width_and_clamps() {
        assert_eq!(heatmap_layout(80.0).cell, HEAT_CELL_MIN);
        assert_eq!(heatmap_layout(2_000.0).cell, HEAT_CELL_MAX);
        let mid = heatmap_layout(400.0).cell;
        assert!((mid - 13.8).abs() < 0.5, "mid width cell was {mid}");
        let layout = heatmap_layout(400.0);
        assert!((layout.gap - 2.0).abs() <= 3.0);
        assert!(layout.gap >= 2.0 && layout.gap <= 3.0);
    }

    #[test]
    fn heatmap_block_width_matches_grid_width() {
        let lay = heatmap_layout(520.0);
        let grid_w = 24.0 * lay.cell + 23.0 * lay.gap;
        assert!((lay.block_w - grid_w).abs() < 0.01);
        assert!((lay.grid_w - grid_w).abs() < 0.01);
    }

    #[test]
    fn heat_level_buckets() {
        assert_eq!(heat_level(0, 100), 0);
        assert_eq!(heat_level(5, 0), 0);
        assert_eq!(heat_level(1, 100), 1);
        assert_eq!(heat_level(25, 100), 1);
        assert_eq!(heat_level(26, 100), 2);
        assert_eq!(heat_level(51, 100), 3);
        assert_eq!(heat_level(76, 100), 4);
        assert_eq!(heat_level(100, 100), 4);
    }

    #[test]
    fn peak_activity_finds_the_busiest_cell_first_wins_ties() {
        let mut a = [[0u32; 24]; 7];
        assert_eq!(peak_activity(&a).2, 0);
        a[5][18] = 9;
        a[1][3] = 9;
        a[2][2] = 4;
        assert_eq!(peak_activity(&a), (1, 3, 9));
    }

    #[test]
    fn slots_and_cells_map_pointers() {
        assert_eq!(slot_at(0.0, 0.0, 100.0, 10), Some(0));
        assert_eq!(slot_at(99.9, 0.0, 100.0, 10), Some(9));
        assert_eq!(slot_at(100.0, 0.0, 100.0, 10), None);
        assert_eq!(heat_cell_at(0.0, 0.0, 10.0, 12.0, 2.0), Some((0, 0)));
        assert_eq!(heat_cell_at(11.0, 0.0, 10.0, 12.0, 2.0), None);
        assert_eq!(heat_cell_at(12.0 * 18.0 + 1.0, 14.0 * 5.0 + 1.0, 10.0, 12.0, 2.0), Some((5, 18)));
    }

    #[test]
    fn day_slots_fill_missing_days_with_zeros() {
        let snap = StatsSnapshot {
            days: vec![DayBucket {
                day: "2025-01-02".into(),
                input: 7,
                output: 3,
                by_agent: vec![("Antigravity".into(), 7, 3)],
                ..DayBucket::default()
            }],
            ..StatsSnapshot::default()
        };
        let ordered = vec!["2025-01-01".to_string(), "2025-01-02".to_string()];
        let slots = day_slots(&ordered, &snap);
        assert_eq!(slots.len(), 2);
        assert_eq!((slots[0].day.as_str(), slots[0].input, slots[0].output), ("2025-01-01", 0, 0));
        assert!(slots[0].by_agent.is_empty());
        assert_eq!((slots[1].day.as_str(), slots[1].input, slots[1].output), ("2025-01-02", 7, 3));
        assert_eq!(slots[1].by_agent, vec![("Antigravity".into(), 7, 3)]);
    }

    #[test]
    fn dim_output_color_scales_to_sixty_percent() {
        let c = Color32::from_rgb(0x30, 0x80, 0xF0);
        let d = dim_output_color(c);
        assert_eq!(d, Color32::from_rgb(29, 77, 144));
    }
}
