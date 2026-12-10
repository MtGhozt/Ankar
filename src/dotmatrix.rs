//! 5×7 dot-matrix text, drawn as filled circles. No font file and no texture.
//!
//! Use this only where the text is at least 16 px tall (`measure(text, dot_px).y >= 16.0`).
//! Below that, paint an uppercase label with the UI font. One line: anything outside the
//! table (including lowercase) is a blank cell the same width as a space.
//!
use egui::{Color32, Painter, Pos2, Rect, Vec2};

const COLS: usize = 5;
const ROWS: usize = 7;
/// Columns a glyph occupies, including the blank column before the next glyph.
const ADVANCE: usize = COLS + 1;
/// Lit-dot diameter as a fraction of the cell pitch.
const DOT_SCALE: f32 = 0.8;

// A–Z, 0–9, then `: . , - / % + ! ?`. Bit 4 is the left column. Space is blank.
const GLYPHS: [[u8; ROWS]; 45] = [
    [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001], // A
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110], // B
    [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110], // C
    [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110], // D
    [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111], // E
    [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000], // F
    [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110], // G
    [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001], // H
    [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], // I
    [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100], // J
    [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001], // K
    [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111], // L
    [0b10001, 0b11011, 0b10101, 0b10001, 0b10001, 0b10001, 0b10001], // M
    [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001], // N
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110], // O
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000], // P
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101], // Q
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001], // R
    [0b01110, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b01110], // S
    [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100], // T
    [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110], // U
    [0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b01010, 0b00100], // V
    [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010], // W
    [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001], // X
    [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100], // Y
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111], // Z
    [0b01110, 0b10011, 0b10101, 0b10101, 0b10101, 0b11001, 0b01110], // 0
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], // 1
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111], // 2
    [0b01110, 0b00001, 0b00001, 0b00110, 0b00001, 0b00001, 0b01110], // 3
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010], // 4
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b00001, 0b11110], // 5
    [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110], // 6
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000], // 7
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110], // 8
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110], // 9
    [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000], // :
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100], // .
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000], // ,
    [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000], // -
    [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000], // /
    [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011], // %
    [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000], // +
    [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100], // !
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100], // ?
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
    for (i, ch) in text.chars().enumerate() {
        let origin_x = pos.x + i as f32 * ADVANCE as f32 * dot_px;
        for (row, bits) in glyph(ch).into_iter().enumerate() {
            for col in 0..COLS {
                if bits & (1 << (COLS - 1 - col)) == 0 {
                    continue;
                }
                let center = Pos2::new(
                    snap(origin_x + (col as f32 + 0.5) * dot_px, ppp),
                    snap(pos.y + (row as f32 + 0.5) * dot_px, ppp),
                );
                painter.circle_filled(center, radius, color);
            }
        }
    }
    rect
}

/// Morph `from` into `to`: outgoing dots scatter and fade as a wave moves left → right; incoming
/// dots follow the same wave. `t` is 0..1 over the animation.
pub fn paint_morph(
    painter: &Painter,
    pos: Pos2,
    from: &str,
    to: &str,
    dot_px: f32,
    color: Color32,
    t: f32,
) -> Rect {
    let from_c: Vec<char> = from.chars().collect();
    let to_c: Vec<char> = to.chars().collect();
    let n = from_c.len().max(to_c.len());
    let size = measure(
        if from_c.len() >= to_c.len() { from } else { to },
        dot_px,
    );
    let rect = Rect::from_min_size(pos, size);
    if n == 0 || dot_px <= 0.0 {
        return rect;
    }
    let extent = (n * ADVANCE - 1).max(1) as f32;
    let wave = t.clamp(0.0, 1.0);
    let ppp = painter.pixels_per_point();
    let radius = snap(dot_px * (DOT_SCALE * 0.5), ppp);
    const WAVE: f32 = 0.2;

    for (i, ch) in from_c.iter().enumerate() {
        paint_morph_glyph(
            painter,
            pos,
            i,
            glyph(*ch),
            dot_px,
            radius,
            ppp,
            extent,
            wave,
            WAVE,
            false,
            color,
        );
    }
    for (i, ch) in to_c.iter().enumerate() {
        paint_morph_glyph(
            painter,
            pos,
            i,
            glyph(*ch),
            dot_px,
            radius,
            ppp,
            extent,
            wave,
            WAVE,
            true,
            color,
        );
    }
    rect
}

#[allow(clippy::too_many_arguments)]
fn paint_morph_glyph(
    painter: &Painter,
    pos: Pos2,
    glyph_i: usize,
    rows: [u8; ROWS],
    dot_px: f32,
    radius: f32,
    ppp: f32,
    extent: f32,
    wave: f32,
    wave_w: f32,
    incoming: bool,
    color: Color32,
) {
    let origin_x = pos.x + glyph_i as f32 * ADVANCE as f32 * dot_px;
    for (row, bits) in rows.into_iter().enumerate() {
        for col in 0..COLS {
            if bits & (1 << (COLS - 1 - col)) == 0 {
                continue;
            }
            let norm = (glyph_i as f32 * ADVANCE as f32 + col as f32) / extent;
            let edge = (wave - norm) / wave_w;
            let alpha = if incoming {
                edge.clamp(0.0, 1.0)
            } else {
                1.0 - edge.clamp(0.0, 1.0)
            };
            if alpha <= 0.001 {
                continue;
            }
            let mut center = Pos2::new(
                snap(origin_x + (col as f32 + 0.5) * dot_px, ppp),
                snap(pos.y + (row as f32 + 0.5) * dot_px, ppp),
            );
            if !incoming {
                let scatter = edge.clamp(0.0, 1.0) * dot_px * 0.65;
                center.x += scatter * 0.35;
                center.y -= scatter * 0.55;
            }
            painter.circle_filled(center, radius, color.gamma_multiply(alpha));
        }
    }
}

/// Draws a single 5×7 bitmap centered on `center` (same row bit order as [`glyph`]).
#[allow(dead_code)]
pub fn paint_bitmap(painter: &Painter, center: Pos2, rows: [u8; ROWS], dot_px: f32, color: Color32) -> Rect {
    paint_bitmap_cols(painter, center, &rows, COLS, dot_px, color)
}

/// Centered bitmap. `cols` is 1..=8; bit `cols - 1` is the left column.
#[allow(dead_code)]
pub fn paint_bitmap_cols(
    painter: &Painter,
    center: Pos2,
    rows: &[u8],
    cols: usize,
    dot_px: f32,
    color: Color32,
) -> Rect {
    let cols = cols.clamp(1, 8);
    if dot_px <= 0.0 || rows.is_empty() {
        return Rect::from_center_size(center, Vec2::ZERO);
    }
    let size = Vec2::new(cols as f32 * dot_px, rows.len() as f32 * dot_px);
    let pos = center - size * 0.5;
    let rect = Rect::from_min_size(pos, size);
    let ppp = painter.pixels_per_point();
    let radius = snap(dot_px * (DOT_SCALE * 0.5), ppp);
    for (row, bits) in rows.iter().copied().enumerate() {
        for col in 0..cols {
            if bits & (1 << (cols - 1 - col)) == 0 {
                continue;
            }
            let center = Pos2::new(
                snap(pos.x + (col as f32 + 0.5) * dot_px, ppp),
                snap(pos.y + (row as f32 + 0.5) * dot_px, ppp),
            );
            painter.circle_filled(center, radius, color);
        }
    }
    rect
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
}
