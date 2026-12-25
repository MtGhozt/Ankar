//! Stats page tables: MODELS and AGENTS (page-wide agent filter). Painter rects and short texts.

use super::format::{format_hours_short, format_tokens, format_with_commas};
use super::panel::{MUTED, TEXT};
use super::{AgentFilter, AgentRow, ModelRow, Source, StatsSnapshot, Tokens};
use crate::config::Config;
use crate::i18n::{self, Key, Language};
use crate::logos::{self, LogoAtlas};
use crate::ui_theme;
use egui::{pos2, Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Sense, Ui, Vec2};


const ROW_H: f32 = 26.0;
const AGENT_DOT_R: f32 = 2.0;
const AGENT_DOT_PITCH: f32 = 5.0;
const NUM_COL_W: f32 = 58.0;
const BAR_NUM_GAP: f32 = 10.0;
const TOP_MODELS: usize = 6;
/// Placeholder agent rows while the snapshot is loading (stable pane height).
const LOAD_AGENT_ROWS: usize = 5;

fn model_cols(lang: Language) -> [&'static str; 3] {
    [
        i18n::t(lang, Key::StatsColInput),
        i18n::t(lang, Key::StatsColOutput),
        i18n::t(lang, Key::StatsColTasks),
    ]
}

fn placeholder_rows(ui: &mut Ui, width: f32, n: usize) {
    for _ in 0..n {
        ui.allocate_exact_size(Vec2::new(width, ROW_H), Sense::hover());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Anthropic,
    Google,
    OpenAi,
    Xai,
    DeepSeek,
    Moonshot,
    Qwen,
    MiniMax,
    Mistral,
    Meta,
    Zai,
    OpenCodeZenFree,
    Other,
}

impl Family {
    fn label(self) -> &'static str {
        match self {
            Self::Anthropic => "Anthropic",
            Self::Google => "Google",
            Self::OpenAi => "OpenAI",
            Self::Xai => "xAI",
            Self::DeepSeek => "DeepSeek",
            Self::Moonshot => "Moonshot",
            Self::Qwen => "Qwen",
            Self::MiniMax => "MiniMax",
            Self::Mistral => "Mistral",
            Self::Meta => "Meta",
            Self::Zai => "Z.ai",
            Self::OpenCodeZenFree => "OpenCode Zen free",
            Self::Other => "Other",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::OpenCodeZenFree => Color32::from_rgb(0xF0, 0xF0, 0xF0),
            Self::Google => Color32::from_rgb(0x30, 0x80, 0xF0),
            Self::OpenAi => Color32::from_rgb(0x10, 0xA3, 0x7F),
            Self::Anthropic => Color32::from_rgb(0xD9, 0x77, 0x57),
            Self::DeepSeek => Color32::from_rgb(0x6B, 0x7C, 0xFF),
            Self::Xai => Color32::from_rgb(0xA8, 0xA8, 0xA8),
            Self::Moonshot => Color32::from_rgb(0x8B, 0x5C, 0xF6),
            Self::Qwen => Color32::from_rgb(0xC0, 0x84, 0xFC),
            Self::MiniMax => Color32::from_rgb(0xE8, 0x79, 0xB9),
            Self::Mistral => Color32::from_rgb(0xF5, 0xA5, 0x24),
            Self::Meta => Color32::from_rgb(0x22, 0xB8, 0xCF),
            Self::Zai => Color32::from_rgb(0xC5, 0xD9, 0x4A),
            Self::Other => Color32::from_rgb(0x5A, 0x5A, 0x5A),
        }
    }
}

/// Prefix or separated token (`-`, `_`, `/`) match — not bare substring for short ids.
fn id_has_token(id: &str, token: &str) -> bool {
    if id == token {
        return true;
    }
    if id.starts_with(&format!("{token}-")) || id.starts_with(&format!("{token}_")) {
        return true;
    }
    id.split(&['/', '-', '_'][..]).any(|seg| seg == token)
}

fn provider_has_token(provider: &str, token: &str) -> bool {
    if token.len() <= 3 {
        id_has_token(provider, token)
    } else {
        provider.contains(token) || id_has_token(provider, token)
    }
}

fn model_has_token(model: &str, token: &str) -> bool {
    id_has_token(model, token)
}

fn openai_o_series(model: &str) -> bool {
    ["o1", "o3", "o4"]
        .iter()
        .any(|p| model == *p || model.starts_with(&format!("{p}-")))
}

const FAMILY_TOKENS: &[(Family, &[&str])] = &[
    (Family::Anthropic, &["anthropic", "claude"]),
    (Family::OpenAi, &["openai", "gpt", "codex"]),
    (Family::Google, &["google", "gemini"]),
    (Family::Xai, &["xai", "grok"]),
    (Family::DeepSeek, &["deepseek"]),
    (Family::Moonshot, &["moonshot", "kimi"]),
    (Family::Qwen, &["qwen"]),
    (Family::MiniMax, &["minimax"]),
    (Family::Mistral, &["mistral"]),
    (Family::Meta, &["meta", "llama"]),
    (Family::Zai, &["zai", "glm"]),
];

fn family_from_tokens<F>(hay: &str, has_token: F) -> Option<Family>
where
    F: Fn(&str, &str) -> bool,
{
    for (family, tokens) in FAMILY_TOKENS {
        if tokens.iter().any(|t| has_token(hay, t)) {
            return Some(*family);
        }
    }
    None
}

/// Provider family from the provider id, falling back to hints in the model id
/// (a router such as `openrouter` serves other companies' models).
fn family_of(provider: &str, model: &str) -> Family {
    let p = provider.to_lowercase();
    let m = model.to_lowercase();

    if m.ends_with("-free") {
        return Family::OpenCodeZenFree;
    }

    if let Some(f) = family_from_tokens(&p, provider_has_token) {
        return f;
    }

    if openai_o_series(&m) {
        return Family::OpenAi;
    }

    family_from_tokens(&m, model_has_token).unwrap_or(Family::Other)
}

/// Wrap every provider family legend entry onto 16 px rows within `width`.
fn layout_legend_rows(shares: &[(Family, u64)], total: u64, width: f32) -> (Vec<(Family, String, f32, usize)>, usize) {
    let mut out = Vec::with_capacity(shares.len());
    let mut x = 0.0_f32;
    let mut row = 0usize;
    for &(fam, n) in shares {
        let pct = n as f64 / total.max(1) as f64 * 100.0;
        let label = format!("{} {pct:.0}%", fam.label());
        let need = 12.0 + label.chars().count() as f32 * 6.2 + 10.0;
        if x > 0.0 && x + need > width {
            x = 0.0;
            row += 1;
        }
        out.push((fam, label, x, row));
        x += need;
    }
    (out, row + 1)
}

/// Models by tokens: the first `n` rows plus one summed `N more` row for the rest.
fn top_with_rest(models: &[ModelRow], n: usize) -> (Vec<ModelRow>, Option<ModelRow>) {
    let mut rows = models.to_vec();
    rows.sort_by_key(|m| std::cmp::Reverse(m.tokens.total()));
    if rows.len() <= n {
        return (rows, None);
    }
    let rest = rows.split_off(n);
    let mut more = ModelRow {
        provider: "other".into(),
        model: format!("{} more", rest.len()),
        steps: 0,
        tokens: Tokens::default(),
        cost: 0.0,
        agents: Vec::new(),
    };
    for r in &rest {
        more.steps = more.steps.saturating_add(r.steps);
        more.tokens.add_assign(&r.tokens);
        more.cost += r.cost;
    }
    (rows, Some(more))
}

/// Tokens per provider family, biggest first (families without tokens are dropped).
fn family_shares(models: &[ModelRow]) -> Vec<(Family, u64)> {
    let mut out: Vec<(Family, u64)> = Vec::new();
    for m in models {
        let (fam, n) = (family_of(&m.provider, &m.model), m.tokens.total());
        match out.iter_mut().find(|(f, _)| *f == fam) {
            Some(e) => e.1 = e.1.saturating_add(n),
            None => out.push((fam, n)),
        }
    }
    out.retain(|e| e.1 > 0);
    out.sort_by_key(|e| std::cmp::Reverse(e.1));
    out
}

/// Fixed bar colour per canonical agent id (keeps the rest of the UI monochrome).
pub(super) fn agent_bar_color(name: &str) -> Color32 {
    match super::canonical_tool(name).id {
        "claude" => Color32::from_rgb(0xD9, 0x77, 0x57),
        "antigravity" => Color32::from_rgb(0x30, 0x80, 0xF0),
        "junie" => Color32::from_rgb(0x40, 0xE0, 0x50),
        "copilot" => Color32::from_rgb(0xF0, 0xF0, 0xF0),
        _ => ui_theme::TEXT,
    }
}

/// Token total for bar scaling; rows without positive tokens get no bar.
fn is_selected(filter: Option<&AgentFilter>, a: &AgentRow) -> bool {
    AgentFilter::allows(filter, a.source, &a.name) && filter.is_some()
}

/// Section title, `right` muted at the far end, then a #191919 line.
fn table_title(ui: &mut Ui, title: &str, right: &str, width: f32) {
    super::panel::title_row(ui, width, title, right);
    ui.add_space(4.0);
    let (line, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().rect_filled(line, CornerRadius::ZERO, ui_theme::BORDER);
    ui.add_space(6.0);
}

/// Column geometry of a row: name column, bar span, right edges of the three number columns.
struct Cols {
    name_x: f32,
    bar_l: f32,
    bar_r: f32,
    x: [f32; 3],
}

/// Input / output / time stay a fixed width on the right. Name and bar share the rest.
fn cols(rect: Rect) -> Cols {
    let right = rect.right() - 2.0;
    let x = [
        right - 2.0 * NUM_COL_W,
        right - NUM_COL_W,
        right,
    ];
    let name_x = rect.left() + 18.0;
    let input_left = x[0] - NUM_COL_W;
    let bar_r = input_left - BAR_NUM_GAP;
    let room = (bar_r - name_x).max(0.0);
    let bar_l = if room >= 80.0 {
        name_x + (room * 0.45).clamp(40.0, 132.0) + 8.0
    } else {
        bar_r
    };
    let bar_r = if bar_l + 12.0 < bar_r { bar_r } else { bar_l };
    Cols { name_x, bar_l, bar_r, x }
}

fn header_row(ui: &mut Ui, labels: [&str; 3], width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 14.0), Sense::hover());
    let c = cols(rect);
    for (x, label) in c.x.iter().zip(labels) {
        ui.painter().text(
            pos2(*x, rect.center().y),
            Align2::RIGHT_CENTER,
            label,
            FontId::proportional(10.0),
            MUTED,
        );
    }
}

fn paint_dot_frac_bar(ui: &Ui, left: f32, right: f32, y: f32, frac: f32, color: Color32) {
    let span = right - left;
    if span < 8.0 || frac <= 0.0 {
        return;
    }
    let cols = ((span / AGENT_DOT_PITCH).floor() as usize).max(1);
    let lit = ((frac.clamp(0.0, 1.0) * cols as f32).round() as usize).min(cols);
    let row_off = AGENT_DOT_PITCH * 0.55;
    let painter = ui.painter();
    for row in 0..2u32 {
        let cy = y + (row as f32 - 0.5) * row_off;
        for i in 0..lit {
            let cx = left + AGENT_DOT_R + i as f32 * AGENT_DOT_PITCH;
            painter.circle_filled(pos2(cx, cy), AGENT_DOT_R, color);
        }
    }
}

/// Order a model's agent shares by their order in the AGENTS table.
fn ordered_model_agents(m: &ModelRow, agents: &[AgentRow]) -> Vec<(String, u64)> {
    let mut out = Vec::with_capacity(m.agents.len());
    for a in agents {
        let canon = super::canonical_tool(&a.name).name;
        if let Some((_, tok)) = m
            .agents
            .iter()
            .find(|(n, _)| super::canonical_tool(n).name == canon)
        {
            out.push((canon.to_string(), *tok));
        }
    }
    for (n, tok) in &m.agents {
        let canon = super::canonical_tool(n).name;
        if !out.iter().any(|(have, _)| have == canon) {
            out.push((canon.to_string(), *tok));
        }
    }
    out
}

/// Split `lit_cols` across `shares`, summing to exactly `lit_cols`.
fn segment_dot_counts(lit_cols: usize, shares: &[u64]) -> Vec<usize> {
    let mut out = vec![0usize; shares.len()];
    let total: u64 = shares.iter().copied().sum();
    if lit_cols == 0 || total == 0 {
        return out;
    }
    let mut assigned = 0usize;
    let mut remainders: Vec<(usize, f64)> = Vec::new();
    for (i, &s) in shares.iter().enumerate() {
        if s == 0 {
            continue;
        }
        let exact = s as f64 / total as f64 * lit_cols as f64;
        let base = exact.floor() as usize;
        out[i] = base;
        assigned += base;
        remainders.push((i, exact - base as f64));
    }
    remainders.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    for &(i, _) in remainders.iter().take(lit_cols.saturating_sub(assigned)) {
        out[i] += 1;
    }
    // Give every positive share at least one dot when there are enough lit columns.
    let positive = shares.iter().filter(|&&s| s > 0).count();
    if lit_cols >= positive {
        for i in 0..out.len() {
            if shares[i] > 0 && out[i] == 0 {
                if let Some((donor, _)) = out
                    .iter()
                    .enumerate()
                    .filter(|(_, &c)| c > 1)
                    .max_by_key(|(_, &c)| c)
                {
                    out[donor] -= 1;
                    out[i] += 1;
                }
            }
        }
    }
    out
}

fn paint_dot_frac_bar_segments(
    ui: &Ui,
    left: f32,
    right: f32,
    y: f32,
    frac: f32,
    segments: &[(Color32, u64)],
) {
    let span = right - left;
    if span < 8.0 || frac <= 0.0 {
        return;
    }
    let cols = ((span / AGENT_DOT_PITCH).floor() as usize).max(1);
    let lit = ((frac.clamp(0.0, 1.0) * cols as f32).round() as usize).min(cols);
    let shares: Vec<u64> = segments.iter().map(|s| s.1).collect();
    let counts = segment_dot_counts(lit, &shares);
    let row_off = AGENT_DOT_PITCH * 0.55;
    let painter = ui.painter();
    let mut col = 0usize;
    for (&(color, _), &n) in segments.iter().zip(&counts) {
        for _ in 0..n {
            let cx = left + AGENT_DOT_R + col as f32 * AGENT_DOT_PITCH;
            for row in 0..2u32 {
                let cy = y + (row as f32 - 0.5) * row_off;
                painter.circle_filled(pos2(cx, cy), AGENT_DOT_R, color);
            }
            col += 1;
        }
    }
}

fn paint_agent_logo(
    ui: &mut Ui,
    center: egui::Pos2,
    size: f32,
    hay: &str,
    config: &Config,
    logos: &mut LogoAtlas,
    tint: Color32,
) {
    let (icon, icon_color, key) = logos::agent_visual_named(hay, config);
    let logo_rect = Rect::from_center_size(center, Vec2::splat(size));
    match key.and_then(|k| logos.get(ui.ctx(), k, size)) {
        Some(tex) => {
            ui.painter().image(
                tex.id(),
                logo_rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                tint,
            );
        }
        None => {
            let c = if tint == Color32::WHITE {
                icon_color
            } else {
                tint
            };
            ui.painter().text(
                logo_rect.center(),
                Align2::CENTER_CENTER,
                icon.codepoint().to_string(),
                FontId::new(size, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                c,
            );
        }
    }
}

fn paint_numbers(ui: &Ui, c: &Cols, y: f32, vals: [String; 3], color: Color32) {
    for (x, v) in c.x.iter().zip(vals) {
        ui.painter()
            .text(pos2(*x, y), Align2::RIGHT_CENTER, v, FontId::proportional(11.0), color);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_models(
    ui: &mut Ui,
    snap: &StatsSnapshot,
    models_expanded: &mut bool,
    config: &Config,
    logos: &mut LogoAtlas,
    width: f32,
    lang: Language,
    loading: bool,
) {
    let right = i18n::fill(
        lang,
        Key::StatsModelsCount,
        "{n}",
        &snap.models.len().to_string(),
    );
    table_title(ui, i18n::t(lang, Key::StatsModels), &right, width);

    // Stacked provider bar (6 px, radius 3) and wrapping legend for every family.
    let shares = family_shares(&snap.models);
    let total: u64 = shares.iter().map(|s| s.1).sum();
    let (bar, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    ui.painter().rect_filled(bar, CornerRadius::same(3), ui_theme::BORDER);
    let mut x = bar.left();
    for (i, (fam, n)) in shares.iter().enumerate() {
        let last = i + 1 == shares.len();
        let w = if last { bar.right() - x } else { (*n as f32 / total as f32 * bar.width()).max(1.0) };
        let round = CornerRadius {
            nw: if i == 0 { 3 } else { 0 },
            sw: if i == 0 { 3 } else { 0 },
            ne: if last { 3 } else { 0 },
            se: if last { 3 } else { 0 },
        };
        let r = Rect::from_min_size(pos2(x, bar.top()), Vec2::new(w, bar.height()));
        ui.painter().rect_filled(r, round, fam.color());
        x += w;
    }
    ui.add_space(4.0);
    let (items, rows_count) = layout_legend_rows(&shares, total, width);
    let (legend, _) = ui.allocate_exact_size(Vec2::new(width, rows_count as f32 * 16.0), Sense::hover());
    for (fam, label, dx, row_i) in items {
        let lx = legend.left() + dx;
        let ly = legend.top() + row_i as f32 * 16.0 + 8.0;
        ui.painter().circle_filled(pos2(lx + 4.0, ly), 3.5, fam.color());
        ui.painter().text(
            pos2(lx + 12.0, ly),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(11.0),
            MUTED,
        );
    }
    ui.add_space(6.0);

    header_row(ui, model_cols(lang), width);
    if loading && snap.models.is_empty() {
        placeholder_rows(ui, width, TOP_MODELS);
        return;
    }
    if !loading && !super::tokens_known(snap) {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(i18n::t(lang, Key::StatsTokensUnavailable))
                .size(11.0)
                .color(MUTED),
        );
        return;
    }
    let has_overflow = snap.models.len() > TOP_MODELS;
    let (rows, more) = if *models_expanded || !has_overflow {
        let mut all = snap.models.clone();
        all.sort_by_key(|m| std::cmp::Reverse(m.tokens.total()));
        (all, None)
    } else {
        top_with_rest(&snap.models, TOP_MODELS)
    };
    let max = rows.iter().map(|m| m.tokens.total()).max().unwrap_or(0).max(1);
    for m in &rows {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, ROW_H), Sense::hover());
        let c = cols(rect);
        let y = rect.center().y;
        let origins = ordered_model_agents(m, &snap.agents);
        let row_name_x = match origins.len() {
            0 => {
                ui.painter().circle_filled(pos2(rect.left() + 6.0, y), 3.5, ui_theme::TEXT);
                c.name_x
            }
            1 => {
                paint_agent_logo(ui, pos2(rect.left() + 9.0, y), 14.0, &origins[0].0, config, logos, Color32::WHITE);
                rect.left() + 20.0
            }
            _ => {
                let shown = origins.len().min(3);
                for (i, (agent_name, _)) in origins.iter().take(shown).enumerate() {
                    let lx = rect.left() + 7.5 + i as f32 * 12.0;
                    paint_agent_logo(ui, pos2(lx, y), 11.0, agent_name, config, logos, Color32::WHITE);
                }
                rect.left() + 4.0 + shown as f32 * 12.0 + 4.0
            }
        };
        let name = truncate_to(&m.model, (c.bar_l - row_name_x - 6.0).max(24.0));
        ui.painter().text(pos2(row_name_x, y), Align2::LEFT_CENTER, name, FontId::proportional(12.0), TEXT);
        let frac = m.tokens.total() as f32 / max as f32;
        match origins.len() {
            0 => paint_dot_frac_bar(ui, c.bar_l, c.bar_r, y, frac, ui_theme::TEXT),
            1 => paint_dot_frac_bar(ui, c.bar_l, c.bar_r, y, frac, agent_bar_color(&origins[0].0)),
            _ => {
                let segs: Vec<(Color32, u64)> = origins
                    .iter()
                    .map(|(a, tok)| (agent_bar_color(a), *tok))
                    .collect();
                paint_dot_frac_bar_segments(ui, c.bar_l, c.bar_r, y, frac, &segs);
            }
        }
        let mut tip = format!("{} / {}", m.provider, m.model);
        for (agent_name, tok) in &origins {
            tip.push_str(&format!("\n{agent_name}: {}", format_tokens(*tok)));
        }
        resp.on_hover_text(tip);
        paint_numbers(
            ui,
            &c,
            y,
            [format_tokens(m.tokens.input), format_tokens(m.tokens.output), format_with_commas(m.steps)],
            TEXT,
        );
    }
    if has_overflow {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, ROW_H), Sense::click());
        let c = cols(rect);
        let y = rect.center().y;
        if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::HOVER);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
        let toggle_label = if *models_expanded {
            i18n::t(lang, Key::StatsShowLess).to_string()
        } else {
            let n_rest = snap.models.len().saturating_sub(TOP_MODELS);
            i18n::fill(lang, Key::StatsModelsMore, "{n}", &n_rest.to_string())
        };
        ui.painter().text(pos2(rect.left() + 6.0, y), Align2::LEFT_CENTER, toggle_label, FontId::proportional(12.0), MUTED);
        if let Some(m) = &more {
            paint_numbers(
                ui,
                &c,
                y,
                [format_tokens(m.tokens.input), format_tokens(m.tokens.output), format_with_commas(m.steps)],
                MUTED,
            );
        }
        let key_toggle = ui_theme::keyboard_focused(&resp)
            && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
        if resp.clicked() || key_toggle {
            *models_expanded = !*models_expanded;
        }
    }
    if !loading {
        if let Some(note) = super::excluded_tokens_note(snap, lang) {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(note).size(11.0).color(MUTED));
        }
    }
}

pub(super) fn draw_agents(
    ui: &mut Ui,
    snap: &StatsSnapshot,
    filter: &mut Option<AgentFilter>,
    config: &Config,
    logos: &mut LogoAtlas,
    width: f32,
    loading: bool,
) {
    table_title(
        ui,
        i18n::t(config.language, Key::StatsAgents),
        i18n::t(config.language, Key::StatsAgentsHint),
        width,
    );
    if loading && snap.agents.is_empty() {
        placeholder_rows(ui, width, LOAD_AGENT_ROWS);
        return;
    }
    let max_tasks = snap.agents.iter().map(|a| a.tasks).max().unwrap_or(0);
    for a in &snap.agents {
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(width, ROW_H), Sense::click());
        let selected = is_selected(filter.as_ref(), a);
        let dim = filter.is_some() && !selected;
        let fade = |c: Color32| if dim { c.gamma_multiply(0.4) } else { c };
        let y = rect.center().y;
        if selected || resp.hovered() {
            let bg = if selected { ui_theme::SURFACE_2 } else { ui_theme::HOVER };
            ui.painter().rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_ROW), bg);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        // Logo from the same lookup as the sidebar; the source tells which program wrote the row.
        let hay = match a.source {
            Source::OpenCode => "opencode",
            Source::CursorAgent => "cursor",
            Source::Antigravity => "antigravity",
            Source::Copilot => "copilot",
            Source::Claude => "claude",
            Source::Ankar => a.name.as_str(),
        };
        paint_agent_logo(ui, pos2(rect.left() + 9.0, y), 14.0, hay, config, logos, fade(Color32::WHITE));
        let name_x = rect.left() + 22.0;
        let num_w = 40.0;
        let bar_r = rect.right() - num_w;
        let name_max = (bar_r - name_x - 12.0).max(24.0);
        let name = truncate_to(&a.name, name_max);
        let name_w = ui.fonts_mut(|f| {
            f.layout_no_wrap(name.clone(), FontId::proportional(12.0), Color32::WHITE)
                .size()
                .x
        });
        ui.painter()
            .text(pos2(name_x, y), Align2::LEFT_CENTER, &name, FontId::proportional(12.0), fade(TEXT));

        let bar_l = name_x + name_w + 10.0;
        if max_tasks > 0 && a.tasks > 0 {
            let frac = a.tasks as f32 / max_tasks as f32;
            paint_dot_frac_bar(ui, bar_l, bar_r, y, frac, fade(agent_bar_color(&a.name)));
        }
        let count = format_with_commas(a.tasks);
        ui.painter().text(
            pos2(rect.right() - 4.0, y),
            Align2::RIGHT_CENTER,
            count,
            FontId::proportional(12.0),
            fade(TEXT),
        );

        if resp.clicked() {
            *filter = (!selected).then(|| AgentFilter { source: a.source, name: a.name.clone() });
        }
        let busy_wait = i18n::fill_many(
            config.language,
            Key::StatsAgentBusyWaiting,
            &[
                ("{busy}", &format_hours_short(a.busy_secs)),
                ("{waiting}", &format_hours_short(a.waiting_secs)),
            ],
        );
        let mut tip = format!(
            "{} {} · {busy_wait}",
            format_with_commas(a.tasks),
            i18n::t(config.language, Key::StatsColTasks),
        );
        if let Some(tok) = &a.tokens {
            tip.push('\n');
            tip.push_str(&i18n::fill_many(
                config.language,
                Key::StatsAgentTokensTip,
                &[
                    ("{in}", &format_tokens(tok.input)),
                    ("{out}", &format_tokens(tok.output)),
                ],
            ));
        } else {
            tip.push('\n');
            tip.push_str(i18n::t(config.language, Key::StatsTokensUnavailable));
        }
        if !a.modes.is_empty() {
            tip.push_str("\nmodes: ");
            tip.push_str(&a.modes);
        }
        // Popup on the tooltip layer: `on_hover_text` is clipped to the row and covers the rows under it.
        if resp.hovered() {
            let pos = ui.input(|i| i.pointer.hover_pos()).unwrap_or(resp.rect.min) + egui::vec2(14.0, 18.0);
            egui::Area::new(resp.id.with("agent_tip"))
                .order(egui::Order::Tooltip)
                .fixed_pos(pos)
                .constrain(true)
                .interactable(false)
                .show(ui.ctx(), |tip_ui| {
                    egui::Frame::popup(tip_ui.style()).show(tip_ui, |tip_ui| {
                        tip_ui.set_max_width(280.0);
                        tip_ui.label(tip);
                    });
                });
        }
    }
}

/// `s` cut with `…` to fit `max_w` px at 12 px (about 6.2 px per character).
fn truncate_to(s: &str, max_w: f32) -> String {
    let max = (max_w / 6.2).floor().max(4.0) as usize;
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(provider: &str, name: &str, tokens: u64) -> ModelRow {
        ModelRow {
            provider: provider.into(),
            model: name.into(),
            steps: 1,
            tokens: Tokens { input: tokens, ..Tokens::default() },
            cost: 0.0,
            agents: Vec::new(),
        }
    }

    #[test]
    fn families_come_from_the_provider_then_the_model() {
        assert_eq!(family_of("anthropic", "opus"), Family::Anthropic);
        assert_eq!(family_of("openrouter", "google/gemini-3"), Family::Google);
        assert_eq!(family_of("openrouter", "gemini-2.5-flash"), Family::Google);
        assert_eq!(family_of("github-copilot", "gpt-5"), Family::OpenAi);
        assert_eq!(family_of("openai", "x"), Family::OpenAi);
        assert_eq!(family_of("opencode", "grok-code"), Family::Xai);
        assert_eq!(family_of("local", "llama"), Family::Meta);
        assert_eq!(family_of("opencode", "claude-sonnet-free"), Family::OpenCodeZenFree);
        assert_eq!(family_of("unknown-vendor", "mystery-model"), Family::Other);
    }

    #[test]
    fn top_models_keep_six_and_sum_the_rest() {
        let models: Vec<ModelRow> = (1..=9).map(|i| model("anthropic", &format!("m{i}"), i * 10)).collect();
        let (top, more) = top_with_rest(&models, 6);
        assert_eq!(top.len(), 6);
        assert_eq!(top[0].model, "m9");
        let more = more.unwrap();
        assert_eq!(more.model, "3 more");
        assert_eq!((more.tokens.input, more.steps), (60, 3));
        assert!(top_with_rest(&models[..6], 6).1.is_none());
    }

    #[test]
    fn shares_group_by_family_and_drop_empty_ones() {
        let models = vec![model("anthropic", "a", 30), model("x", "claude-b", 70), model("google", "g", 0)];
        assert_eq!(family_shares(&models), vec![(Family::Anthropic, 100)]);
    }

    #[test]
    fn a_row_is_selected_for_the_same_tool_from_either_source() {
        let row = AgentRow {
            source: Source::Ankar,
            name: "codex".into(),
            busy_secs: 0,
            waiting_secs: 0,
            tasks: 0,
            tokens: None,
            modes: String::new(),
        };
        let same = AgentFilter { source: Source::Ankar, name: "codex".into() };
        let other_source = AgentFilter { source: Source::OpenCode, name: "codex".into() };
        let other_tool = AgentFilter { source: Source::OpenCode, name: "Junie".into() };
        assert!(is_selected(Some(&same), &row));
        assert!(is_selected(Some(&other_source), &row));
        assert!(!is_selected(Some(&other_tool), &row));
        assert!(!is_selected(None, &row));
    }

    #[test]
    fn agent_bar_colors_match_spec_with_fallback() {
        assert_eq!(agent_bar_color("Claude"), Color32::from_rgb(0xD9, 0x77, 0x57));
        assert_eq!(agent_bar_color("Antigravity"), Color32::from_rgb(0x30, 0x80, 0xF0));
        assert_eq!(agent_bar_color("agy"), Color32::from_rgb(0x30, 0x80, 0xF0));
        assert_eq!(agent_bar_color("Junie"), Color32::from_rgb(0x40, 0xE0, 0x50));
        assert_eq!(agent_bar_color("Copilot"), Color32::from_rgb(0xF0, 0xF0, 0xF0));
        assert_eq!(agent_bar_color("OpenCode"), ui_theme::TEXT);
        assert_eq!(agent_bar_color("cursor-agent"), ui_theme::TEXT);
        assert_eq!(agent_bar_color("unknown"), ui_theme::TEXT);
    }

    #[test]
    fn segment_dots_sum_to_lit_cols() {
        assert_eq!(segment_dot_counts(10, &[70, 30]), vec![7, 3]);
        assert_eq!(segment_dot_counts(5, &[99, 1]), vec![4, 1]);
        assert_eq!(segment_dot_counts(1, &[99, 1]), vec![1, 0]);
        assert_eq!(segment_dot_counts(0, &[50, 50]), vec![0, 0]);
    }

    #[test]
    fn all_family_colors_are_distinct_and_never_needs_red() {
        let all = [
            Family::OpenCodeZenFree,
            Family::Google,
            Family::OpenAi,
            Family::Anthropic,
            Family::DeepSeek,
            Family::Xai,
            Family::Moonshot,
            Family::Qwen,
            Family::MiniMax,
            Family::Mistral,
            Family::Meta,
            Family::Zai,
            Family::Other,
        ];
        let mut seen = Vec::new();
        for fam in all {
            let c = fam.color();
            assert_ne!(c, ui_theme::NEEDS, "{fam:?} must not use NEEDS red");
            assert!(!seen.contains(&c), "duplicate color {c:?} for {fam:?}");
            seen.push(c);
        }
    }
}
