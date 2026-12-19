//! Box-drawing, block and braille glyphs painted as pixel-snapped geometry.

use egui::{Color32, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Weight {
    Light,
    Heavy,
}

impl Weight {
    /// Light strokes are ~1/8 of the cell in whole device pixels; heavy ones are
    /// clearly double. Returned in logical points.
    pub(super) fn px(self, cell_w: f32, cell_h: f32, ppp: f32) -> f32 {
        let ppp = ppp.max(f32::EPSILON);
        let light = (cell_w.min(cell_h) * ppp / 8.0).round().max(1.0);
        let device = match self {
            Self::Light => light,
            Self::Heavy => (light * 2.0).max(light + 1.0),
        };
        device / ppp
    }
}

#[derive(Clone, Copy)]
pub(super) struct Arms {
    pub(super) up: Option<Weight>,
    pub(super) down: Option<Weight>,
    pub(super) left: Option<Weight>,
    pub(super) right: Option<Weight>,
}

pub(super) fn arms(u: u8, d: u8, l: u8, r: u8) -> Option<Arms> {
    let w = |v| match v {
        1 => Some(Weight::Light),
        2 => Some(Weight::Heavy),
        _ => None,
    };
    Some(Arms { up: w(u), down: w(d), left: w(l), right: w(r) })
}

/// Arms of the U+2500–U+257F box glyphs that need no font glyph.
/// Weights: 0 = none, 1 = light, 2 = heavy (`─` vs `━`, `│` vs `┃`).
pub(super) fn box_arms(c: char) -> Option<Arms> {
    match c {
        '─' | '┄' | '┈' => arms(0, 0, 1, 1),
        '━' | '┅' | '┉' => arms(0, 0, 2, 2),
        '│' | '┆' | '┊' => arms(1, 1, 0, 0),
        '┃' | '┇' | '┋' => arms(2, 2, 0, 0),
        '┌' => arms(0, 1, 0, 1),
        '┍' => arms(0, 1, 0, 2),
        '┎' => arms(0, 2, 0, 1),
        '┏' => arms(0, 2, 0, 2),
        '┐' => arms(0, 1, 1, 0),
        '┑' => arms(0, 1, 2, 0),
        '┒' => arms(0, 2, 1, 0),
        '┓' => arms(0, 2, 2, 0),
        '└' => arms(1, 0, 0, 1),
        '┕' => arms(1, 0, 0, 2),
        '┖' => arms(2, 0, 0, 1),
        '┗' => arms(2, 0, 0, 2),
        '┘' => arms(1, 0, 1, 0),
        '┙' => arms(1, 0, 2, 0),
        '┚' => arms(2, 0, 1, 0),
        '┛' => arms(2, 0, 2, 0),
        '├' => arms(1, 1, 0, 1),
        '┝' => arms(1, 1, 0, 2),
        '┞' => arms(2, 1, 0, 1),
        '┟' => arms(1, 2, 0, 1),
        '┠' => arms(2, 2, 0, 1),
        '┡' => arms(2, 1, 0, 2),
        '┢' => arms(1, 2, 0, 2),
        '┣' => arms(2, 2, 0, 2),
        '┤' => arms(1, 1, 1, 0),
        '┥' => arms(1, 1, 2, 0),
        '┦' => arms(2, 1, 1, 0),
        '┧' => arms(1, 2, 1, 0),
        '┨' => arms(2, 2, 1, 0),
        '┩' => arms(2, 1, 2, 0),
        '┪' => arms(1, 2, 2, 0),
        '┫' => arms(2, 2, 2, 0),
        '┬' => arms(0, 1, 1, 1),
        '┭' => arms(0, 1, 2, 1),
        '┮' => arms(0, 1, 1, 2),
        '┯' => arms(0, 1, 2, 2),
        '┰' => arms(0, 2, 1, 1),
        '┱' => arms(0, 2, 2, 1),
        '┲' => arms(0, 2, 1, 2),
        '┳' => arms(0, 2, 2, 2),
        '┴' => arms(1, 0, 1, 1),
        '┵' => arms(1, 0, 2, 1),
        '┶' => arms(1, 0, 1, 2),
        '┷' => arms(1, 0, 2, 2),
        '┸' => arms(2, 0, 1, 1),
        '┹' => arms(2, 0, 2, 1),
        '┺' => arms(2, 0, 1, 2),
        '┻' => arms(2, 0, 2, 2),
        '┼' => arms(1, 1, 1, 1),
        '┽' => arms(1, 1, 2, 1),
        '┾' => arms(1, 1, 1, 2),
        '┿' => arms(1, 1, 2, 2),
        '╀' => arms(2, 1, 1, 1),
        '╁' => arms(1, 2, 1, 1),
        '╂' => arms(2, 2, 1, 1),
        '╃' => arms(2, 1, 2, 1),
        '╄' => arms(2, 1, 1, 2),
        '╅' => arms(1, 2, 2, 1),
        '╆' => arms(1, 2, 1, 2),
        '╇' => arms(2, 1, 2, 2),
        '╈' => arms(1, 2, 2, 2),
        '╉' => arms(2, 2, 2, 1),
        '╊' => arms(2, 2, 1, 2),
        '╋' => arms(2, 2, 2, 2),
        // Half arms (╴╵╶╷ light, ╸╹╺╻ heavy, ╼–╿ mixed).
        '╴' => arms(0, 0, 1, 0),
        '╵' => arms(1, 0, 0, 0),
        '╶' => arms(0, 0, 0, 1),
        '╷' => arms(0, 1, 0, 0),
        '╸' => arms(0, 0, 2, 0),
        '╹' => arms(2, 0, 0, 0),
        '╺' => arms(0, 0, 0, 2),
        '╻' => arms(0, 2, 0, 0),
        '╼' => arms(0, 0, 1, 2),
        '╽' => arms(1, 2, 0, 0),
        '╾' => arms(0, 0, 2, 1),
        '╿' => arms(2, 1, 0, 0),
        _ => None,
    }
}

pub(super) fn is_arc(c: char) -> bool {
    matches!(c, '╭'..='╰')
}

/// Glyphs painted as geometry; everything else in the box/block ranges keeps the font.
pub(super) fn is_box_geometry(c: char) -> bool {
    box_arms(c).is_some()
        || is_arc(c)
        || matches!(c, '\u{2580}'..='\u{259F}' | '\u{2800}'..='\u{28FF}')
}

/// Raised dots of a braille pattern (U+2800–U+28FF) as (column, row) in the 2x4 grid.
/// Bits 0-2 are the left column top to bottom, bits 3-5 the right one, bits 6 and 7 the
/// bottom row (left, right).
pub(super) fn braille_dots(c: char) -> Vec<(u8, u8)> {
    const DOTS: [(u8, u8); 8] = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3)];
    let bits = (c as u32).wrapping_sub(0x2800);
    if bits > 0xFF {
        return Vec::new();
    }
    DOTS.iter().enumerate().filter(|(i, _)| bits >> i & 1 == 1).map(|(_, d)| *d).collect()
}

/// Spinners and graphs use braille constantly; fonts either lack it or draw dots of a
/// different size, so the dots are circles on the cell's own 2x4 grid.
pub(super) fn paint_braille(shapes: &mut Vec<Shape>, c: char, rect: Rect, fg: Color32) -> bool {
    if !('\u{2800}'..='\u{28FF}').contains(&c) {
        return false;
    }
    let (pitch_x, pitch_y) = (rect.width() / 2.0, rect.height() / 4.0);
    let radius = pitch_x.min(pitch_y) * 0.4;
    for (col, row) in braille_dots(c) {
        let center = Pos2::new(
            rect.left() + pitch_x * (col as f32 + 0.5),
            rect.top() + pitch_y * (row as f32 + 0.5),
        );
        shapes.push(Shape::circle_filled(center, radius, fg));
    }
    true
}

/// Snap a span to whole physical pixels so neighbours share their edge exactly.
pub(super) fn px_span(lo: f32, hi: f32, ppp: f32) -> (f32, f32) {
    let lo_px = (lo * ppp).round();
    let hi_px = (hi * ppp).round().max(lo_px + 1.0);
    (lo_px / ppp, hi_px / ppp)
}

/// Stroke band of a fixed whole-pixel thickness centred on `center`, so every
/// cell draws the same width regardless of its fractional position.
pub(super) fn px_band(center: f32, thickness: f32, ppp: f32) -> (f32, f32) {
    let t = (thickness * ppp).round().max(1.0);
    let lo = (center * ppp - t * 0.5).round();
    (lo / ppp, (lo + t) / ppp)
}

/// Filled rect as a raw mesh: no anti-aliasing halo, so adjacent rects tile.
pub(super) fn push_solid_rect(shapes: &mut Vec<Shape>, rect: Rect, color: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    mesh.add_colored_rect(rect, color);
    shapes.push(Shape::mesh(mesh));
}

type Frac = (f32, f32, f32, f32);

#[allow(clippy::too_many_arguments)]
pub(super) fn push_rect(
    shapes: &mut Vec<Shape>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fg: Color32,
    fx: Frac,
    ppp: f32,
) {
    let (x0, x1) = px_span(x + w * fx.0, x + w * fx.2, ppp);
    let (y0, y1) = px_span(y + h * fx.1, y + h * fx.3, ppp);
    push_solid_rect(
        shapes,
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
        fg,
    );
}

/// U+2580–U+259F as cell fractions (eighths, halves, shades, quadrants).
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_block(
    shapes: &mut Vec<Shape>,
    c: char,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fg: Color32,
    ppp: f32,
) -> bool {
    let parts: &[Frac] = match c {
        '▀' => &[(0.0, 0.0, 1.0, 0.5)],
        '▔' => &[(0.0, 0.0, 1.0, 0.125)],
        '▁' => &[(0.0, 0.875, 1.0, 1.0)],
        '▂' => &[(0.0, 0.75, 1.0, 1.0)],
        '▃' => &[(0.0, 0.625, 1.0, 1.0)],
        '▄' => &[(0.0, 0.5, 1.0, 1.0)],
        '▅' => &[(0.0, 0.375, 1.0, 1.0)],
        '▆' => &[(0.0, 0.25, 1.0, 1.0)],
        '▇' => &[(0.0, 0.125, 1.0, 1.0)],
        '█' => &[(0.0, 0.0, 1.0, 1.0)],
        '▉' => &[(0.0, 0.0, 0.875, 1.0)],
        '▊' => &[(0.0, 0.0, 0.75, 1.0)],
        '▋' => &[(0.0, 0.0, 0.625, 1.0)],
        '▌' => &[(0.0, 0.0, 0.5, 1.0)],
        '▍' => &[(0.0, 0.0, 0.375, 1.0)],
        '▎' => &[(0.0, 0.0, 0.25, 1.0)],
        '▏' => &[(0.0, 0.0, 0.125, 1.0)],
        '▐' => &[(0.5, 0.0, 1.0, 1.0)],
        '▕' => &[(0.875, 0.0, 1.0, 1.0)],
        '░' => &[(0.0, 0.0, 1.0, 1.0)],
        '▒' => &[(0.0, 0.0, 1.0, 1.0)],
        '▓' => &[(0.0, 0.0, 1.0, 1.0)],
        '▖' => &[(0.0, 0.5, 0.5, 1.0)],
        '▗' => &[(0.5, 0.5, 1.0, 1.0)],
        '▘' => &[(0.0, 0.0, 0.5, 0.5)],
        '▝' => &[(0.5, 0.0, 1.0, 0.5)],
        '▚' => &[(0.0, 0.0, 0.5, 0.5), (0.5, 0.5, 1.0, 1.0)],
        '▞' => &[(0.5, 0.0, 1.0, 0.5), (0.0, 0.5, 0.5, 1.0)],
        '▙' => &[(0.0, 0.0, 0.5, 0.5), (0.0, 0.5, 0.5, 1.0), (0.5, 0.5, 1.0, 1.0)],
        '▛' => &[(0.0, 0.0, 0.5, 0.5), (0.5, 0.0, 1.0, 0.5), (0.0, 0.5, 0.5, 1.0)],
        '▜' => &[(0.0, 0.0, 0.5, 0.5), (0.5, 0.0, 1.0, 0.5), (0.5, 0.5, 1.0, 1.0)],
        '▟' => &[(0.5, 0.0, 1.0, 0.5), (0.5, 0.5, 1.0, 1.0), (0.0, 0.5, 0.5, 1.0)],
        _ => return false,
    };
    let fg = match c {
        '░' => fg.gamma_multiply(0.25),
        '▒' => fg.gamma_multiply(0.5),
        '▓' => fg.gamma_multiply(0.75),
        _ => fg,
    };
    for &part in parts {
        push_rect(shapes, x, y, w, h, fg, part, ppp);
    }
    true
}

/// Quarter-circle elbow for ╭ ╮ ╯ ╰, with a straight arm reaching each cell edge.
pub(super) fn paint_arc(
    shapes: &mut Vec<Shape>,
    c: char,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    stroke: Stroke,
) {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let r = (w.min(h) * 0.25).max(1.0);
    let (center, a0, a1) = match c {
        '╭' => (Pos2::new(cx + r, cy + r), std::f32::consts::PI, 1.5 * std::f32::consts::PI),
        '╮' => (Pos2::new(cx - r, cy + r), 1.5 * std::f32::consts::PI, 2.0 * std::f32::consts::PI),
        '╯' => (Pos2::new(cx - r, cy - r), 0.0, 0.5 * std::f32::consts::PI),
        _ => (Pos2::new(cx + r, cy - r), 0.5 * std::f32::consts::PI, std::f32::consts::PI), // ╰
    };
    let mut points = Vec::with_capacity(9);
    for i in 0..=8 {
        let a = a0 + (a1 - a0) * (i as f32 / 8.0);
        points.push(Pos2::new(center.x + r * a.cos(), center.y + r * a.sin()));
    }
    let first = points[0];
    let last = points[8];
    // Straight arms from the arc ends out to the edges.
    let (first_edge, last_edge) = match c {
        '╭' => (Pos2::new(cx, y + h), Pos2::new(x + w, cy)),
        '╮' => (Pos2::new(cx, y + h), Pos2::new(x, cy)),
        '╯' => (Pos2::new(x, cy), Pos2::new(cx, y)),
        _ => (Pos2::new(x + w, cy), Pos2::new(cx, y)),
    };
    shapes.push(Shape::line_segment([first_edge, first], stroke));
    shapes.push(Shape::line_segment([last, last_edge], stroke));
    shapes.push(Shape::line(points, stroke));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_theme::{CELL_H, CELL_W};
    use egui::Vec2;

    #[test]
    fn braille_is_drawn_as_dots_on_the_2x4_grid() {
        assert_eq!(braille_dots('\u{2800}'), vec![]);
        assert_eq!(braille_dots('\u{280B}'), vec![(0, 0), (0, 1), (1, 0)], "⠋ = dots 1 2 4");
        assert_eq!(braille_dots('\u{28FF}').len(), 8);
        assert_eq!(braille_dots('a'), vec![]);
        let rect = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(8.0, 16.0));
        let mut shapes = Vec::new();
        assert!(paint_braille(&mut shapes, '\u{2839}', rect, Color32::WHITE));
        assert_eq!(shapes.len(), 4, "⠹ has four dots");
        assert!(shapes.iter().all(|s| rect.contains_rect(s.visual_bounding_rect())), "dots stay in the cell");
        assert!(!paint_braille(&mut shapes, 'x', rect, Color32::WHITE));
        assert!(is_box_geometry('\u{283C}'), "text pass skips braille");
    }

    #[test]
    fn heavy_is_thicker_and_blocks_keep_their_fraction() {
        let (w, h) = (8.0, 16.0);
        assert!(Weight::Heavy.px(w, h, 1.0) > Weight::Light.px(w, h, 1.0));
        assert_eq!(box_arms('│').unwrap().up, Some(Weight::Light));
        assert_eq!(box_arms('┃').unwrap().up, Some(Weight::Heavy));
        let mut shapes = Vec::new();
        assert!(paint_block(
            &mut shapes,
            '▌',
            0.0,
            0.0,
            w,
            h,
            Color32::WHITE,
            1.0
        ));
        let rect = shapes[0].visual_bounding_rect();
        assert!((rect.width() - w * 0.5).abs() < 0.01);
        assert!(is_box_geometry('▎') && is_box_geometry('╹'));
        assert!(!is_box_geometry('╱')); // diagonals keep the font glyph
    }

    #[test]
    fn block_rects_share_whole_pixel_edges() {
        let ppp = 1.5;
        let mut shapes = Vec::new();
        assert!(paint_block(
            &mut shapes,
            '█',
            0.0,
            0.0,
            CELL_W,
            CELL_H,
            Color32::WHITE,
            ppp
        ));
        assert!(paint_block(
            &mut shapes,
            '█',
            CELL_W,
            0.0,
            CELL_W,
            CELL_H,
            Color32::WHITE,
            ppp
        ));
        let left = shapes[0].visual_bounding_rect();
        let right = shapes[1].visual_bounding_rect();
        assert!((left.max.x - right.min.x).abs() < 1e-4);
        for v in [left.min.x, left.max.x, left.min.y, left.max.y] {
            assert!(((v * ppp) - (v * ppp).round()).abs() < 1e-4, "whole pixel");
        }

        let mut half = Vec::new();
        assert!(paint_block(
            &mut half,
            '▀',
            0.0,
            0.0,
            CELL_W,
            CELL_H,
            Color32::WHITE,
            ppp
        ));
        let top = half[0].visual_bounding_rect();
        assert!(((top.max.y * ppp) - (top.max.y * ppp).round()).abs() < 1e-4);
    }
}
