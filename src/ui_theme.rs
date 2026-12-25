//! Midterm UI tokens.

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, InnerResponse,
    Painter, Rect, Response, RichText, Sense, Shadow, Stroke, Style, TextStyle, Theme,
    ThemePreference, Ui, Visuals,
};
use egui::{Align2, Frame};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[path = "motion.rs"]
pub mod motion;

// --- Surfaces. Cards `#111111`, hover/raised `#181818`. ---
pub const BG: Color32 = Color32::from_rgb(0x00, 0x00, 0x00);
/// Cards, inactive tabs, inputs. The sidebar column is [`BG`].
pub const SURFACE_1: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
/// Sidebar column. Rows and pills use surfaces; the column matches the window.
pub const SIDEBAR_BG: Color32 = BG;
pub const SURFACE_SUNKEN: Color32 = SURFACE_1;
/// Hover and raised.
pub const SURFACE_2: Color32 = Color32::from_rgb(0x18, 0x18, 0x18);
pub const SURFACE_SEL: Color32 = SURFACE_2;
pub const SEGMENT_ACTIVE: Color32 = SURFACE_2;
pub const ROW_HOVER: Color32 = SURFACE_2;
/// Selected session row fill (`#000`); outline is [`BORDER`].
pub const ROW_SELECTED: Color32 = BG;
pub const HOVER: Color32 = SURFACE_2;
pub const PRESSED: Color32 = SURFACE_2;

// --- Lines (`#262626`, 1px, or none) ---
pub const BORDER: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
/// Window outline and the sidebar's right edge.
pub const CHROME_DIVIDER: Color32 = BORDER;
/// Height of the full-width caption bar (tabs).
pub const BAR_H: f32 = 37.0;
pub const INPUT_BORDER: Color32 = BORDER;
pub const CHIP_BORDER: Color32 = BORDER;
/// Chrome stroke width in logical px.
pub const STROKE: f32 = 1.0;

// --- Text ---
pub const TEXT: Color32 = Color32::from_rgb(0xED, 0xED, 0xED);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x8C, 0x8C, 0x8C);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x4A, 0x4A, 0x4A);
pub const DIVIDER_ACTIVE: Color32 = TEXT_FAINT;

// --- Needs you (`#E5312B`) and neutrals ---
/// Waiting agent, error, unsaved/pinned marker, update pill. Nothing else uses this hue.
pub const NEEDS: Color32 = Color32::from_rgb(0xE5, 0x31, 0x2B);
/// Same as [`NEEDS`]. Not a general highlight.
#[allow(dead_code)]
pub const ACCENT: Color32 = NEEDS;
/// Success is white.
pub const STATUS_DOT_OK: Color32 = TEXT;
pub const WAITING: Color32 = NEEDS;
pub const FILTER_WAITING_DOT: Color32 = NEEDS;
pub const WORKING_RING: Color32 = TEXT_MUTED;
pub const ERROR: Color32 = NEEDS;
/// Added counts stay white; removed counts are dim. No green or red.
pub const DIFF_ADD: Color32 = TEXT;
pub const DIFF_DEL: Color32 = TEXT_MUTED;
/// Default terminal cursor when the app set no OSC 12 colour. Not UI chrome.
pub const CURSOR: Color32 = Color32::from_rgb(0x76, 0x99, 0xFE);
/// Default terminal foreground (`#D4D4D4`). Not UI chrome.
pub const TERM_FG: Color32 = Color32::from_rgb(0xD4, 0xD4, 0xD4);
/// Unfocused pane dim overlay (black @ 0.4).
pub const PANE_DIM: Color32 = Color32::from_black_alpha(102);

/// UI type scale (logical px). Only these two sizes for chrome text.
pub const SIZE_UI: f32 = 12.0;
pub const SIZE_UI_SMALL: f32 = 11.0;
/// Aliases kept for call sites; same values as midterm `ui` / `ui_small`.
pub const SIZE_TITLE: f32 = SIZE_UI;
pub const SIZE_SUB: f32 = SIZE_UI_SMALL;
pub const SIZE_KBD: f32 = SIZE_UI_SMALL;

/// Size the terminal starts at, before config is applied. Hack's em.
pub const TERM_FONT_SIZE: f32 = 14.33;
/// Box-drawing tests pass these as a cell; the live grid uses [`cell_size_px`].
#[cfg(test)]
pub const CELL_W: f32 = 8.627;
#[cfg(test)]
pub const CELL_H: f32 = 17.196;
/// Default `font_size` in config.toml and the zoom limits.
pub const DEFAULT_TERM_FONT: f32 = 12.0;
pub const MIN_TERM_FONT: f32 = 8.0;
pub const MAX_TERM_FONT: f32 = 32.0;
/// Horizontal padding inside each pane before col 0.
pub const PANE_PAD_X: f32 = 12.0;

/// Hack's hhea metrics (egui's line box; USE_TYPO_METRICS is off). The cell uses the
/// shorter OS/2 typo box via [`pick_line_box`]. Design units.
const HACK_UPEM: f32 = 2048.0;
const HACK_ADVANCE: f32 = 1233.0;
const HACK_ASCENT: f32 = 1901.0;
const HACK_DESCENT: f32 = 483.0;

/// Terminal size in use, as f32 bits. Set once per frame from the config; the row/column
/// helpers below read it so every painter and hit test agrees on the grid.
static TERM_FONT_BITS: AtomicU32 = AtomicU32::new(TERM_FONT_SIZE.to_bits());
/// Glyph advance, ascent, descent, line gap, in logical px at the current font size.
static ADVANCE_BITS: AtomicU32 = AtomicU32::new((HACK_ADVANCE / HACK_UPEM * TERM_FONT_SIZE).to_bits());
static ASCENT_BITS: AtomicU32 = AtomicU32::new((HACK_ASCENT / HACK_UPEM * TERM_FONT_SIZE).to_bits());
static DESCENT_BITS: AtomicU32 = AtomicU32::new((HACK_DESCENT / HACK_UPEM * TERM_FONT_SIZE).to_bits());
static GAP_BITS: AtomicU32 = AtomicU32::new(0.0f32.to_bits());
static LINE_HEIGHT_BITS: AtomicU32 = AtomicU32::new(1.2f32.to_bits());
static PANE_PAD_BITS: AtomicU32 = AtomicU32::new(PANE_PAD_X.to_bits());
static RUNTIME_ACCENT: std::sync::Mutex<Color32> = std::sync::Mutex::new(TEXT);
static PPP_BITS: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static DESIGN: OnceLock<DesignMetrics> = OnceLock::new();

pub fn set_term_font_size(size: f32) {
    TERM_FONT_BITS.store(size.clamp(MIN_TERM_FONT, MAX_TERM_FONT).to_bits(), Ordering::Relaxed);
}

pub fn term_font_size() -> f32 {
    f32::from_bits(TERM_FONT_BITS.load(Ordering::Relaxed))
}

pub fn set_line_height(mult: f32) {
    LINE_HEIGHT_BITS.store(mult.clamp(1.0, 2.0).to_bits(), Ordering::Relaxed);
}

pub fn line_height() -> f32 {
    f32::from_bits(LINE_HEIGHT_BITS.load(Ordering::Relaxed)).max(1.0)
}

pub fn set_pane_pad_x(px: f32) {
    PANE_PAD_BITS.store(px.clamp(0.0, 24.0).to_bits(), Ordering::Relaxed);
}

pub fn pane_pad_x() -> f32 {
    f32::from_bits(PANE_PAD_BITS.load(Ordering::Relaxed))
}

pub fn set_accent_hex(hex: &str) {
    let c = parse_hex_color(hex).unwrap_or(TEXT);
    if let Ok(mut g) = RUNTIME_ACCENT.lock() {
        *g = c;
    }
}

pub fn accent_color() -> Color32 {
    RUNTIME_ACCENT.lock().map(|g| *g).unwrap_or(TEXT)
}

pub fn accent_cursor() -> Color32 {
    accent_color()
}

/// Load the chosen monospace face into egui when it changes (Hack keeps the bundled default).
pub fn ensure_terminal_font(ctx: &Context, family: &str) {
    use std::sync::Mutex;
    static LAST: Mutex<String> = Mutex::new(String::new());
    let family = family.trim();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if *last == family {
        return;
    }
    *last = family.to_string();
    let mut fonts = font_definitions();
    if family.eq_ignore_ascii_case("Hack") {
        ctx.set_fonts(fonts);
        return;
    }
    if let Some(bytes) = crate::term_fonts::load_face_bytes(family) {
        fonts.font_data.insert(
            "AnkarTerm".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "AnkarTerm".into());
    }
    ctx.set_fonts(fonts);
}

/// Vertical metrics of one face, in font design units. `descent` is positive.
#[derive(Clone, Copy)]
struct DesignMetrics {
    units_per_em: f32,
    advance: f32,
    ascent: f32,
    descent: f32,
    line_gap: f32,
    /// egui `FontTweak::scale` (1 for Hack).
    tweak: f32,
}

/// Font line box at the size the terminal is drawing. All fields are logical px
/// (egui points). `descent` is the distance below the baseline, so it is positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontLineMetrics {
    pub advance: f32,
    pub ascent: f32,
    pub descent: f32,
    pub line_gap: f32,
}

/// Cell width and height in logical px.
///
/// `metrics` are already in points at the font size (egui does not put DPI into
/// them). `dpi` (`pixels_per_point`) only snaps the line box onto a physical
/// pixel; it is not a second scale. Width is the glyph advance, not ceiled.
pub fn cell_size_px(metrics: FontLineMetrics, dpi: f32) -> (f32, f32) {
    let dpi = if dpi.is_finite() && dpi > 0.0 { dpi } else { 1.0 };
    let width = metrics.advance;
    // Line gap is egui/font leading, not part of the cell. Do not invent 1.2 em.
    let height = ((metrics.ascent + metrics.descent) * line_height() * dpi).round().max(1.0) / dpi;
    (width, height)
}

/// Galley origin relative to the row top.
///
/// The face's ascent sits on the row top. `baseline_from_galley_top` is where
/// egui put that baseline (it adds leading and bottom-aligns inside a taller
/// galley row). The difference is snapped to a physical pixel and subtracted,
/// so a taller row does not push the glyph down.
pub fn glyph_top_offset(
    _row_h: f32,
    ascent: f32,
    _descent: f32,
    baseline_from_galley_top: f32,
    ppp: f32,
) -> f32 {
    let ppp = if ppp.is_finite() && ppp > 0.0 { ppp } else { 1.0 };
    let raw = ascent - baseline_from_galley_top;
    if raw.is_finite() { (raw * ppp).round() / ppp } else { 0.0 }
}

/// What `glyph_top_offset` was after aef1df6: baseline centred in the row.
fn centered_glyph_top_offset(
    row_h: f32,
    ascent: f32,
    descent: f32,
    baseline_from_galley_top: f32,
    ppp: f32,
) -> f32 {
    let ppp = if ppp.is_finite() && ppp > 0.0 { ppp } else { 1.0 };
    let baseline = (row_h - (ascent + descent)) * 0.5 + ascent;
    let baseline = (baseline * ppp).round() / ppp;
    let extra = (baseline_from_galley_top - ascent).max(0.0);
    baseline - ascent - extra
}

fn load_bits(bits: &AtomicU32) -> f32 {
    f32::from_bits(bits.load(Ordering::Relaxed))
}

fn store_bits(bits: &AtomicU32, value: f32) {
    bits.store(value.to_bits(), Ordering::Relaxed);
}

pub fn font_line_metrics() -> FontLineMetrics {
    FontLineMetrics {
        advance: load_bits(&ADVANCE_BITS),
        ascent: load_bits(&ASCENT_BITS),
        descent: load_bits(&DESCENT_BITS),
        line_gap: load_bits(&GAP_BITS),
    }
}

fn pixels_per_point() -> f32 {
    load_bits(&PPP_BITS)
}

pub fn cell_w() -> f32 {
    cell_size_px(font_line_metrics(), pixels_per_point()).0
}

pub fn cell_h() -> f32 {
    cell_size_px(font_line_metrics(), pixels_per_point()).1
}

/// Read the monospace face once and store its line box at the current font size.
/// Advance comes from egui's glyph width, which is already in points.
pub fn sync_cell_metrics(ctx: &Context) {
    let ppp = ctx.pixels_per_point();
    store_bits(&PPP_BITS, if ppp.is_finite() && ppp > 0.0 { ppp } else { 1.0 });
    let design = *DESIGN.get_or_init(|| read_primary_mono(ctx));
    let font_px = term_font_size();
    // One scale: font size (and the face's tweak) over units-per-em. Not pixels_per_point.
    let em = font_px * design.tweak / design.units_per_em;
    let mut metrics = FontLineMetrics {
        advance: design.advance * em,
        ascent: design.ascent * em,
        descent: design.descent * em,
        line_gap: design.line_gap * em,
    };
    // `glyph_width` is in points (the face is asked at pixels_per_point 1). Do not multiply by dpi.
    let font_id = FontId::new(font_px, FontFamily::Monospace);
    let measured = ctx.fonts_mut(|fonts| fonts.glyph_width(&font_id, '0'));
    if measured.is_finite()
        && measured > 0.0
        && (metrics.advance <= 0.0 || measured <= metrics.advance + 1.0)
    {
        metrics.advance = measured;
    }
    store_bits(&ADVANCE_BITS, metrics.advance);
    store_bits(&ASCENT_BITS, metrics.ascent);
    store_bits(&DESCENT_BITS, metrics.descent);
    store_bits(&GAP_BITS, metrics.line_gap);
}

/// One line: font, DPI, the four font metrics, the cell, and the grid.
/// `grid` is `None` at startup, before a pane has been laid out.
pub fn log_cell_metrics(grid: Option<(u16, u16)>) {
    static LOGGED: AtomicBool = AtomicBool::new(false);
    if LOGGED.swap(true, Ordering::Relaxed) {
        return;
    }
    let m = font_line_metrics();
    let (w, h) = cell_size_px(m, pixels_per_point());
    let grid = match grid {
        Some((cols, rows)) => format!("{cols}x{rows}"),
        None => "pending".to_owned(),
    };
    log::info!(
        "cell metrics: font {:.2} px, dpi {:.3}, advance {:.3}, ascent {:.3}, descent {:.3}, line gap {:.3}, cell {:.3}x{:.3} px, grid {grid}",
        term_font_size(),
        pixels_per_point(),
        m.advance,
        m.ascent,
        m.descent,
        m.line_gap,
        w,
        h
    );
}

/// One line, the first time a terminal row is painted.
/// `before` is the centred offset from aef1df6; `after` puts the glyph top on the row top.
pub fn log_row_text_once(
    cell_h: f32,
    galley_row_h: f32,
    row_h: f32,
    ascent: f32,
    descent: f32,
    baseline_from_galley_top: f32,
    ppp: f32,
) {
    static LOGGED: AtomicBool = AtomicBool::new(false);
    if LOGGED.swap(true, Ordering::Relaxed) {
        return;
    }
    let before = centered_glyph_top_offset(row_h, ascent, descent, baseline_from_galley_top, ppp);
    let after = glyph_top_offset(row_h, ascent, descent, baseline_from_galley_top, ppp);
    log::info!(
        "row text: cell_h {cell_h:.3}, galley row {galley_row_h:.3}, text y offset before {before:.3} after {after:.3}"
    );
}

fn hack_design() -> DesignMetrics {
    DesignMetrics {
        units_per_em: HACK_UPEM,
        advance: HACK_ADVANCE,
        ascent: HACK_ASCENT,
        descent: HACK_DESCENT,
        line_gap: 0.0,
        tweak: 1.0,
    }
}

fn read_primary_mono(ctx: &Context) -> DesignMetrics {
    ctx.fonts(|fonts| {
        let defs = fonts.definitions();
        let Some(name) = defs
            .families
            .get(&FontFamily::Monospace)
            .and_then(|names| names.first())
        else {
            return hack_design();
        };
        let Some(data) = defs.font_data.get(name) else {
            return hack_design();
        };
        let mut design = read_design(data.bytes()).unwrap_or_else(hack_design);
        let tweak = data.tweak.scale;
        if tweak.is_finite() && tweak > 0.0 {
            design.tweak = tweak;
        }
        design
    })
}

fn read_design(data: &[u8]) -> Option<DesignMetrics> {
    let head = table(data, b"head")?;
    let hhea = table(data, b"hhea")?;
    let upem = u16_at(head, 18)? as f32;
    if upem <= 0.0 {
        return None;
    }
    let (h_a, h_d, h_g) = hhea_line(hhea)?;
    let mut ascent = h_a;
    let mut descent = h_d;
    let mut gap = h_g;
    if let Some(os2) = table(data, b"OS/2") {
        if let Some((t_a, t_d, _)) = typo_line(os2) {
            if let Some((a, d)) = pick_line_box(h_a, h_d, t_a, t_d) {
                if (a, d) != (h_a, h_d) {
                    gap = 0.0;
                }
                ascent = a;
                descent = d;
            }
        }
        if ascent == 0.0 && descent == 0.0 {
            if let Some(win) = win_line(os2) {
                (ascent, descent, gap) = win;
            }
        }
    }
    let advance = glyph_advance(data, hhea, 0x30).or_else(|| u16_at(hhea, 10).map(|n| n as f32))?;
    Some(DesignMetrics {
        units_per_em: upem,
        advance,
        ascent,
        descent,
        line_gap: gap,
        tweak: 1.0,
    })
}

/// Design-unit line box (`descent` positive). Typo ascent+descent when that box is
/// positive and shorter than hhea; otherwise hhea. The line gap is not part of this.
fn pick_line_box(hhea_ascent: f32, hhea_descent: f32, typo_ascent: f32, typo_descent: f32) -> Option<(f32, f32)> {
    let typo_ok = typo_ascent > 0.0 && typo_descent > 0.0;
    let hhea_sum = hhea_ascent + hhea_descent;
    if typo_ok && (hhea_sum <= 0.0 || typo_ascent + typo_descent < hhea_sum) {
        Some((typo_ascent, typo_descent))
    } else if hhea_ascent != 0.0 || hhea_descent != 0.0 {
        Some((hhea_ascent, hhea_descent))
    } else {
        None
    }
}

/// hhea ascender / descender / lineGap. Descender is stored signed; we return a positive depth.
fn hhea_line(hhea: &[u8]) -> Option<(f32, f32, f32)> {
    Some((
        i16_at(hhea, 4)? as f32,
        (i16_at(hhea, 6)? as f32).abs(),
        i16_at(hhea, 8)? as f32,
    ))
}

fn typo_line(os2: &[u8]) -> Option<(f32, f32, f32)> {
    Some((
        i16_at(os2, 68)? as f32,
        (i16_at(os2, 70)? as f32).abs(),
        i16_at(os2, 72)? as f32,
    ))
}

fn win_line(os2: &[u8]) -> Option<(f32, f32, f32)> {
    Some((u16_at(os2, 74)? as f32, u16_at(os2, 76)? as f32, 0.0))
}

fn glyph_advance(data: &[u8], hhea: &[u8], cp: u16) -> Option<f32> {
    let cmap = table(data, b"cmap")?;
    let nenc = u16_at(cmap, 2)? as usize;
    let mut sub = None;
    for i in 0..nenc {
        let o = 4 + i * 8;
        if u16_at(cmap, o)? == 3 && u16_at(cmap, o + 2)? == 1 {
            sub = Some(u32_at(cmap, o + 4)? as usize);
        }
    }
    let off = sub?;
    if u16_at(cmap, off)? != 4 {
        return None;
    }
    let segc = u16_at(cmap, off + 6)? as usize / 2;
    let end = off + 14;
    let start = end + 2 * segc + 2;
    let delta = start + 2 * segc;
    let range_off = delta + 2 * segc;
    let mut gid = None;
    for s in 0..segc {
        let (e, st) = (u16_at(cmap, end + 2 * s)?, u16_at(cmap, start + 2 * s)?);
        if (st..=e).contains(&cp) {
            let ro = u16_at(cmap, range_off + 2 * s)? as usize;
            gid = Some(if ro == 0 {
                (cp as i32 + i16_at(cmap, delta + 2 * s)? as i32) as u16
            } else {
                u16_at(cmap, range_off + 2 * s + ro + 2 * (cp - st) as usize)?
            });
            break;
        }
    }
    let gid = gid? as usize;
    let hmtx = table(data, b"hmtx")?;
    let num = u16_at(hhea, 34)? as usize;
    let at = if gid < num {
        gid * 4
    } else if num > 0 {
        (num - 1) * 4
    } else {
        return None;
    };
    Some(u16_at(hmtx, at)? as f32)
}

fn table<'a>(data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let n = u16_at(data, 4)? as usize;
    if data.len() < 12 + n * 16 {
        return None;
    }
    for i in 0..n {
        let o = 12 + i * 16;
        if data.get(o..o + 4)? == tag {
            let start = u32_at(data, o + 8)? as usize;
            let len = u32_at(data, o + 12)? as usize;
            return data.get(start..start.saturating_add(len));
        }
    }
    None
}

fn u16_at(data: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(o..o + 2)?.try_into().ok()?))
}

fn i16_at(data: &[u8], o: usize) -> Option<i16> {
    Some(u16_at(data, o)? as i16)
}

fn u32_at(data: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(o..o + 4)?.try_into().ok()?))
}

/// Round a logical coordinate onto a physical pixel boundary.
#[inline]
pub fn snap(v: f32, ppp: f32) -> f32 {
    if ppp <= 0.0 {
        return v;
    }
    (v * ppp).round() / ppp
}

/// Row top for terminal row `n` (0-based), given the pane's content top (after pad).
#[inline]
pub fn term_row_top(content_top: f32, row: i32, ppp: f32) -> f32 {
    snap(content_top + row as f32 * cell_h(), ppp)
}

/// Glyph left edge for column `col` (0-based).
#[inline]
pub fn term_col_x(content_left: f32, col: u16, ppp: f32) -> f32 {
    snap(content_left + col as f32 * cell_w(), ppp)
}

/// Cards and popups.
pub const RADIUS_CARD: u8 = 14;
/// Inputs. On a ~24px control this is already a pill.
pub const RADIUS_INPUT: u8 = 12;
/// Chips and short buttons. Half of any control up to 254px tall.
pub const RADIUS_PILL: u8 = 127;
pub const RADIUS_CTRL: u8 = RADIUS_INPUT;
pub const RADIUS_ROW: u8 = 6;
pub const RADIUS_POPUP: u8 = RADIUS_CARD;
/// Context menus and anchored popups (cd picker, palette, …).
pub const RADIUS_POPUP_CHROME: u8 = 10;
pub const POPUP_INNER_PAD: f32 = 8.0;
pub const MENU_ROW_H: f32 = 28.0;
pub const MENU_ICON_PX: f32 = 14.0;
const POPUP_OPEN_SEC: f32 = 0.12;
const POPUP_SLIDE_PX: f32 = 4.0;
pub const RADIUS_KBD: u8 = RADIUS_PILL;
/// Gap between window edge and rounded chrome panels (sidebar, terminal).
pub const CHROME_INSET: f32 = 8.0;
/// Active tab pill on the `#111` track (light gray fill, dark label).
pub const TAB_ACTIVE_BG: Color32 = Color32::from_rgb(0xD4, 0xD4, 0xD4);
pub const TAB_ACTIVE_FG: Color32 = BG;

pub const FONT_MEDIUM: &str = "medium";
pub const FONT_ICONS: &str = "icons";

/// Lucide codepoints (from lucide-static `codepoints.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Activity,
    Archive,
    ArchiveRestore,
    Bot,
    ChartColumn,
    ChevronDown,
    ChevronRight,
    Circle,
    Copy,
    File,
    Folder,
    FolderPlus,
    LoaderCircle,
    Minus,
    PanelLeft,
    Pin,
    PinOff,
    Plus,
    Search,
    Sparkles,
    Square,
    SquarePen,
    Terminal,
    Trash2,
    X,
}

impl Icon {
    pub const fn codepoint(self) -> char {
        match self {
            Self::Activity => '\u{E038}',
            Self::Archive => '\u{E041}',
            Self::ArchiveRestore => '\u{E2CD}',
            Self::Bot => '\u{E1BB}',
            Self::ChartColumn => '\u{E2A3}',
            Self::ChevronDown => '\u{E06D}',
            Self::ChevronRight => '\u{E06F}',
            Self::Circle => '\u{E076}',
            Self::Copy => '\u{E09E}',
            Self::File => '\u{E0C0}',
            Self::Folder => '\u{E0D7}',
            Self::FolderPlus => '\u{E0D9}',
            Self::LoaderCircle => '\u{E10A}',
            Self::Minus => '\u{E11C}',
            Self::PanelLeft => '\u{E12A}',
            Self::Pin => '\u{E259}',
            Self::PinOff => '\u{E2B6}',
            Self::Plus => '\u{E13D}',
            Self::Search => '\u{E151}',
            Self::Sparkles => '\u{E412}',
            Self::Square => '\u{E167}',
            Self::SquarePen => '\u{E172}',
            Self::Terminal => '\u{E181}',
            Self::Trash2 => '\u{E18E}',
            Self::X => '\u{E1B2}',
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "activity" => Self::Activity,
            "archive" => Self::Archive,
            "archive-restore" => Self::ArchiveRestore,
            "bot" => Self::Bot,
            "chart-column" => Self::ChartColumn,
            "chevron-down" => Self::ChevronDown,
            "chevron-right" => Self::ChevronRight,
            "circle" => Self::Circle,
            "copy" => Self::Copy,
            "file" => Self::File,
            "folder" => Self::Folder,
            "folder-plus" => Self::FolderPlus,
            "loader-circle" => Self::LoaderCircle,
            "minus" => Self::Minus,
            "panel-left" => Self::PanelLeft,
            "pin" => Self::Pin,
            "pin-off" => Self::PinOff,
            "plus" => Self::Plus,
            "search" => Self::Search,
            "sparkles" => Self::Sparkles,
            "square" => Self::Square,
            "square-pen" => Self::SquarePen,
            "terminal" => Self::Terminal,
            "trash-2" => Self::Trash2,
            "x" => Self::X,
            _ => return None,
        })
    }
}

pub fn icon(kind: Icon, size: f32, color: Color32) -> RichText {
    RichText::new(kind.codepoint().to_string())
        .font(FontId::new(size, FontFamily::Name(FONT_ICONS.into())))
        .color(color)
}

pub fn text_title(s: impl Into<String>) -> RichText {
    RichText::new(s).size(SIZE_TITLE).color(TEXT)
}

pub fn text_sub(s: impl Into<String>) -> RichText {
    RichText::new(s).size(SIZE_SUB).color(TEXT_MUTED)
}

pub fn text_kbd(s: impl Into<String>) -> RichText {
    RichText::new(s).size(SIZE_KBD).color(TEXT_FAINT)
}

#[inline]
pub fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn parse_hex_color(hex: &str) -> Option<Color32> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

pub fn popup_shadow() -> Shadow {
    Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(160),
    }
}

/// Black fill, 1 px border, 10 px radius — shared by menus and anchored popups.
pub fn popup_chrome_frame() -> Frame {
    Frame::NONE
        .fill(BG)
        .stroke(Stroke::new(STROKE, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_POPUP_CHROME))
        .shadow(popup_shadow())
        .inner_margin(POPUP_INNER_PAD)
}

/// Centered confirmation dialog frame: black, 1 px border, popup radius, no red.
pub fn confirm_dialog_frame() -> Frame {
    Frame::NONE
        .fill(BG)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_POPUP))
        .shadow(popup_shadow())
        .inner_margin(14.0)
}

/// Pill button shared by paste-confirm and close-confirm dialogs.
pub fn dialog_pill_btn(ui: &mut Ui, label: &str) -> Response {
    let font = FontId::new(SIZE_UI, FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, TEXT);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + egui::vec2(24.0, 10.0), Sense::click());
    let fill = if resp.hovered() { SURFACE_2 } else { BG };
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_PILL),
        fill,
        Stroke::new(STROKE, CHIP_BORDER),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y * 0.5),
        galley,
        TEXT,
    );
    resp
}

pub fn ankar_menu_style(style: &mut Style) {
    egui::menu::menu_style(style);
    style.spacing.item_spacing = egui::vec2(0.0, 0.0);
    style.spacing.button_padding = egui::vec2(0.0, 0.0);
}

/// Hover fill, 0..1 over 100 ms. Settled values do not request a repaint.
pub fn hover_fade(ctx: &Context, id: Id, on: bool) -> f32 {
    if motion::reduced_motion() {
        return if on { 1.0 } else { 0.0 };
    }
    ctx.animate_bool_with_time_and_easing(id, on, 0.10, motion::ease_out_cubic)
}

pub fn mix_color(from: Color32, to: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgb(ch(from.r(), to.r()), ch(from.g(), to.g()), ch(from.b(), to.b()))
}

/// Opening instant of a popup: kept while frames keep coming (however many seconds
/// the popup stays open), restarted only when frames ran without it — i.e. it closed
/// and reopened. Deciding by wall-clock age alone restarted the fade every second
/// and flashed popups that stayed open.
fn popup_open_start(stored: Option<(f64, u64)>, now: f64, frame_nr: u64) -> (f64, u64) {
    match stored {
        Some((start, last_frame)) if frame_nr <= last_frame + 1 => (start, frame_nr),
        _ => (now, frame_nr),
    }
}

fn popup_shift_key() -> Id {
    Id::unique("ankar_popup_open_shift")
}

/// Popup layers are shifted at the end of the pass: a layer transform only reaches shapes
/// already painted, and the frame border is painted after the popup content.
fn install_popup_shift(ctx: &Context) {
    ctx.on_end_pass(
        "ankar_popup_open_shift",
        Arc::new(|ui: &mut Ui| {
            let shifts = ui.data_mut(|d| d.remove_temp::<Vec<(egui::LayerId, f32)>>(popup_shift_key()));
            for (layer, dy) in shifts.unwrap_or_default() {
                ui.ctx().transform_layer_shapes_after_rounding(
                    layer,
                    egui::emath::TSTransform::from_translation(egui::vec2(0.0, dy)),
                );
            }
        }),
    );
}

/// Opacity, vertical offset and whether the open motion still runs, `age` seconds in.
fn popup_open_motion(age: f32, from_y: f32, reduced: bool) -> (f32, f32, bool) {
    let t = if reduced { 1.0 } else { (age / POPUP_OPEN_SEC).clamp(0.0, 1.0) };
    let ease = t * (2.0 - t);
    (ease, (1.0 - ease) * from_y, t < 1.0)
}

/// Fade in and rise ~4 px into place (~120 ms) when a menu or panel opens below its anchor.
pub fn apply_popup_open_anim(ui: &mut Ui, anim_id: Id) {
    popup_open_anim(ui, anim_id, POPUP_SLIDE_PX);
}

/// Same as `apply_popup_open_anim` for popups that open upward (footer).
pub fn apply_popup_open_anim_up(ui: &mut Ui, anim_id: Id) {
    popup_open_anim(ui, anim_id, -POPUP_SLIDE_PX);
}

/// Moves the whole layer rigidly; padding the content instead squished the frame's border.
fn popup_open_anim(ui: &mut Ui, anim_id: Id, from_y: f32) {
    let key = anim_id.with("popup_open_at");
    let (now, frame_nr) = (ui.input(|i| i.time), ui.ctx().cumulative_frame_nr());
    let stored = ui.data(|d| d.get_temp::<(f64, u64)>(key));
    let (start, _) = popup_open_start(stored, now, frame_nr);
    ui.data_mut(|d| d.insert_temp(key, (start, frame_nr)));
    // Unfocused windows get no animation frames, so snap rather than sit half-faded.
    let snap = motion::reduced_motion() || !ui.input(|i| i.focused);
    let (opacity, dy, running) = popup_open_motion((now - start) as f32, from_y, snap);
    ui.multiply_opacity(opacity);
    if dy.abs() > 0.05 {
        let layer = ui.layer_id();
        ui.data_mut(|d| d.get_temp_mut_or_default::<Vec<(egui::LayerId, f32)>>(popup_shift_key()).push((layer, dy)));
    }
    if running {
        ui.ctx().request_repaint();
    }
}

pub fn show_context_menu<R>(
    response: &Response,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<InnerResponse<R>> {
    let id = response.id.with("ctx_menu");
    egui::Popup::context_menu(response)
        .frame(popup_chrome_frame())
        .style(ankar_menu_style)
        .show(|ui| {
            apply_popup_open_anim(ui, id);
            content(ui)
        })
}

pub fn show_menu_popup<R>(
    response: &Response,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<InnerResponse<R>> {
    let id = response.id.with("drop_menu");
    egui::Popup::menu(response)
        .frame(popup_chrome_frame())
        .style(ankar_menu_style)
        .show(|ui| {
            apply_popup_open_anim(ui, id);
            content(ui)
        })
}

/// One menu row: optional leading icon, label, optional dim shortcut on the right.
pub fn menu_row(
    ui: &mut Ui,
    icon: Option<Icon>,
    label: impl AsRef<str>,
    shortcut: Option<&str>,
    text_color: Color32,
) -> Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, MENU_ROW_H), Sense::click());
    let fade = hover_fade(ui.ctx(), resp.id, resp.hovered());
    if fade > 0.01 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(RADIUS_ROW),
            SURFACE_2.gamma_multiply(fade),
        );
    }
    let font = FontId::new(SIZE_UI, FontFamily::Proportional);
    let mut x = rect.left();
    if let Some(ic) = icon {
        ui.painter().text(
            egui::pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            ic.codepoint().to_string(),
            FontId::new(MENU_ICON_PX, FontFamily::Name(FONT_ICONS.into())),
            text_color,
        );
        x += MENU_ICON_PX + 8.0;
    } else {
        x += 4.0;
    }
    ui.painter().text(
        egui::pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label.as_ref(),
        font.clone(),
        text_color,
    );
    if let Some(sc) = shortcut {
        ui.painter().text(
            egui::pos2(rect.right(), rect.center().y),
            Align2::RIGHT_CENTER,
            sc,
            font,
            TEXT_MUTED,
        );
    }
    resp
}

/// True when the widget is focused via Tab or already has keyboard focus.
pub fn keyboard_focused(resp: &Response) -> bool {
    resp.has_focus() || resp.highlighted()
}

/// Rounded `#000` terminal surface with a `#262626` outline (mockup working chrome).
pub fn paint_terminal_frame(painter: &Painter, rect: Rect) {
    if rect.width() < 4.0 || rect.height() < 4.0 {
        return;
    }
    painter.rect(
        rect,
        CornerRadius::same(RADIUS_CARD),
        BG,
        Stroke::new(STROKE, BORDER),
        egui::StrokeKind::Inside,
    );
}

/// Visible keyboard focus (mockup: white outline, 1.5 px).
pub const FOCUS_STROKE: f32 = 1.5;

pub fn paint_focus_ring(painter: &Painter, rect: Rect) {
    painter.rect_stroke(
        rect.expand(2.0),
        CornerRadius::same(RADIUS_INPUT),
        Stroke::new(FOCUS_STROKE, accent_color()),
        egui::StrokeKind::Outside,
    );
}

/// Faint dotted rule: `dot` px circles every `pitch` px along `y`.
pub fn paint_dotted_divider(
    painter: &Painter,
    y: f32,
    x_range: std::ops::Range<f32>,
    color: Color32,
) {
    const DOT: f32 = 1.5;
    const PITCH: f32 = 6.0;
    let r = DOT * 0.5;
    let mut x = x_range.start;
    while x < x_range.end {
        painter.circle_filled(egui::pos2(x, y), r, color);
        x += PITCH;
    }
}

/// Sixty tick marks on a ring; `minute` (0–59) is drawn with `highlight`.
pub fn paint_tick_ring(
    painter: &Painter,
    center: egui::Pos2,
    radius: f32,
    minute: u32,
    faint: Color32,
    highlight: Color32,
) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let tick_len = (radius * 0.14).clamp(6.0, 12.0);
    let inner = radius - tick_len;
    for i in 0..60u32 {
        let angle = TAU * i as f32 / 60.0 - FRAC_PI_2;
        let (sin, cos) = angle.sin_cos();
        let active = i == minute % 60;
        let color = if active { highlight } else { faint };
        let w = if active { 2.0 } else { 1.0 };
        let p0 = center + egui::vec2(cos * inner, sin * inner);
        let p1 = center + egui::vec2(cos * radius, sin * radius);
        painter.line_segment([p0, p1], Stroke::new(w, color));
    }
}

/// WCAG relative luminance (sRGB).
#[cfg(test)]
pub fn relative_luminance(c: Color32) -> f32 {
    fn lin(channel: u8) -> f32 {
        let s = channel as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// Contrast ratio of two colours, ≥ 1.
#[cfg(test)]
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let l1 = relative_luminance(a);
    let l2 = relative_luminance(b);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

pub fn paint_focus_if_keyboard(painter: &Painter, resp: &Response) {
    if keyboard_focused(resp) {
        paint_focus_ring(painter, resp.rect);
    }
}

/// Tab-bar chrome: outline only while Tab-navigating, not after a pointer click.
pub fn paint_focus_if_tab_nav(painter: &Painter, resp: &Response) {
    if resp.highlighted() {
        paint_focus_ring(painter, resp.rect);
    }
}

/// Force dark theme and register Inter + icon fonts.
/// Does **not** call `set_pixels_per_point` — eframe keeps the monitor's native DPI.
pub fn apply(ctx: &Context) {
    #[cfg(debug_assertions)]
    crate::procs::memlog("before fonts");
    install_fonts(ctx);
    install_popup_shift(ctx);
    ctx.set_theme(ThemePreference::Dark);
    ctx.options_mut(|o| {
        o.fallback_theme = Theme::Dark;
        o.sync_window_theme = true;
        // Ctrl+= / Ctrl+- / Ctrl+0 zoom the terminal font (app.rs), not the whole UI.
        o.zoom_with_keyboard = false;
    });
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));

    let v = visuals();
    ctx.set_visuals_of(Theme::Dark, v.clone());
    ctx.set_visuals_of(Theme::Light, v);
    for theme in [Theme::Dark, Theme::Light] {
        ctx.style_mut_of(theme, |s| {
            apply_spacing(s);
            apply_text_styles(s);
        });
    }

    #[cfg(debug_assertions)]
    {
        static LOGGED_PPP: AtomicBool = AtomicBool::new(false);
        if !LOGGED_PPP.swap(true, Ordering::Relaxed) {
            log::debug!(
                "pixels_per_point = {:.3} (native DPI; not overridden)",
                ctx.pixels_per_point()
            );
        }
    }
}

/// Thin floating scroll bars for UI lists (not the terminal grid).
pub fn scroll_style() -> egui::style::ScrollStyle {
    use egui::Margin;
    let mut s = egui::style::ScrollStyle::thin();
    s.floating_width = 4.0;
    s.bar_width = 7.0;
    s.foreground_color = false;
    s.content_margin = Margin {
        right: 10,
        ..Margin::ZERO
    };
    s.dormant_handle_opacity = 0.35;
    s.active_handle_opacity = 0.5;
    s.interact_handle_opacity = 0.7;
    s.dormant_background_opacity = 0.0;
    s.active_background_opacity = 0.15;
    s.interact_background_opacity = 0.25;
    s
}

fn apply_spacing(s: &mut Style) {
    s.spacing.item_spacing = egui::vec2(6.0, 3.0);
    s.spacing.button_padding = egui::vec2(8.0, 4.0);
    s.spacing.interact_size.y = 26.0;
    s.spacing.menu_margin = egui::Margin::same(POPUP_INNER_PAD as i8);
    s.animation_time = POPUP_OPEN_SEC;
    s.spacing.scroll = scroll_style();
}

fn apply_text_styles(s: &mut Style) {
    use FontFamily::{Monospace, Proportional};
    s.text_styles = BTreeMap::from([
        (TextStyle::Small, FontId::new(SIZE_UI_SMALL, Proportional)),
        (TextStyle::Body, FontId::new(SIZE_UI, Proportional)),
        (TextStyle::Button, FontId::new(SIZE_UI, Proportional)),
        (TextStyle::Heading, FontId::new(SIZE_UI, Proportional)),
        (TextStyle::Monospace, FontId::new(DEFAULT_TERM_FONT, Monospace)),
    ]);
}

/// Segoe UI Symbol (~2.5 MB) for glyphs the bundled fonts lack (U+2705, U+1F525).
/// Braille (U+2800..U+28FF) is already in AnkarSymbols, last in the monospace chain
/// (uniform advance, so the Home dragon stays aligned). This face is loaded from
/// `%WINDIR%\Fonts\seguisym.ttf` only when a glyph is still missing, behind that
/// chain. A missing file skips the fallback; egui never parses it for ASCII.
fn segoe_fallback(request: &egui::FallbackRequest<'_>) -> Option<egui::FontInsert> {
    let c = request.cluster.chars().next()?;
    if c.is_ascii() {
        return None;
    }
    static FONT: OnceLock<Option<FontData>> = OnceLock::new();
    let data = FONT.get_or_init(read_segoe_symbols).as_ref()?.clone();
    Some(egui::FontInsert::new(
        "SegoeSymbols",
        data,
        vec![egui::InsertFontFamily {
            family: request.family.clone(),
            priority: egui::FontPriority::Lowest,
        }],
    ))
}

fn read_segoe_symbols() -> Option<FontData> {
    let windir = std::env::var_os("WINDIR")?;
    let path = std::path::Path::new(&windir).join("Fonts").join("seguisym.ttf");
    let bytes = std::fs::read(path).ok()?;
    Some(FontData::from_owned(bytes))
}

fn install_fonts(ctx: &Context) {
    ctx.set_fonts(font_definitions());
    ctx.add_font_provider(Arc::new(
        segoe_fallback as fn(&egui::FallbackRequest<'_>) -> Option<egui::FontInsert>,
    ));
    #[cfg(debug_assertions)]
    crate::procs::memlog("fonts");
}

/// Inter + icons + bundled symbols on top of egui's defaults (Hack for monospace).
fn font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "Inter".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Regular.subset.ttf"
        ))),
    );
    fonts.font_data.insert(
        "InterMedium".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Medium.subset.ttf"
        ))),
    );
    fonts.font_data.insert(
        "AnkarIcons".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/ankar-icons.ttf"
        ))),
    );

    // Symbols Hack/Inter lack (braille spinner, arrows, geometric shapes); last in every chain.
    fonts.font_data.insert(
        "AnkarSymbols".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/ankar-symbols.ttf"
        ))),
    );

    // Start with Inter Medium for all UI text (egui strokes lighter than SF on macOS).
    // Keep Inter Regular + egui fallbacks after it.
    let proportional = fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default();
    proportional.insert(0, "Inter".to_owned());
    proportional.insert(0, "InterMedium".to_owned());
    proportional.push("AnkarSymbols".to_owned());

    // Named Medium family for call sites that opt in explicitly (same face for now).
    fonts.families.insert(
        FontFamily::Name(FONT_MEDIUM.into()),
        vec!["InterMedium".into(), "Inter".into(), "AnkarSymbols".into()],
    );
    fonts
        .families
        .insert(FontFamily::Name(FONT_ICONS.into()), vec!["AnkarIcons".into()]);

    // Monospace stays egui's embedded Hack (default_fonts feature); symbols only as fallback.
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("AnkarSymbols".to_owned());

    // Ubuntu-Light is only a fallback (√ and similar). egui parses every face in
    // the chain on the first text, so an idle tab was paying for it up front.
    fonts.font_data.remove("Ubuntu-Light");
    for chain in fonts.families.values_mut() {
        chain.retain(|name| name != "Ubuntu-Light");
    }
    fonts
}

fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.dark_mode = true;
    v.override_text_color = None;
    v.panel_fill = SURFACE_1;
    v.window_fill = SURFACE_1;
    v.window_stroke = Stroke::new(STROKE, BORDER);
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = popup_shadow();
    v.window_corner_radius = CornerRadius::same(RADIUS_POPUP);
    v.menu_corner_radius = CornerRadius::same(RADIUS_POPUP_CHROME);
    v.faint_bg_color = HOVER;
    v.extreme_bg_color = SURFACE_SUNKEN;
    v.text_edit_bg_color = Some(SURFACE_SUNKEN);
    v.code_bg_color = SURFACE_SUNKEN;
    v.hyperlink_color = TEXT;
    v.selection.bg_fill = TEXT.gamma_multiply(0.28);
    v.selection.stroke = Stroke::new(STROKE, TEXT);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = SURFACE_1;
    w.noninteractive.weak_bg_fill = SURFACE_1;
    w.noninteractive.bg_stroke = Stroke::new(STROKE, BORDER);
    w.noninteractive.fg_stroke = Stroke::new(STROKE, TEXT_MUTED);

    // Flat buttons: transparent at rest.
    w.inactive.bg_fill = Color32::TRANSPARENT;
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(STROKE, TEXT_MUTED);

    w.hovered.bg_fill = HOVER;
    w.hovered.weak_bg_fill = HOVER;
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(STROKE, TEXT);

    w.active.bg_fill = PRESSED;
    w.active.weak_bg_fill = PRESSED;
    w.active.bg_stroke = Stroke::new(STROKE, TEXT);
    w.active.fg_stroke = Stroke::new(STROKE, TEXT);

    w.open.bg_fill = SURFACE_2;
    w.open.weak_bg_fill = SURFACE_2;
    w.open.bg_stroke = Stroke::NONE;
    w.open.fg_stroke = Stroke::new(STROKE, TEXT);

    for wv in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        wv.corner_radius = CornerRadius::same(RADIUS_CTRL);
        wv.expansion = 0.0;
    }

    // Scrollbars
    v.widgets.noninteractive.bg_fill = SURFACE_1;
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal cmap lookup (formats 4 and 12) so the test needs no font crate.
    fn font_has(font: &[u8], c: u32) -> bool {
        let u16_at = |o: usize| u16::from_be_bytes([font[o], font[o + 1]]) as usize;
        let u32_at = |o: usize| u32::from_be_bytes([font[o], font[o + 1], font[o + 2], font[o + 3]]) as usize;
        let cmap = (0..u16_at(4))
            .map(|i| 12 + i * 16)
            .find(|&r| &font[r..r + 4] == b"cmap")
            .map(|r| u32_at(r + 8))
            .expect("cmap table");
        (0..u16_at(cmap + 2)).any(|i| {
            let sub = cmap + u32_at(cmap + 4 + i * 8 + 4);
            match u16_at(sub) {
                12 => (0..u32_at(sub + 12)).any(|g| {
                    let o = sub + 16 + g * 12;
                    (u32_at(o)..=u32_at(o + 4)).contains(&(c as usize))
                }),
                4 => {
                    let segs = u16_at(sub + 6) / 2;
                    let (end, start) = (sub + 14, sub + 16 + segs * 2);
                    (0..segs).any(|s| {
                        let (e, st) = (u16_at(end + s * 2), u16_at(start + s * 2));
                        let range_pos = start + segs * 4 + s * 2;
                        let (delta, range) = (u16_at(start + segs * 2 + s * 2), u16_at(range_pos));
                        if !(st..=e).contains(&(c as usize)) {
                            return false;
                        }
                        if range == 0 {
                            return (c as usize + delta) & 0xFFFF != 0;
                        }
                        u16_at(range_pos + range + 2 * (c as usize - st)) != 0
                    })
                }
                _ => false,
            }
        })
    }

    #[test]
    fn text_and_dim_contrast_on_bg() {
        assert!(
            contrast_ratio(TEXT, BG) >= 7.0,
            "text on bg {}",
            contrast_ratio(TEXT, BG)
        );
        assert!(
            contrast_ratio(TEXT_MUTED, BG) >= 4.5,
            "dim on bg {}",
            contrast_ratio(TEXT_MUTED, BG)
        );
        assert_eq!(ACCENT, NEEDS);
        assert_eq!(WAITING, NEEDS);
    }

    #[test]
    fn popup_open_moves_rigidly_then_stops() {
        assert_eq!(popup_open_motion(0.0, 4.0, false), (0.0, 4.0, true), "starts 4 px low, invisible");
        assert_eq!(popup_open_motion(0.0, -4.0, false), (0.0, -4.0, true), "footer popups start 4 px high");
        let (o, dy, running) = popup_open_motion(0.06, 4.0, false);
        assert!(running && o > 0.5 && dy > 0.0 && dy < 2.0);
        assert_eq!(popup_open_motion(POPUP_OPEN_SEC, 4.0, false), (1.0, 0.0, false), "settled: no repaint");
        assert_eq!(popup_open_motion(0.0, -4.0, true), (1.0, 0.0, false), "reduced motion snaps");
    }

    #[test]
    fn popup_open_start_survives_seconds_but_restarts_after_a_frame_gap() {
        // Popup stays open for seconds: consecutive frames keep the start, so the
        // fade does not restart (and flash) every second.
        assert_eq!(popup_open_start(Some((10.0, 100)), 15.0, 101), (10.0, 101));
        assert_eq!(popup_open_start(Some((10.0, 101)), 15.0, 101), (10.0, 101));
        // Frames ran without this popup (it was closed): reopening restarts the fade.
        assert_eq!(popup_open_start(Some((10.0, 100)), 15.0, 500), (15.0, 500));
        assert_eq!(popup_open_start(None, 15.0, 7), (15.0, 7));
    }

    #[test]
    fn hack_at_12px_scale_1_uses_the_font_line_not_an_extra_1_2() {
        set_line_height(1.0);
        // Hack hhea (egui's line metrics): advance 1233, ascent 1901, descent 483, gap 0, upem 2048.
        let m = FontLineMetrics {
            advance: 1233.0 * 12.0 / 2048.0,
            ascent: 1901.0 * 12.0 / 2048.0,
            descent: 483.0 * 12.0 / 2048.0,
            line_gap: 0.0,
        };
        let (w, h) = cell_size_px(m, 1.0);
        assert!((w - 7.224_609_4).abs() < 1e-4, "real advance, not ceiled: {w}");
        assert!(w <= m.advance + 1.0);
        assert_eq!(h, 14.0, "round(ascent+descent) = 14; a zero gap adds nothing");
        let (w2, h2) = cell_size_px(m, 2.0);
        assert_eq!(w2, w, "dpi must not scale an advance already in points");
        assert_eq!(h2, 14.0);
        let mut gapped = m;
        gapped.line_gap = 4.0;
        assert_eq!(cell_size_px(gapped, 1.0).1, h, "a positive line gap is not extra leading");
        // Glyph top on the row top. A taller row must not centre it downward.
        let top = glyph_top_offset(h, m.ascent, m.descent, m.ascent, 1.0);
        assert_eq!(top, 0.0, "glyph top on the row top, not centred; got {top}");
        assert_eq!(
            glyph_top_offset(h + 8.0, m.ascent, m.descent, m.ascent, 1.0),
            top,
            "a taller row must not push the glyph down"
        );
        let lower = glyph_top_offset(h, m.ascent, m.descent, m.ascent + 3.0, 1.0);
        assert!(
            (lower - (-3.0)).abs() < 1e-4,
            "egui leading above the ascent is pulled up, got {lower}"
        );
    }

    #[test]
    fn hack_cell_uses_the_typo_box_and_shifts_the_galley_up_to_it() {
        set_line_height(1.0);
        // Hack OS/2 typo is the em (1556+492=2048). hhea (1901+483) leaves empty space above caps.
        let (a, d) = pick_line_box(1901.0, 483.0, 1556.0, 492.0).unwrap();
        assert_eq!((a, d), (1556.0, 492.0));
        let m = FontLineMetrics {
            advance: 1233.0 * 12.0 / 2048.0,
            ascent: a * 12.0 / 2048.0,
            descent: d * 12.0 / 2048.0,
            line_gap: 410.0 * 12.0 / 2048.0,
        };
        assert_eq!(cell_size_px(m, 1.0).1, 12.0, "round(ascent+descent)=12, not hhea 14");
        let (_, h15) = cell_size_px(m, 1.5);
        let sum = m.ascent + m.descent;
        assert_eq!(h15, (sum * 1.5).round() / 1.5, "pixel-snapped, not a second dpi scale");
        // egui still baselines on hhea ascent; pull the galley up so the typo top is the row top.
        let hhea_ascent = 1901.0 * 12.0 / 2048.0;
        let offset = glyph_top_offset(12.0, m.ascent, m.descent, hhea_ascent, 1.0);
        assert_eq!(offset, (m.ascent - hhea_ascent).round(), "got {offset}");
        assert!(offset < 0.0);
        assert!(pick_line_box(1901.0, 483.0, 0.0, 0.0).unwrap().0 == 1901.0);
    }

    #[test]
    fn symbols_font_has_the_missing_glyphs_and_is_last_in_every_text_chain() {
        let font = include_bytes!("../assets/fonts/ankar-symbols.ttf");
        for c in (0x2800..=0x28FF).chain([0x2B1D, 0x21BB, 0x25CF]) {
            assert!(font_has(font, c), "U+{c:04X} missing from ankar-symbols.ttf");
        }
        assert!(!font_has(font, 0x41), "the lookup is not a constant true");
        let fonts = font_definitions();
        for family in [
            FontFamily::Proportional,
            FontFamily::Monospace,
            FontFamily::Name(FONT_MEDIUM.into()),
        ] {
            let chain = &fonts.families[&family];
            assert_eq!(chain.last().map(String::as_str), Some("AnkarSymbols"), "{family:?}");
            assert!(fonts.font_data.contains_key("AnkarSymbols"));
        }
    }

    #[test]
    fn idle_chain_drops_ubuntu_and_ascii_does_not_open_segoe() {
        let fonts = font_definitions();
        assert!(!fonts.font_data.contains_key("Ubuntu-Light"));
        assert!(!fonts.font_data.contains_key("SegoeSymbols"));
        for chain in fonts.families.values() {
            assert!(!chain.iter().any(|name| name == "Ubuntu-Light"));
        }
        let request = egui::FallbackRequest {
            cluster: "A",
            family: &FontFamily::Monospace,
        };
        assert!(segoe_fallback(&request).is_none());
    }
}