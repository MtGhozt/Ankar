//! Agent usage panel — layout matched to midudev's stats mockup (egui Painter only).

use super::charts;
use super::format::{
    format_active_time_dm, format_hours_short, format_pct_delta, format_tokens, format_with_commas,
};
use crate::dotmatrix;
use super::loader::{StatsLoader, StatsRange};
use super::{tables, AgentFilter, StatsSnapshot};
use crate::config::Config;
use crate::i18n::{self, t, Key, Language};
use crate::logos::LogoAtlas;
pub(super) use crate::ui_theme::{
    BORDER as CARD_BORDER, TEXT, TEXT as BAR_OUT, TEXT_FAINT as BAR_IN, TEXT_MUTED as MUTED,
};
use crate::ui_theme;
use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Rect, RichText, Sense, Stroke,
    TextWrapMode, Ui, Vec2,
};
use std::sync::mpsc::{self, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const BG: Color32 = ui_theme::BG;
const CARD_BG: Color32 = ui_theme::BG;
const SEG_BG: Color32 = ui_theme::BG;
const BADGE_POS_FG: Color32 = ui_theme::TEXT;
const BADGE_POS_BG: Color32 = ui_theme::BG;
const BADGE_NEG_FG: Color32 = ui_theme::TEXT_MUTED;
const BADGE_NEG_BG: Color32 = ui_theme::BG;
const PILL_ACTIVE_BG: Color32 = ui_theme::TEXT;
const PILL_ACTIVE_FG: Color32 = ui_theme::BG;
const STATS_TITLE_DOT_PX: f32 = 3.2;
const STATS_SECTION_DOT_PX: f32 = 2.35;
const STATS_VALUE_DOT_PX: f32 = 3.0;
pub struct StatsPanel {
    pub open: bool,
    pub range: StatsRange,
    loader: StatsLoader,
    snapshot: Option<StatsSnapshot>,
    filter_agent: Option<AgentFilter>,
    models_expanded: bool,
    /// Opened this frame: the app moves the pane to the active tab and closes the other panes.
    pub just_opened: bool,
    /// Last click landed in the pane: Esc closes it instead of reaching the terminal.
    pub focused: bool,
    ram_mb: u32,
    ram_consoles: u32,
    ram_last: Instant,
    ram_rx: Option<mpsc::Receiver<(u32, u32)>>,
    pub shot_scroll_y: f32,
}

impl StatsPanel {
    pub fn new(ankar: Arc<Mutex<super::AnkarStatsStore>>) -> Self {
        Self {
            open: false,
            range: StatsRange::Days30,
            loader: StatsLoader::new(ankar),
            snapshot: None,
            filter_agent: None,
            models_expanded: false,
            just_opened: false,
            focused: false,
            ram_mb: 0,
            ram_consoles: 0,
            ram_last: Instant::now(),
            ram_rx: None,
            shot_scroll_y: 0.0,
        }
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open = true;
            self.just_opened = true;
            self.focused = true;
            self.loader.request(self.range, None, false);
            self.ram_last = Instant::now() - Duration::from_secs(2);
        }
    }

    /// Loads synthetic sample data for dev screenshot captures without touching real agent files.
    pub(crate) fn load_sample_snapshot(&mut self) {
        self.open = true;
        self.just_opened = true;
        self.focused = true;
        self.range = StatsRange::Days30;
        self.filter_agent = None;
        self.models_expanded = false;
        self.snapshot = Some(sample_snapshot());
    }

    /// Close and free the snapshot and loader cache.
    pub fn close(&mut self) {
        self.open = false;
        self.just_opened = false;
        self.focused = false;
        self.snapshot = None;
        self.loader.clear_cache();
        self.filter_agent = None;
        self.models_expanded = false;
        self.ram_rx = None;
        self.ram_mb = 0;
        self.ram_consoles = 0;
    }

    fn tick_ram(&mut self) {
        if let Some(rx) = &self.ram_rx {
            match rx.try_recv() {
                Ok((mb, consoles)) => {
                    self.ram_mb = mb;
                    self.ram_consoles = consoles;
                    self.ram_last = Instant::now();
                    self.ram_rx = None;
                }
                Err(TryRecvError::Disconnected) => self.ram_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.ram_rx.is_some() || self.ram_last.elapsed() < Duration::from_secs(2) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.ram_rx = Some(rx);
        let pid = std::process::id();
        thread::spawn(move || {
            let mb = crate::procs::private_bytes_mb().unwrap_or(0);
            let procs = crate::procs::snapshot();
            let consoles = crate::procs::openconsole_child_count(pid, &procs);
            let _ = tx.send((mb, consoles));
        });
    }

    /// Esc: clears the agent filter first, else closes. Returns true when it closed.
    pub fn esc(&mut self) -> bool {
        if self.filter_agent.take().is_some() {
            self.models_expanded = false;
            self.loader.request(self.range, None, false);
            return false;
        }
        self.close();
        true
    }

    /// Draws the pane into `rect`. Returns true when the user closed it (`esc` chip).
    pub fn draw_pane(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        config: &Config,
        logos: &mut LogoAtlas,
    ) -> bool {
        if !self.open {
            return false;
        }
        self.tick_ram();
        if let Some(snap) = self.loader.poll() {
            #[cfg(debug_assertions)]
            {
                static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if !ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    crate::procs::memlog("stats open");
                }
            }
            self.snapshot = Some(snap);
        }
        if self.snapshot.is_none() {
            self.snapshot = self.loader.cached().cloned();
        }
        if self.loader.is_loading() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }

        // A focusable background keeps egui's keyboard focus off the terminal while we have it.
        let id = ui.scope_id().with("stats_pane");
        ui.interact(rect, id, Sense::click().union(Sense::focusable_noninteractive()));
        if let Some(p) = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()) {
            self.focused = rect.contains(p);
        }
        if self.focused {
            ui.memory_mut(|m| m.request_focus(id));
        }
        ui.painter().rect_filled(rect, 0.0, BG);

        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(22.0)));
        inner.set_clip_rect(rect.intersect(ui.clip_rect()));
        let mut close = false;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("stats_page")
            .auto_shrink([false, false]);
        if self.shot_scroll_y > 0.0 {
            scroll = scroll.vertical_scroll_offset(self.shot_scroll_y);
        }
        scroll.show(&mut inner, |ui| {
            close = self.draw_contents(ui, config, logos);
        });
        if close {
            self.close();
        }
        close
    }

    /// Page content. Returns true when the `esc` chip was clicked.
    fn draw_contents(&mut self, ui: &mut Ui, config: &Config, logos: &mut LogoAtlas) -> bool {
        let mut close = false;

        // One width for the whole page. A non-finite value would center content at infinity.
        let mut outer_w = ui.available_width();
        if !outer_w.is_finite() || outer_w < 0.0 {
            outer_w = CONTENT_MAX_W;
        }
        let plan = stats_layout(outer_w);
        let content_w = plan.content_w;
        let stack_header = plan.tier == LayoutTier::Narrow;
        let leaf_spacing = ui.spacing().item_spacing;

        let draw_page = |ui: &mut Ui| {
            let missing = self.snapshot.is_none();
            let loading = missing || self.loader.is_loading();
            let range = self.range;
            let lang = config.language;
            let snap = self.snapshot.clone().unwrap_or(StatsSnapshot {
                range,
                ..StatsSnapshot::default()
            });
            let sub = if missing {
                range.label(config.language).to_string()
            } else {
                range_subtitle(config.language, &snap.range_label)
            };
            close = draw_header(self, ui, content_w, stack_header, leaf_spacing, &sub, config.language);
            ui.add_space(12.0);
            draw_kpi_row(
                ui,
                if missing { None } else { Some(&snap) },
                missing,
                range,
                plan,
                leaf_spacing,
                config.language,
            );
            if !missing {
                if let Some(note) = super::excluded_tokens_note(&snap, lang) {
                    ui.add_space(6.0);
                    ui.label(RichText::new(note).size(11.0).color(MUTED));
                }
            }
            ui.add_space(14.0);

            // No snapshot yet: `snap` is an empty skeleton, never a blank page.
            let chart_min_h = [
                charts::tokens_card_min_h(),
                charts::heatmap_card_min_h((plan.columns[1] - BOX_PAD).max(0.0)),
            ];
            boxes(
                ui,
                chart_min_h,
                plan.columns,
                20,
                leaf_spacing,
                |ui, w| charts::draw_tokens_by_day(ui, &snap, w, lang, missing),
                |ui, w| charts::draw_heatmap(ui, &snap, w, lang, missing),
            );

            ui.add_space(14.0);

            // Bottom: models + agents. A click on an agent row refilters the whole page.
            let filter_before = self.filter_agent.clone();
            let filter = &mut self.filter_agent;
            let models_expanded = &mut self.models_expanded;
            let logos_cell = std::cell::RefCell::new(logos);
            boxes(
                ui,
                [180.0, 180.0],
                plan.columns,
                21,
                leaf_spacing,
                |ui, w| {
                    tables::draw_models(
                        ui,
                        &snap,
                        models_expanded,
                        config,
                        &mut logos_cell.borrow_mut(),
                        w,
                        lang,
                        loading,
                    )
                },
                |ui, w| {
                    tables::draw_agents(
                        ui,
                        &snap,
                        filter,
                        config,
                        &mut logos_cell.borrow_mut(),
                        w,
                        loading,
                    )
                },
            );
            if self.filter_agent != filter_before {
                self.models_expanded = false;
                self.loader.request(self.range, self.filter_agent.clone(), false);
            }

            ui.add_space(8.0);
            for w in &snap.warnings {
                ui.label(RichText::new(w).size(11.0).color(MUTED));
            }
            let ago = snap.computed_at.elapsed().map_or(0, |d| d.as_secs());
            ui.label(
                RichText::new(t(config.language, Key::Privacy))
                    .size(11.0)
                    .color(MUTED),
            )
            .on_hover_text(i18n::fill(config.language, Key::UpdatedAgo, "{n}", &ago.to_string()));
            ui.label(
                RichText::new(format!(
                    "Ankar: {} MB private · {} console hosts",
                    self.ram_mb, self.ram_consoles,
                ))
                .size(11.0)
                .color(MUTED),
            );
            ui.label(
                RichText::new(format!("Ankar {}", env!("CARGO_PKG_VERSION")))
                    .size(11.0)
                    .color(MUTED),
            );
            ui.add_space(24.0);
        };

        // Pin the scroll content to this viewport width, then draw in a centered column.
        // Adopting a child's min_rect that grew past `outer_w` is what clipped AGENTS.
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.allocate_exact_size(Vec2::new(outer_w, 0.0), Sense::hover());
        let origin = ui.cursor().min;
        let side = ((outer_w - content_w) * 0.5).max(0.0);
        let col_rect = Rect::from_min_size(
            egui::pos2(origin.x + side, origin.y),
            Vec2::new(content_w, 100_000.0),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt("stats_col")
                .max_rect(col_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_width(content_w);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                draw_page(ui);
            },
        );
        close
    }
}

/// Content caps at this width and centers in a wider pane.
const CONTENT_MAX_W: f32 = 1100.0;
/// Four KPI columns and paired chart/table columns at or above this width.
const BREAK_WIDE: f32 = 900.0;
/// Two KPI columns; header title and range selector stack below this width.
const BREAK_MEDIUM: f32 = 600.0;
/// Minimum stats pane width when dragging the split (see `app.rs`).
pub(crate) const STATS_PANE_MIN_W: f32 = 420.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutTier {
    Wide,
    Medium,
    Narrow,
}

/// Breakpoint and the widths of the KPI cards and the two lower cards.
#[derive(Clone, Copy, Debug)]
struct StatsLayout {
    tier: LayoutTier,
    content_w: f32,
    cols: usize,
    card_w: f32,
    /// Lower cards: side by side on Wide, each full `content_w` when stacked.
    columns: [f32; 2],
}

fn stats_layout(outer_w: f32) -> StatsLayout {
    let outer_w = if outer_w.is_finite() {
        outer_w.max(0.0)
    } else {
        CONTENT_MAX_W
    };
    let content_w = outer_w.min(CONTENT_MAX_W);
    let tier = layout_tier(content_w);
    let cols = match tier {
        LayoutTier::Wide => 4,
        LayoutTier::Medium => 2,
        LayoutTier::Narrow => 1,
    };
    let card_w = if cols == 1 {
        content_w
    } else {
        (content_w - KPI_GAP * (cols - 1) as f32) / cols as f32
    };
    let columns = if tier == LayoutTier::Wide {
        let left = (content_w - GAP) * 0.58;
        [left, content_w - GAP - left]
    } else {
        [content_w, content_w]
    };
    StatsLayout {
        tier,
        content_w,
        cols,
        card_w,
        columns,
    }
}

fn layout_tier(content_w: f32) -> LayoutTier {
    if content_w >= BREAK_WIDE {
        LayoutTier::Wide
    } else if content_w >= BREAK_MEDIUM {
        LayoutTier::Medium
    } else {
        LayoutTier::Narrow
    }
}
const GAP: f32 = 12.0;
const KPI_GAP: f32 = 11.0;
const KPI_H: f32 = 92.0;
/// Inner margin (2 x 12) plus the 1 px stroke on both sides of a box.
const BOX_PAD: f32 = 26.0;

fn dotmatrix_fits(text: &str, dot_px: f32) -> bool {
    dotmatrix::measure(text, dot_px).y >= 16.0
        && text
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || ":.,-/%+!? ".contains(c))
}

fn paint_dotmatrix_upper(painter: &egui::Painter, pos: egui::Pos2, text: &str, dot_px: f32, color: Color32) {
    let upper: String = text.chars().map(|c| c.to_ascii_uppercase()).collect();
    dotmatrix::paint(painter, pos, &upper, dot_px, color);
}

/// Title on the left, `right` on the right, inside `width`. Does not use `ui.horizontal`.
pub(super) fn title_row(ui: &mut Ui, width: f32, title: &str, right: &str) {
    let title_h = dotmatrix::measure(title, STATS_SECTION_DOT_PX)
        .y
        .max(16.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width.max(0.0), title_h), Sense::hover());
    let painter = ui.painter();
    if dotmatrix_fits(title, STATS_SECTION_DOT_PX) {
        paint_dotmatrix_upper(painter, rect.left_top(), title, STATS_SECTION_DOT_PX, TEXT);
    } else {
        painter.text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(11.0),
            TEXT,
        );
    }
    if !right.is_empty() {
        painter.text(
            rect.right_center(),
            Align2::RIGHT_CENTER,
            right,
            FontId::proportional(11.0),
            MUTED,
        );
    }
}

/// One row of fixed-width cells. `left_to_right(Min)` so the row stays as tall as its
/// contents — `ui.horizontal` is centered and would grow to the viewport height.
fn place_row(
    ui: &mut Ui,
    salt: usize,
    widths: &[f32],
    gap: f32,
    leaf_spacing: Vec2,
    mut add: impl FnMut(&mut Ui, f32, usize),
) {
    if widths.is_empty() {
        return;
    }
    let total = widths.iter().sum::<f32>() + gap * (widths.len() - 1) as f32;
    let max_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(total.max(0.0), 100_000.0));
    ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt(("stats_row", salt))
            .max_rect(max_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Min)),
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (i, w) in widths.iter().copied().enumerate() {
                if i > 0 {
                    ui.add_space(gap);
                }
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .id_salt(("stats_cell", salt, i))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing = leaf_spacing;
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                        add(ui, w, i);
                    },
                );
            }
        },
    );
}

fn range_strip_width(ui: &Ui, lang: Language) -> f32 {
    let font = FontId::proportional(12.0);
    let pill_pad = 16.0;
    let labels: f32 = StatsRange::all()
        .iter()
        .map(|r| {
            ui.fonts_mut(|f| {
                f.layout_no_wrap(r.label(lang).to_owned(), font.clone(), Color32::WHITE)
                    .size()
                    .x
            })
        })
        .sum();
    labels + pill_pad * StatsRange::all().len() as f32 + 4.0
}

/// Loader stores the English subtitle. Map the known shapes so a language switch is immediate.
fn range_subtitle(lang: Language, label: &str) -> String {
    if label == "all time" {
        return t(lang, Key::AllTime).to_string();
    }
    if label == "today" {
        return StatsRange::Today.label(lang).to_string();
    }
    if let Some(start) = label.strip_suffix(" — today") {
        return format!("{start} — {}", t(lang, Key::Today));
    }
    match label {
        "7 days" => t(lang, Key::Days7).to_string(),
        "30 days" => t(lang, Key::Days30).to_string(),
        "90 days" => t(lang, Key::Days90).to_string(),
        "All" => t(lang, Key::All).to_string(),
        _ => label.to_string(),
    }
}

fn paint_stats_close(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(1.4, color);
    let d = |x: f32, y: f32| c + Vec2::new(x, y);
    p.line_segment([d(-5.0, -5.0), d(5.0, 5.0)], s);
    p.line_segment([d(-5.0, 5.0), d(5.0, -5.0)], s);
}

fn header_controls(panel: &mut StatsPanel, ui: &mut Ui, lang: Language) -> bool {
    let mut close = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let (close_rect, close_resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
        if close_resp.hovered() {
            ui.painter().rect_filled(
                close_rect,
                CornerRadius::same(ui_theme::RADIUS_PILL),
                ui_theme::HOVER,
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        paint_stats_close(ui.painter(), close_rect.center(), MUTED);
        close = close_resp.clicked();
        close_resp.on_hover_text(t(lang, Key::CloseEsc));
        ui.add_space(18.0);
        let strip_w = range_strip_width(ui, lang);
        ui.allocate_ui(Vec2::new(strip_w, 22.0), |ui| {
            ui.set_min_width(strip_w);
            Frame::NONE
                .fill(SEG_BG)
                .stroke(Stroke::new(ui_theme::STROKE, ui_theme::BORDER))
                .corner_radius(CornerRadius::same(ui_theme::RADIUS_PILL))
                .inner_margin(Margin::symmetric(2, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
                        // Parent header is right-to-left; rev so Today stays leftmost.
                        for r in StatsRange::all().into_iter().rev() {
                            let active = panel.range == r;
                            let resp = Frame::NONE
                                .fill(if active {
                                    PILL_ACTIVE_BG
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .corner_radius(CornerRadius::same(ui_theme::RADIUS_PILL))
                                .inner_margin(Margin::symmetric(8, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(r.label(lang))
                                            .size(12.0)
                                            .color(if active { PILL_ACTIVE_FG } else { MUTED }),
                                    );
                                })
                                .response
                                .interact(Sense::click());
                            if resp.hovered() {
                                ui.ctx()
                                    .set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() && panel.range != r {
                                panel.range = r;
                                panel.models_expanded = false;
                                panel.loader.request(r, panel.filter_agent.clone(), false);
                            }
                        }
                    });
                });
        });
        if panel.filter_agent.is_some() {
            ui.add_space(8.0);
            let clear = egui::Button::new(RichText::new(format!("× {}", t(lang, Key::ClearFilter))).size(11.0).color(MUTED)).frame(false);
            let clear_resp = ui.add(clear);
            if clear_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if clear_resp.clicked() {
                panel.filter_agent = None;
                panel.models_expanded = false;
                panel.loader.request(panel.range, None, false);
            }
        }
    });
    close
}

fn draw_header(
    panel: &mut StatsPanel,
    ui: &mut Ui,
    width: f32,
    stack: bool,
    leaf_spacing: Vec2,
    sub: &str,
    lang: Language,
) -> bool {
    let title_line = dotmatrix::measure("AGENT USAGE", STATS_TITLE_DOT_PX).y;
    let header_h = if stack {
        title_line + 40.0
    } else {
        title_line.max(34.0)
    };
    let header_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(width, header_h));
    let mut close = false;
    ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt("stats_header")
            .max_rect(header_rect)
            .layout(if stack {
                egui::Layout::top_down(egui::Align::Min)
            } else {
                egui::Layout::left_to_right(egui::Align::Min)
            }),
        |ui| {
            ui.spacing_mut().item_spacing = leaf_spacing;
            let mut titles = |ui: &mut Ui| {
                let main = t(lang, Key::AgentUsage).to_uppercase();
                let (title_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), title_line), Sense::hover());
                paint_dotmatrix_upper(ui.painter(), title_rect.left_top(), &main, STATS_TITLE_DOT_PX, TEXT);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(sub).size(11.0).color(MUTED));
                    if ui
                        .add(egui::Button::new(RichText::new("↻").size(12.0).color(MUTED)).frame(false))
                        .on_hover_text(t(lang, Key::Refresh))
                        .clicked()
                    {
                        panel.loader.request(panel.range, panel.filter_agent.clone(), true);
                    }
                });
            };
            if stack {
                ui.set_width(width);
                titles(ui);
                ui.add_space(6.0);
                let ctrl = Rect::from_min_size(ui.cursor().min, Vec2::new(width, 30.0));
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .id_salt("stats_controls")
                        .max_rect(ctrl)
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    |ui| close = header_controls(panel, ui, lang),
                );
            } else {
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .id_salt("stats_title")
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| {
                        ui.set_max_width((width * 0.46).max(120.0));
                        titles(ui);
                    },
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .id_salt("stats_controls")
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    |ui| close = header_controls(panel, ui, lang),
                );
            }
        },
    );
    close
}

fn draw_kpi_row(
    ui: &mut Ui,
    snap: Option<&StatsSnapshot>,
    first_load: bool,
    range: StatsRange,
    plan: StatsLayout,
    leaf_spacing: Vec2,
    lang: Language,
) {
    let cols = plan.cols;
    let widths = [plan.card_w; 4];
    for row in 0..4 / cols {
        if row > 0 {
            ui.add_space(KPI_GAP);
        }
        place_row(ui, row, &widths[..cols], KPI_GAP, leaf_spacing, |ui, w, i| {
            draw_metric(ui, snap, first_load, range, row * cols + i, w, lang);
        });
    }
}

/// Card `i` of the top row.
fn draw_metric(
    ui: &mut Ui,
    snap: Option<&StatsSnapshot>,
    first_load: bool,
    _range: StatsRange,
    i: usize,
    w: f32,
    lang: Language,
) {
    let (title, value, delta, sub, tip, tick_ring, tick_minute, value_muted) = match (i, snap) {
        (0, Some(snap)) if !super::tokens_known(snap) => {
            let msg = t(lang, Key::StatsTokensUnavailable);
            (
                t(lang, Key::InputTokens),
                msg.into(),
                None,
                String::new(),
                msg.into(),
                false,
                0,
                true,
            )
        }
        (1, Some(snap)) if !super::tokens_known(snap) => {
            let msg = t(lang, Key::StatsTokensUnavailable);
            (
                t(lang, Key::OutputTokens),
                msg.into(),
                None,
                String::new(),
                msg.into(),
                false,
                0,
                true,
            )
        }
        (0, Some(snap)) => (
            t(lang, Key::InputTokens),
            format_tokens(snap.tokens.input),
            snap.delta_input_pct,
            cache_subtext(snap, lang),
            format!(
                "reasoning {} · cache read {} · write {}",
                format_tokens(snap.tokens.reasoning),
                format_tokens(snap.tokens.cache_read),
                format_tokens(snap.tokens.cache_write)
            ),
            false,
            0,
            false,
        ),
        (1, Some(snap)) => (
            t(lang, Key::OutputTokens),
            format_tokens(snap.tokens.output),
            snap.delta_output_pct,
            i18n::fill(
                lang,
                Key::StatsPerTurn,
                "{n}",
                &format_tokens(snap.tokens.output.checked_div(snap.steps).unwrap_or(0)),
            ),
            t(lang, Key::StatsOutputTokensTip).into(),
            false,
            0,
            false,
        ),
        (2, Some(snap)) => (
            t(lang, Key::Tasks),
            format_with_commas(snap.sessions.saturating_add(snap.ankar_starts)),
            snap.delta_tasks_pct,
            i18n::fill(
                lang,
                Key::StatsTurns,
                "{n}",
                &format_with_commas(snap.steps),
            ),
            i18n::fill_many(
                lang,
                Key::StatsTasksTip,
                &[
                    ("{sessions}", &snap.sessions.to_string()),
                    ("{starts}", &snap.ankar_starts.to_string()),
                ],
            ),
            false,
            0,
            false,
        ),
        (_, Some(snap)) => {
            let secs = super::summed_busy_secs(&snap.agents);
            (
                t(lang, Key::AgentTime),
                format_active_time_dm(secs),
                snap.delta_hours_pct,
                agent_count_label(lang, snap.agents.len()),
                i18n::fill_many(
                    lang,
                    Key::StatsAgentTimeTip,
                    &[
                        ("{ankar}", &format_hours_short(snap.ankar_busy_secs)),
                        ("{opencode}", &format!("{:.1}", snap.opencode_hours)),
                        ("{cursor}", &format!("{:.1}", snap.cursor_hours)),
                    ],
                ),
                true,
                ((secs / 60) % 60) as u32,
                false,
            )
        }
        _ => (
            match i {
                0 => t(lang, Key::InputTokens),
                1 => t(lang, Key::OutputTokens),
                2 => t(lang, Key::Tasks),
                _ => t(lang, Key::AgentTime),
            },
            if first_load {
                t(lang, Key::StatsLoading).into()
            } else {
                "—".into()
            },
            None,
            String::new(),
            String::new(),
            false,
            0,
            true,
        ),
    };
    metric_card(
        ui,
        w,
        &value,
        delta,
        &sub,
        title,
        &tip,
        tick_ring,
        tick_minute,
        value_muted,
    );
}

/// Two bordered boxes. Equal `columns` stack; unequal columns sit on one row.
fn boxes(
    ui: &mut Ui,
    min_h: [f32; 2],
    columns: [f32; 2],
    salt: usize,
    leaf_spacing: Vec2,
    left: impl FnOnce(&mut Ui, f32),
    right: impl FnOnce(&mut Ui, f32),
) {
    if columns[0] != columns[1] {
        let mut left = Some(left);
        let mut right = Some(right);
        place_row(ui, salt, &columns, GAP, leaf_spacing, |ui, w, i| {
            if i == 0 {
                if let Some(add) = left.take() {
                    boxed(ui, w, min_h[0], add);
                }
            } else if let Some(add) = right.take() {
                boxed(ui, w, min_h[1], add);
            }
        });
        return;
    }
    boxed(ui, columns[0], min_h[0], left);
    ui.add_space(GAP);
    boxed(ui, columns[1], min_h[1], right);
}

/// A bordered box `outer_w` wide in total; `add` receives the inner content width.
fn boxed(ui: &mut Ui, outer_w: f32, min_h: f32, add: impl FnOnce(&mut Ui, f32)) {
    let inner_w = (outer_w - BOX_PAD).max(0.0);
    Frame::NONE
        .fill(CARD_BG)
        .stroke(Stroke::new(1.0, CARD_BORDER))
        .corner_radius(CornerRadius::same(ui_theme::RADIUS_CARD))
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new(inner_w, min_h));
            ui.set_max_width(inner_w);
            add(ui, inner_w);
        });
}

#[allow(clippy::too_many_arguments)]
fn metric_card(
    ui: &mut Ui,
    width: f32,
    value: &str,
    delta: Option<f64>,
    sub: &str,
    title: &str,
    tip: &str,
    tick_ring: bool,
    tick_minute: u32,
    value_loading: bool,
) {
    let (card, response) = ui.allocate_exact_size(Vec2::new(width, KPI_H), Sense::hover());
    let mut title_right = card.right() - 12.0;
    let badge = format_pct_delta(delta).zip(delta_badge_colors(delta));
    let badge_rect = badge.as_ref().map(|(label, _)| {
        let pad_x = 6.0;
        let bw = label.chars().count() as f32 * 6.5 + pad_x * 2.0;
        title_right -= bw + 4.0;
        let bh = 15.0 + 4.0;
        Rect::from_min_max(
            egui::pos2(card.right() - 12.0 - bw, card.top() + 12.0),
            egui::pos2(card.right() - 12.0, card.top() + 12.0 + bh),
        )
    });
    {
        let painter = ui.painter();
        painter.rect_filled(card, CornerRadius::same(ui_theme::RADIUS_CARD), CARD_BG);
        painter.rect_stroke(
            card,
            CornerRadius::same(ui_theme::RADIUS_CARD),
            Stroke::new(1.0, CARD_BORDER),
            egui::StrokeKind::Inside,
        );
        if let (Some((label, (bg, fg))), Some(badge_rect)) = (&badge, badge_rect) {
            painter.rect(
                badge_rect,
                CornerRadius::same(ui_theme::RADIUS_PILL),
                *bg,
                Stroke::new(1.0, ui_theme::BORDER),
                egui::StrokeKind::Inside,
            );
            painter.text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(11.0),
                *fg,
            );
        }
    }
    let title_rect = Rect::from_min_max(
        egui::pos2(card.left() + 12.0, card.top() + 12.0),
        egui::pos2(title_right, card.top() + 28.0),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(title_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.add(
                egui::Label::new(RichText::new(title).size(11.0).color(MUTED)).truncate(),
            );
        },
    );
    let painter = ui.painter();
    let value_top = card.top() + 30.0;
    if value_loading {
        painter.text(
            egui::pos2(card.left() + 12.0, value_top),
            Align2::LEFT_TOP,
            value,
            FontId::proportional(13.0),
            MUTED,
        );
    } else if dotmatrix_fits(value, STATS_VALUE_DOT_PX) {
        paint_dotmatrix_upper(
            painter,
            egui::pos2(card.left() + 12.0, value_top),
            value,
            STATS_VALUE_DOT_PX,
            TEXT,
        );
    } else {
        painter.text(
            egui::pos2(card.left() + 12.0, value_top),
            Align2::LEFT_TOP,
            value,
            FontId::proportional(22.0),
            TEXT,
        );
    }
    painter.text(
        egui::pos2(card.left() + 12.0, card.top() + 58.0),
        Align2::LEFT_TOP,
        sub,
        FontId::proportional(11.0),
        MUTED,
    );
    if tick_ring {
        let mut ring_r = 22.0f32.min((card.height() - 24.0) * 0.5);
        if let Some(b) = badge_rect {
            let max_r = ((card.bottom() - 12.0) - b.bottom() - 8.0) * 0.5;
            ring_r = ring_r.min(max_r.max(10.0));
        }
        let x = card.right() - 12.0 - ring_r;
        let y = badge_rect.map_or(card.center().y + 4.0, |b| b.bottom() + 8.0 + ring_r);
        let center = egui::pos2(x, y);
        ui_theme::paint_tick_ring(
            painter,
            center,
            ring_r,
            tick_minute,
            ui_theme::TEXT_FAINT,
            TEXT,
        );
    }
    if !tip.is_empty() {
        response.on_hover_text(tip);
    }
}

pub(super) fn ordered_range_days(n: usize) -> Vec<String> {
    let now = jiff::ZonedDateTime::now();
    let mut out = Vec::with_capacity(n);
    for i in (0..n).rev() {
        let days_back = i as i64;
        if let Ok(d) = now.checked_sub(jiff::Span::new().days(days_back)) {
            let dt = d.datetime();
            out.push(format!("{:04}-{:02}-{:02}", dt.year(), dt.month(), dt.day()));
        } else {
            out.push(String::new());
        }
    }
    out
}

/// Badge colours from a percent delta (`None` when there is no prior window).
fn delta_badge_colors(pct: Option<f64>) -> Option<(Color32, Color32)> {
    let p = pct?;
    if !p.is_finite() {
        return None;
    }
    if p >= 0.0 {
        Some((BADGE_POS_BG, BADGE_POS_FG))
    } else {
        Some((BADGE_NEG_BG, BADGE_NEG_FG))
    }
}

fn agent_count_label(lang: Language, n: usize) -> String {
    if n == 1 {
        t(lang, Key::StatsAgentCountOne).to_string()
    } else {
        i18n::fill(lang, Key::StatsAgentCountMany, "{n}", &n.to_string())
    }
}

fn cache_subtext(snap: &StatsSnapshot, lang: Language) -> String {
    let total = snap.tokens.input.saturating_add(snap.tokens.cache_read);
    if total == 0 {
        return t(lang, Key::StatsNoCacheData).into();
    }
    let pct = (snap.tokens.cache_read as f64 / total as f64) * 100.0;
    i18n::fill(lang, Key::StatsFromCache, "{pct}", &format!("{pct:.0}"))
}

pub(super) fn short_day(ymd: &str) -> String {
    // YYYY-MM-DD → "Oct 23"
    let Ok(ts) = jiff::civil::Date::strptime("%Y-%m-%d", ymd) else {
        return ymd.to_string();
    };
    let dt = ts
        .at(12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .ok();
    if let Some(z) = dt {
        return z.strftime("%b %d").to_string();
    }
    ymd.to_string()
}

pub(super) fn today_str() -> String {
    jiff::ZonedDateTime::now()
        .strftime("%Y-%m-%d")
        .to_string()
}

fn sample_snapshot() -> StatsSnapshot {
    use super::{AgentRow, DayBucket, ModelRow, Source, Tokens};
    let tok = |input, output, reasoning, cache_read, cache_write| Tokens {
        input,
        output,
        reasoning,
        cache_read,
        cache_write,
    };
    let days_list = ordered_range_days(14);
    let mut days = Vec::new();
    for (i, d) in days_list.iter().enumerate() {
        let m = (i as u64 + 1) * 18_000;
        let inp = m * 3;
        let out = m / 2;
        days.push(DayBucket {
            day: d.clone(),
            input: inp,
            output: out,
            tasks: (i as u64 % 5) + 2,
            busy_secs: 900 + i as u64 * 120,
            by_agent: vec![
                ("Antigravity".into(), inp * 50 / 100, out * 50 / 100),
                ("Copilot".into(), inp * 25 / 100, out * 25 / 100),
                ("Junie".into(), inp * 15 / 100, out * 15 / 100),
                ("Claude".into(), inp - inp * 90 / 100, out - out * 90 / 100),
            ],
        });
    }
    let mut activity = [[0u32; 24]; 7];
    for (wd, row) in activity.iter_mut().enumerate() {
        for (h, cell) in row.iter_mut().enumerate().take(19).skip(9) {
            *cell = (((wd + h) % 6) + 1) as u32;
        }
    }
    let agents = vec![
        AgentRow {
            source: Source::Antigravity,
            name: "Antigravity".into(),
            busy_secs: 18_400,
            waiting_secs: 1_200,
            tasks: 142,
            tokens: Some(tok(2_250_000, 235_000, 90_000, 44_000_000, 120_000)),
            modes: String::new(),
        },
        AgentRow {
            source: Source::Copilot,
            name: "Copilot".into(),
            busy_secs: 12_600,
            waiting_secs: 900,
            tasks: 96,
            tokens: Some(tok(980_000, 145_000, 32_000, 6_200_000, 80_000)),
            modes: String::new(),
        },
        AgentRow {
            source: Source::Ankar,
            name: "Junie".into(),
            busy_secs: 5_400,
            waiting_secs: 420,
            tasks: 44,
            tokens: Some(tok(420_000, 68_000, 0, 1_100_000, 24_000)),
            modes: String::new(),
        },
        AgentRow {
            source: Source::Claude,
            name: "Claude".into(),
            busy_secs: 3_600,
            waiting_secs: 300,
            tasks: 28,
            tokens: Some(tok(310_000, 52_000, 0, 840_000, 40_000)),
            modes: String::new(),
        },
        AgentRow {
            source: Source::CursorAgent,
            name: "cursor-agent".into(),
            busy_secs: 2_400,
            waiting_secs: 0,
            tasks: 14,
            tokens: None,
            modes: String::new(),
        },
    ];
    let models = vec![
        ModelRow {
            provider: "antigravity".into(),
            model: "gemini-3.8-flash-n".into(),
            steps: 112,
            tokens: tok(1_900_000, 185_000, 72_000, 38_000_000, 95_000),
            cost: 0.0,
            agents: vec![("Antigravity".into(), 2_157_000)],
        },
        ModelRow {
            provider: "github-copilot".into(),
            model: "gpt-5".into(),
            steps: 96,
            tokens: tok(980_000, 145_000, 32_000, 6_200_000, 80_000),
            cost: 0.0,
            agents: vec![("Copilot".into(), 1_157_000)],
        },
        ModelRow {
            provider: "anthropic".into(),
            model: "claude-sonnet-4-6".into(),
            steps: 72,
            tokens: tok(730_000, 120_000, 0, 1_940_000, 64_000),
            cost: 0.0,
            agents: vec![("Junie".into(), 488_000), ("Claude".into(), 362_000)],
        },
        ModelRow {
            provider: "antigravity".into(),
            model: "gemini-2.5-pro".into(),
            steps: 18,
            tokens: tok(210_000, 28_000, 12_000, 900_000, 0),
            cost: 0.0,
            agents: vec![("Antigravity".into(), 250_000)],
        },
        ModelRow {
            provider: "github-copilot".into(),
            model: "gpt-5-mini".into(),
            steps: 12,
            tokens: tok(95_000, 14_000, 4_000, 120_000, 0),
            cost: 0.0,
            agents: vec![("Copilot".into(), 113_000)],
        },
        ModelRow {
            provider: "anthropic".into(),
            model: "claude-opus-4-6".into(),
            steps: 8,
            tokens: tok(70_000, 12_000, 0, 90_000, 0),
            cost: 0.0,
            agents: vec![("Claude".into(), 82_000)],
        },
        ModelRow {
            provider: "junie".into(),
            model: "gpt-4.1".into(),
            steps: 5,
            tokens: tok(40_000, 6_000, 0, 0, 0),
            cost: 0.0,
            agents: vec![("Junie".into(), 46_000)],
        },
        ModelRow {
            provider: "openai".into(),
            model: "o3-mini".into(),
            steps: 3,
            tokens: tok(18_000, 3_000, 2_000, 0, 0),
            cost: 0.0,
            agents: vec![("Copilot".into(), 23_000)],
        },
    ];
    StatsSnapshot {
        range: StatsRange::Days30,
        tokens: tok(3_960_000, 500_000, 122_000, 52_140_000, 264_000),
        sessions: 38,
        steps: 310,
        agent_hours: 11.8,
        ankar_busy_secs: 9_000,
        ankar_starts: 12,
        activity,
        models,
        agents,
        days,
        delta_input_pct: Some(14.0),
        delta_output_pct: Some(8.0),
        delta_tasks_pct: Some(11.0),
        delta_hours_pct: Some(-4.0),
        computed_at: std::time::SystemTime::now(),
        range_label: "30 days".into(),
        ..StatsSnapshot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_count_label_localizes_singular_and_plural() {
        assert_eq!(agent_count_label(Language::En, 1), "1 agent");
        assert_eq!(agent_count_label(Language::Es, 1), "1 agente");
        assert_eq!(agent_count_label(Language::En, 5), "5 agents");
        assert_eq!(agent_count_label(Language::Es, 5), "5 agentes");
    }

    #[test]
    fn delta_badge_colors_signed() {
        assert_eq!(
            delta_badge_colors(Some(12.0)),
            Some((BADGE_POS_BG, BADGE_POS_FG))
        );
        assert_eq!(
            delta_badge_colors(Some(-3.0)),
            Some((BADGE_NEG_BG, BADGE_NEG_FG))
        );
        assert_eq!(delta_badge_colors(None), None);
    }

    #[test]
    fn layout_breakpoints_keep_cards_at_least_180() {
        for w in [450.0_f32, 740.0, 1000.0, 1400.0] {
            let layout = stats_layout(w);
            println!(
                "w={w:.0} tier={:?} cols={} card={:.1} columns={:.1}/{:.1} content={:.1}",
                layout.tier,
                layout.cols,
                layout.card_w,
                layout.columns[0],
                layout.columns[1],
                layout.content_w
            );
            assert!(layout.card_w >= 180.0, "{w} card {}", layout.card_w);
            assert!(
                layout.columns[0] >= 180.0 && layout.columns[1] >= 180.0,
                "{w} columns {:?}",
                layout.columns
            );
        }
    }

}
