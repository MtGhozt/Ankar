//! 5×7 dot-matrix text, drawn as filled circles. No font file and no texture.
//!
//! Use this only where the text is at least 16 px tall (`measure(text, dot_px).y >= 16.0`).
//! Below that, paint an uppercase label with the UI font. One line: anything outside the
//! table (including lowercase) is a blank cell the same width as a space.
//!
use crate::ui_theme::motion;
use egui::{Color32, Painter, Pos2, Rect, Vec2};

const COLS: usize = 5;
const ROWS: usize = 7;
/// Columns a glyph occupies, including the blank column before the next glyph.
const ADVANCE: usize = COLS + 1;
/// Lit-dot diameter as a fraction of the cell pitch.
const DOT_SCALE: f32 = 0.8;

// A–Z, 0–9, then `: . , - / % + ! ?`. Bit 4 is the left column. Space is blank.
const GLYPHS: [[u8; ROWS]; 45] = [
    [
        0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
    ], // A
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
    ], // B
    [
        0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
    ], // C
    [
        0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
    ], // D
    [
        0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
    ], // E
    [
        0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
    ], // F
    [
        0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
    ], // G
    [
        0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
    ], // H
    [
        0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
    ], // I
    [
        0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
    ], // J
    [
        0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
    ], // K
    [
        0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
    ], // L
    [
        0b10001, 0b11011, 0b10101, 0b10001, 0b10001, 0b10001, 0b10001,
    ], // M
    [
        0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
    ], // N
    [
        0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
    ], // O
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
    ], // P
    [
        0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
    ], // Q
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
    ], // R
    [
        0b01110, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b01110,
    ], // S
    [
        0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
    ], // T
    [
        0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
    ], // U
    [
        0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b01010, 0b00100,
    ], // V
    [
        0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010,
    ], // W
    [
        0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
    ], // X
    [
        0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
    ], // Y
    [
        0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
    ], // Z
    [
        0b01110, 0b10011, 0b10101, 0b10101, 0b10101, 0b11001, 0b01110,
    ], // 0
    [
        0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
    ], // 1
    [
        0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
    ], // 2
    [
        0b01110, 0b00001, 0b00001, 0b00110, 0b00001, 0b00001, 0b01110,
    ], // 3
    [
        0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
    ], // 4
    [
        0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b00001, 0b11110,
    ], // 5
    [
        0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
    ], // 6
    [
        0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
    ], // 7
    [
        0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
    ], // 8
    [
        0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110,
    ], // 9
    [
        0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000,
    ], // :
    [
        0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100,
    ], // .
    [
        0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000,
    ], // ,
    [
        0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
    ], // -
    [
        0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
    ], // /
    [
        0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011,
    ], // %
    [
        0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000,
    ], // +
    [
        0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100,
    ], // !
    [
        0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100,
    ], // ?
];

const _: () = assert!(GLYPHS.len() == 26 + 10 + 9);

/// Seven rows, low 5 bits each. Blank when `ch` is not in the table.
pub fn glyph(ch: char) -> [u8; ROWS] {
    match glyph_index(ch) {
        Some(i) => GLYPHS[i],
        None => [0; ROWS],
    }
}

fn glyph_index(ch: char) -> Option<usize> {
    let i = match ch {
        'A'..='Z' => ch as usize - 'A' as usize,
        '0'..='9' => 26 + (ch as usize - '0' as usize),
        ':' => 36,
        '.' => 37,
        ',' => 38,
        '-' => 39,
        '/' => 40,
        '%' => 41,
        '+' => 42,
        '!' => 43,
        '?' => 44,
        _ => return None,
    };
    Some(i)
}

/// Cell box for one line. Width is `n * 6 * pitch - pitch` (no trailing gap). Empty text,
/// or a pitch that is not positive, is zero.
pub fn measure(text: &str, dot_px: f32) -> Vec2 {
    let n = text.chars().count();
    if n == 0 || dot_px <= 0.0 {
        return Vec2::ZERO;
    }
    let n = n as f32;
    Vec2::new((n * ADVANCE as f32 - 1.0) * dot_px, ROWS as f32 * dot_px)
}

/// Draws `text` with its top-left at `pos`. Returns the same box as [`measure`].
pub fn paint(painter: &Painter, pos: Pos2, text: &str, dot_px: f32, color: Color32) -> Rect {
    let size = measure(text, dot_px);
    let rect = Rect::from_min_size(pos, size);
    if size.x <= 0.0 {
        return rect;
    }
    let ppp = painter.pixels_per_point();
    let radius = snap(dot_px * (DOT_SCALE * 0.5), ppp);
    for_each_dot(pos, text, dot_px, ppp, |center| {
        painter.circle_filled(center, radius, color);
    });
    rect
}

// Column order keeps both words sorted left-to-right, then top-to-bottom.
fn for_each_dot(pos: Pos2, text: &str, dot_px: f32, ppp: f32, mut emit: impl FnMut(Pos2)) {
    for (i, ch) in text.chars().enumerate() {
        let origin_x = pos.x + i as f32 * ADVANCE as f32 * dot_px;
        let rows = glyph(ch);
        for col in 0..COLS {
            for (row, bits) in rows.into_iter().enumerate() {
                if bits & (1 << (COLS - 1 - col)) == 0 {
                    continue;
                }
                emit(Pos2::new(
                    snap(origin_x + (col as f32 + 0.5) * dot_px, ppp),
                    snap(pos.y + (row as f32 + 0.5) * dot_px, ppp),
                ));
            }
        }
    }
}

fn glyph_dots(pos: Pos2, text: &str, dot_px: f32, ppp: f32) -> Vec<Pos2> {
    let mut dots = Vec::new();
    for_each_dot(pos, text, dot_px, ppp, |p| dots.push(p));
    dots
}

fn morph_dots(from: &[Pos2], to: &[Pos2], t: f32, reduced: bool, mut draw: impl FnMut(Pos2, f32)) {
    let t = if reduced { 1.0 } else { motion::ease_in_out_cubic(t) };
    if t == 0.0 || t == 1.0 {
        for &p in if t == 0.0 { from } else { to } {
            draw(p, 1.0);
        }
        return;
    }
    // Run the same split backwards for a merge. Each small-word dot takes
    // the middle of its share of the larger word, preserving horizontal order.
    let (small, large, progress) = if from.len() <= to.len() {
        (from, to, t)
    } else {
        (to, from, 1.0 - t)
    };
    let mut pairs = small
        .iter()
        .enumerate()
        .map(|(i, &p)| ((2 * i + 1) * large.len() / (2 * small.len()), p))
        .peekable();
    for (j, &end) in large.iter().enumerate() {
        if let Some((_, start)) = pairs.next_if(|&(index, _)| index == j) {
            draw(start.lerp(end, progress), 1.0);
        } else {
            let start = small
                .iter()
                .copied()
                .min_by(|a, b| a.distance_sq(end).total_cmp(&b.distance_sq(end)))
                .unwrap_or(end);
            draw(start.lerp(end, progress), progress);
        }
    }
}

/// Points a running morph (`from` -> `to` at linear `t`) at `target`. Going back to `from`
/// mid-flight reverses in place, so the dots turn around instead of jumping.
pub fn retarget<T: PartialEq + Copy>(from: T, to: T, t: f32, target: T) -> (T, T, f32) {
    if target == to {
        (from, to, t)
    } else if target == from && t < 1.0 {
        (to, from, 1.0 - t)
    } else {
        (to, target, 0.0)
    }
}

/// Separate origins let right-aligned labels travel between their actual snapped grids.
pub fn paint_morph(
    painter: &Painter,
    (old_pos, from): (Pos2, &str),
    (new_pos, to): (Pos2, &str),
    dot_px: f32,
    color: Color32,
    t: f32,
) {
    if dot_px <= 0.0 {
        return;
    }
    let ppp = painter.pixels_per_point();
    let radius = snap(dot_px * (DOT_SCALE * 0.5), ppp);
    morph_dots(
        &glyph_dots(old_pos, from, dot_px, ppp),
        &glyph_dots(new_pos, to, dot_px, ppp),
        t,
        motion::reduced_motion(),
        |center, scale| {
            painter.circle_filled(center, radius * scale, color);
        },
    );
}

fn snap(v: f32, pixels_per_point: f32) -> f32 {
    (v * pixels_per_point).round() / pixels_per_point
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789:.,-/%+!? ";

    #[test]
    fn listed_glyphs_are_five_by_seven() {
        let mut seen = Vec::new();
        for ch in LISTED.chars() {
            let rows = glyph(ch);
            assert_eq!(rows.len(), ROWS, "{ch}");
            let mut lit = false;
            for row in rows {
                assert!(row <= 0b1_1111, "{ch} row {row:#b} is wider than 5 bits");
                lit |= row != 0;
            }
            if ch == ' ' {
                assert!(!lit);
            } else {
                assert!(lit, "{ch} is empty");
                assert!(!seen.contains(&rows), "{ch} repeats another glyph");
                seen.push(rows);
            }
        }
        assert_eq!(seen.len(), GLYPHS.len());
    }

    #[test]
    fn measure_width_is_advance_minus_gap() {
        let pitch = 3.0;
        assert_eq!(measure("", pitch), Vec2::ZERO);
        assert_eq!(measure("A", 0.0), Vec2::ZERO);
        assert_eq!(measure("A", -2.0), Vec2::ZERO);
        for n in 1..6 {
            let text = "M".repeat(n);
            let size = measure(&text, pitch);
            assert_eq!(size.x, (n * 6 - 1) as f32 * pitch);
            assert_eq!(size.y, 7.0 * pitch);
        }
    }

    #[test]
    fn unknown_char_matches_space() {
        assert_eq!(glyph('a'), glyph(' '));
        assert_eq!(glyph('@'), glyph(' '));
        assert_eq!(glyph('é'), glyph(' '));
        assert_eq!(glyph('\n'), glyph(' '));
        assert_eq!(measure("A@B", 2.0), measure("A B", 2.0));
    }

    #[test]
    fn paint_returns_measure_rect() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 80.0))),
            ..Default::default()
        };
        let mut blank = ctx.run_ui(raw.clone(), |ui| {
            let painter = ui.painter().clone();
            let rect = paint(&painter, Pos2::new(4.0, 4.0), " ", 3.0, Color32::WHITE);
            assert_eq!(rect.size(), measure(" ", 3.0));
            let layer = painter.layer_id();
            let empty = painter
                .ctx()
                .graphics(|g| g.get(layer).is_none_or(|list| list.is_empty()));
            assert!(empty);
        });
        blank.textures_delta.clear();

        let mut lit = ctx.run_ui(raw, |ui| {
            let painter = ui.painter().clone();
            let pos = Pos2::new(4.0, 4.0);
            let rect = paint(&painter, pos, "A", 3.0, Color32::WHITE);
            assert_eq!(rect, Rect::from_min_size(pos, measure("A", 3.0)));
            let layer = painter.layer_id();
            let drew = painter
                .ctx()
                .graphics(|g| g.get(layer).is_some_and(|list| !list.is_empty()));
            assert!(drew);
        });
        lit.textures_delta.clear();
    }

    fn frame(from: &[Pos2], to: &[Pos2], t: f32, reduced: bool) -> Vec<(Pos2, f32)> {
        let mut dots = Vec::new();
        morph_dots(from, to, t, reduced, |p, r| dots.push((p, r)));
        dots
    }

    #[test]
    fn ordered_pairs_glide_and_extras_split_or_merge_at_the_nearest_dot() {
        let a = [Pos2::ZERO, Pos2::new(24.0, 0.0)];
        let b = [
            Pos2::new(8.0, 8.0),
            Pos2::new(16.0, 8.0),
            Pos2::new(32.0, 8.0),
        ];
        // At half time ease-in-out cubic has covered half of each trip.
        assert_eq!(
            frame(&a, &b, 0.5, false),
            [
                (Pos2::new(4.0, 4.0), 1.0),
                (Pos2::new(20.0, 4.0), 0.5),
                (Pos2::new(28.0, 4.0), 1.0),
            ]
        );
        assert_eq!(frame(&b, &a, 0.5, false)[1], (Pos2::new(20.0, 4.0), 0.5));
        assert_eq!(frame(&[], &a, 0.5, false)[0], (Pos2::ZERO, 0.5));
    }

    #[test]
    fn rapid_toggle_mid_morph_reverses_without_moving_a_dot() {
        let (s, f) = ("SESIONES", "ARCHIVOS");
        assert_eq!(retarget(s, f, 0.3, f), (s, f, 0.3));
        assert_eq!(retarget(s, f, 0.3, s), (f, s, 0.7));
        assert_eq!(retarget(s, f, 1.0, s), (f, s, 0.0));
        assert_eq!(retarget(s, f, 0.3, "X"), (f, "X", 0.0));
        let a = glyph_dots(Pos2::ZERO, "SESIONES", 3.0, 1.0);
        let b = glyph_dots(Pos2::ZERO, "FILES", 3.0, 1.0);
        for t in [0.1, 0.3, 0.5, 0.8] {
            let (_, _, back) = retarget(0, 1, t, 0);
            let before = frame(&a, &b, t, false);
            let after = frame(&b, &a, back, false);
            assert_eq!(before.len(), after.len());
            for ((p, r), (q, s)) in before.iter().zip(&after) {
                assert!(p.distance(*q) < 1e-3 && (r - s).abs() < 1e-4, "t={t}: {p:?} vs {q:?}");
            }
        }
    }

    #[test]
    fn reduced_motion_snaps_to_the_complete_target() {
        let a = glyph_dots(Pos2::ZERO, "SESIONES", 3.0, 1.0);
        let b = glyph_dots(Pos2::ZERO, "ARCHIVOS", 3.0, 1.0);
        let expected: Vec<_> = b.iter().map(|&p| (p, 1.0)).collect();
        assert_eq!(frame(&a, &b, 0.0, true), expected);
        assert_eq!(frame(&a, &b, 0.5, true), expected);
    }

    #[test]
    fn paint_morph_starts_on_the_old_word_and_lands_on_the_new_one() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 80.0))),
            ..Default::default()
        };
        let pos = Pos2::new(4.0, 4.0);
        fn circle_centers(shape: &egui::Shape, out: &mut Vec<Pos2>) {
            match shape {
                egui::Shape::Circle(c) => out.push(c.center),
                egui::Shape::Vec(children) => children.iter().for_each(|s| circle_centers(s, out)),
                _ => {}
            }
        }
        let drawn = |from: &str, to: &str, t: f32, ctx: &egui::Context, raw: &egui::RawInput| {
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                let painter = ui.painter().clone();
                paint_morph(&painter, (pos, from), (pos, to), 3.0, Color32::WHITE, t);
            });
            out.textures_delta.clear();
            let mut centers = Vec::new();
            for clipped in &out.shapes {
                circle_centers(&clipped.shape, &mut centers);
            }
            centers
        };
        let from = glyph_dots(pos, "SESSIONS", 3.0, 1.0);
        let to = glyph_dots(pos, "FILES", 3.0, 1.0);
        assert_eq!(drawn("SESSIONS", "FILES", 0.0, &ctx, &raw), from);
        let mid = drawn("SESSIONS", "FILES", 0.5, &ctx, &raw);
        assert_eq!(mid.len(), from.len());
        assert!(mid.iter().any(|p| !from.contains(p) && !to.contains(p)));
        assert_eq!(drawn("SESSIONS", "FILES", 1.0, &ctx, &raw), to);
    }
}
