//! Footer under a plain shell (Warp look): a cwd chip that opens the in-app "cd" picker, a git
//! branch chip, and a changed-files chip with +N/-N lines that opens the changes pane. The git
//! facts come from the app's [`crate::changes::GitWatch`].

use crate::agent_history::HistoryAgent;
use crate::changes::{GitSnapshot, GitWatch};
use crate::config::Config;
use crate::dotmatrix;
use crate::i18n::{self, t, Key as I18nKey, Language};
use crate::layout::{SessionStatus, StatusChange};
use crate::logos::LogoAtlas;
use crate::dir_picker::{self, DirPicker};
use crate::gitinfo;
use crate::ui_theme::{self, Icon};
use crate::usage_limits::{LimitState, UsageLimits};
use egui::text::LayoutJob;
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Key, Modifiers, Pos2, Rect, Sense, Stroke, TextFormat, Ui, Vec2};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

const FOOTER_BOTTOM_MARGIN: f32 = 16.0;
const FOOTER_BLOCK_PAD: f32 = 6.0;
const FOOTER_EDGE_INSET: f32 = 18.0;
const CHIP_H: f32 = 18.0;
const FOOTER_BLOCK_H: f32 = 1.0 + FOOTER_BLOCK_PAD + CHIP_H + FOOTER_BLOCK_PAD;
pub(crate) const STATUS_WORD_DOT_PX: f32 = 16.0 / 7.0;
const STATUS_DOT_PX: f32 = STATUS_WORD_DOT_PX;

/// Bottom panel: margin under the chip block, then the padded chips.
pub const FOOTER_H: f32 = FOOTER_BOTTOM_MARGIN + FOOTER_BLOCK_H;

#[derive(Default)]
pub struct ShellFooter {
    picker: DirPicker,
    branches: BranchMenu,
}

impl ShellFooter {
    pub(crate) fn popup_open(&self) -> bool {
        self.picker.is_open() || self.branches.open
    }
}

pub enum FooterAction {
    Cd(PathBuf),
    OpenChanges,
}

#[derive(Clone, Copy)]
enum ChipIcon {
    Glyph(Icon),
    Branch,
}

/// `C:\Users\Matias\x` -> `~\x`.
pub fn display_cwd(cwd: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| cwd.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~\\{}", rest.display()),
        None => cwd.display().to_string(),
    }
}

/// Best directory for the footer: last OSC 7 report from the shell, else the launch directory.
pub fn footer_cwd<'a>(last_osc7: Option<&'a Path>, launch_cwd: &'a Path) -> &'a Path {
    last_osc7.unwrap_or(launch_cwd)
}

fn plain(text: &str, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    append(&mut job, text, color);
    job
}

fn append(job: &mut LayoutJob, text: &str, color: Color32) {
    let format = TextFormat::simple(FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional), color);
    job.append(text, 0.0, format);
}

impl ShellFooter {
    /// Paints the footer into `rect`; reports a cd from the picker or a click on the changes chip.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        cwd: Option<&Path>,
        git: &GitSnapshot,
        watch: &GitWatch,
        lang: Language,
        session_status: Option<StatusChange>,
        needs_you: bool,
        usage: &mut UsageLimits,
        running_agents: &[HistoryAgent],
        config: &Config,
        logos: &mut LogoAtlas,
    ) -> Option<FooterAction> {
        let block_bottom = rect.bottom() - FOOTER_BOTTOM_MARGIN;
        let block_top = block_bottom - FOOTER_BLOCK_H;
        let block = Rect::from_min_max(egui::pos2(rect.left(), block_top), egui::pos2(rect.right(), block_bottom));
        let row_top = block_top + 1.0 + FOOTER_BLOCK_PAD;
        let row = Rect::from_min_max(
            egui::pos2(block.left() + FOOTER_BLOCK_PAD, row_top),
            egui::pos2(block.right() - FOOTER_BLOCK_PAD, row_top + CHIP_H),
        );

        let (branch, totals) = (git.branch.clone(), git.totals());
        let mut x = row.left();
        let mut action = None;
        self.branches.poll(watch);
        let mut cd = None;
        if let Some(cwd) = cwd {
            static HOME: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
            let text = display_cwd(cwd, HOME.get_or_init(dirs::home_dir).as_deref());
            let job = plain(&text, ui_theme::TEXT_MUTED);
            let resp = chip(ui, &mut x, rect, Some(ChipIcon::Glyph(Icon::Folder)), job, "cwd");
            if resp.clicked() {
                self.branches.dismiss();
                self.picker.toggle(cwd);
            }
            cd = match self.picker.show(
                ui.ctx(),
                resp.rect.left_top() - Vec2::new(0.0, 4.0),
                resp.rect,
                Some(cwd),
                &[],
                lang,
            ) {
                Some(dir_picker::DirPickerChoice::Cd(dir)) => Some(dir),
                _ => None,
            };
        }
        if let Some(branch) = branch {
            let resp = chip(ui, &mut x, rect, Some(ChipIcon::Branch), plain(&branch, ui_theme::TEXT_MUTED), "branch");
            if resp.clicked() {
                // The cd popup can cover this chip; that click is not a directory choice.
                self.picker.close();
                cd = None;
                if let Some(root) = git.root.as_deref() {
                    self.branches.toggle(ui.ctx(), root);
                }
            }
            let anchor = resp.rect.left_top() - Vec2::new(0.0, 4.0);
            self.branches.show(ui.ctx(), anchor, resp.rect, git.root.as_deref(), &branch);
        }
        if let Some(dir) = cd {
            action = Some(FooterAction::Cd(dir));
        }
        if let Some((files, added, removed)) = totals.filter(|t| t.0 > 0) {
            let mut job = plain(&files.to_string(), ui_theme::TEXT_MUTED);
            if added > 0 || removed > 0 {
                append(&mut job, "  \u{2022}  ", ui_theme::TEXT_FAINT);
            }
            if added > 0 {
                append(&mut job, &format!("+{added}"), ui_theme::DIFF_ADD);
            }
            if removed > 0 {
                append(&mut job, &format!("{}-{removed}", if added > 0 { " " } else { "" }), ui_theme::DIFF_DEL);
            }
            let resp = chip(ui, &mut x, rect, Some(ChipIcon::Glyph(Icon::File)), job, "changes")
                .on_hover_text("Show changes");
            if resp.clicked() {
                action = Some(FooterAction::OpenChanges);
            }
        }
        let status_left = if let Some(status) = session_status {
            paint_shell_status(ui, rect, row, status, needs_you, lang)
        } else {
            rect.right() - FOOTER_EDGE_INSET
        };
        if !running_agents.is_empty() {
            let right_edge = status_left - 10.0;
            let avail_w = (right_edge - (x + 8.0)).max(0.0);
            let show_n = fit_usage_icons(running_agents.len(), avail_w);
            let shown = &running_agents[..show_n];
            let mut ix = right_edge;
            for &agent in shown.iter().rev() {
                let slot = Rect::from_min_size(
                    egui::pos2(ix - USAGE_ICON_SLOT, row.center().y - USAGE_ICON_SLOT * 0.5),
                    Vec2::splat(USAGE_ICON_SLOT),
                );
                ix = slot.left() - USAGE_ICON_GAP;
                let resp = ui.interact(
                    slot,
                    ui.scope_id().with(("usage_icon", agent.as_str())),
                    Sense::click(),
                );
                let is_open = usage.open_agent == Some(agent);
                if resp.hovered() || is_open {
                    ui.painter().rect_filled(
                        slot,
                        CornerRadius::same(ui_theme::RADIUS_ROW),
                        ui_theme::HOVER,
                    );
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
                let logo_rect = Rect::from_center_size(slot.center(), Vec2::splat(14.0));
                let (icon, icon_color, key) =
                    crate::logos::agent_visual_named(agent.as_str(), config);
                match key.and_then(|k| logos.get(ui.ctx(), k, 14.0)) {
                    Some(tex) => {
                        ui.painter().image(
                            tex.id(),
                            logo_rect,
                            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    None => {
                        ui.painter().text(
                            logo_rect.center(),
                            Align2::CENTER_CENTER,
                            icon.codepoint().to_string(),
                            FontId::new(13.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                            icon_color,
                        );
                    }
                }
                let entry = usage.get(agent);
                let dot_color = entry
                    .map(|e| e.dot_color())
                    .unwrap_or(crate::usage_limits::COLOR_GREY);
                let dot_center = egui::pos2(logo_rect.right() - 0.5, logo_rect.bottom() - 0.5);
                ui.painter().circle_filled(dot_center, 3.5, ui_theme::BG);
                ui.painter().circle_filled(dot_center, 2.5, dot_color);
                let tip = usage_tooltip(agent, entry, lang);
                resp.clone().on_hover_text(tip);
                if resp.clicked() {
                    usage.open_anchor = slot;
                    usage.toggle_popover(ui.ctx(), agent, config);
                }
            }
        }
        action
    }
}

const USAGE_ICON_SLOT: f32 = 22.0;
const USAGE_ICON_GAP: f32 = 4.0;

/// How many usage icons fit into `avail_w` without crowding left chips or the status word.
pub(crate) fn fit_usage_icons(count: usize, avail_w: f32) -> usize {
    if count == 0 || avail_w < USAGE_ICON_SLOT {
        return 0;
    }
    let pitch = USAGE_ICON_SLOT + USAGE_ICON_GAP;
    let fit = ((avail_w + USAGE_ICON_GAP) / pitch).floor() as usize;
    fit.min(count)
}

fn usage_tooltip(
    agent: HistoryAgent,
    entry: Option<&crate::usage_limits::AgentLimits>,
    lang: Language,
) -> String {
    let name = agent.display_name();
    match entry {
        Some(e) => {
            if let Some(low) = e.lowest_remaining() {
                let pct = (low.clamp(0.0, 1.0) * 100.0).round() as i32;
                i18n::fill_many(
                    lang,
                    I18nKey::UsageTipLeft,
                    &[("{agent}", name), ("{pct}", &pct.to_string())],
                )
            } else if e.state == LimitState::Unlimited {
                i18n::fill(lang, I18nKey::UsageTipUnlimited, "{agent}", name)
            } else {
                i18n::fill(lang, I18nKey::UsageTipNoData, "{agent}", name)
            }
        }
        None => i18n::fill(lang, I18nKey::UsageTipNoData, "{agent}", name),
    }
}

/// Uppercase dot-matrix label for a tab status (WORKING / WAITING / IDLE / EXITED).
pub(crate) fn session_status_label(status: SessionStatus, needs_you: bool, lang: Language) -> String {
    let key = match status {
        SessionStatus::Active => I18nKey::Working,
        SessionStatus::Waiting if needs_you => I18nKey::NeedsYou,
        SessionStatus::Waiting => I18nKey::Done,
        SessionStatus::Idle => I18nKey::Idle,
        SessionStatus::Finished => I18nKey::Exited,
    };
    t(lang, key).to_uppercase()
}

fn paint_status_label(painter: &egui::Painter, pos: egui::Pos2, label: &str, color: Color32) {
    dotmatrix::paint(painter, pos, label, STATUS_WORD_DOT_PX, color);
}

const STATUS_MORPH_SECS: f32 = 0.55;

fn status_color(status: SessionStatus, needs_you: bool) -> Color32 {
    if status == SessionStatus::Waiting && needs_you {
        ui_theme::NEEDS
    } else {
        ui_theme::TEXT
    }
}

/// Morph progress for the footer word; `None` once settled (or under reduced motion).
fn status_morph_t(change: StatusChange, reduced: bool) -> Option<f32> {
    if change.from == change.to {
        return None;
    }
    let (_, running) = ui_theme::motion::sample_with(change.secs, STATUS_MORPH_SECS, reduced);
    running.then(|| ui_theme::motion::unit(change.secs, STATUS_MORPH_SECS).0)
}

fn paint_shell_status(
    ui: &Ui,
    footer_rect: Rect,
    row: Rect,
    change: StatusChange,
    needs_you: bool,
    lang: Language,
) -> f32 {
    let word = session_status_label(change.to, needs_you, lang);
    let size = dotmatrix::measure(&word, STATUS_DOT_PX);
    let right = footer_rect.right() - FOOTER_EDGE_INSET;
    let pos = egui::pos2(right - size.x, row.center().y - size.y * 0.5);
    let Some(t) = status_morph_t(change, ui_theme::motion::reduced_motion()) else {
        paint_status_label(ui.painter(), pos, &word, status_color(change.to, needs_you));
        return pos.x;
    };
    let from = session_status_label(change.from, needs_you, lang);
    let e = ui_theme::motion::ease_in_out_cubic(t);
    let from_x = right - dotmatrix::measure(&from, STATUS_DOT_PX).x;
    let color = status_color(change.from, needs_you).lerp_to_gamma(status_color(change.to, needs_you), e);
    dotmatrix::paint_morph(
        ui.painter(),
        (egui::pos2(from_x, pos.y), &from),
        (pos, &word),
        STATUS_WORD_DOT_PX,
        color,
        t,
    );
    if ui.input(|i| i.focused) {
        ui.ctx().request_repaint();
    }
    pos.x.min(from_x)
}

/// Rounded chip (#1a1a1a fill, 1 px #333 border, 11 px text); clickable, advances `x` past it.
fn chip(ui: &mut Ui, x: &mut f32, row: Rect, icon: Option<ChipIcon>, job: LayoutJob, id: &str) -> egui::Response {
    let galley = ui.painter().layout_job(job);
    let icon_w = if icon.is_some() { 16.0 } else { 0.0 };
    let w = (8.0 + icon_w + galley.size().x + 8.0).min((row.right() - *x - 8.0).max(0.0));
    let rect = Rect::from_center_size(egui::pos2(*x + w / 2.0, row.center().y), Vec2::new(w, CHIP_H));
    *x = rect.right() + 6.0;
    let resp = ui.interact(rect, ui.scope_id().with(("footer_chip", id)), Sense::click());
    let painter = ui.painter().with_clip_rect(rect);
    let fill = if resp.hovered() {
        ui_theme::SURFACE_SEL
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_PILL), fill);
    painter.rect_stroke(rect, CornerRadius::same(ui_theme::RADIUS_PILL), Stroke::new(ui_theme::STROKE, ui_theme::CHIP_BORDER), egui::StrokeKind::Inside);
    let icon_center = egui::pos2(rect.left() + 8.0 + 5.5, rect.center().y);
    match icon {
        Some(ChipIcon::Glyph(icon)) => {
            painter.text(
                icon_center,
                egui::Align2::CENTER_CENTER,
                icon.codepoint().to_string(),
                FontId::new(11.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                ui_theme::TEXT_MUTED,
            );
        }
        Some(ChipIcon::Branch) => paint_branch_icon(&painter, icon_center, ui_theme::TEXT_MUTED),
        None => {}
    }
    let text_pos = egui::pos2(rect.left() + 8.0 + icon_w, rect.center().y - galley.size().y / 2.0);
    painter.galley(text_pos, galley, ui_theme::TEXT_MUTED);
    resp
}

/// Git-branch mark in an 11 px box: a trunk with a commit at its foot, a side commit, and the
/// curve that joins them.
fn paint_branch_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let p = |x: f32, y: f32| center + Vec2::new(x, y);
    let stroke = Stroke::new(1.1, color);
    painter.line_segment([p(-2.5, -5.0), p(-2.5, 1.6)], stroke);
    painter.circle_stroke(p(-2.5, 3.2), 1.6, stroke);
    painter.circle_stroke(p(3.0, -2.6), 1.6, stroke);
    painter.add(egui::epaint::QuadraticBezierShape::from_points_stroke(
        [p(3.0, -1.0), p(3.0, 2.6), p(-0.9, 3.2)],
        false,
        Color32::TRANSPARENT,
        stroke,
    ));
}

const MENU_W: f32 = 360.0;
const MENU_ROW_H: f32 = ui_theme::MENU_ROW_H;
const MENU_ROWS: usize = 10;

/// Local-branch list above the footer chip. Listing and `git switch` run on `ankar-git-job`.
#[derive(Default)]
struct BranchMenu {
    open: bool,
    root: Option<PathBuf>,
    query: String,
    names: Vec<String>,
    list: Option<Receiver<Vec<String>>>,
    job: Option<Receiver<Result<(), String>>>,
    error: Option<String>,
    just_opened: bool,
}

fn spawn_list(ctx: &egui::Context, root: PathBuf) -> Option<Receiver<Vec<String>>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("ankar-git-job".into()).spawn(move || {
        let names = gitinfo::run(
            &root,
            &["for-each-ref", "--sort=-committerdate", "refs/heads", "--format=%(refname:short)"],
        )
        .map(|s| s.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default();
        let _ = tx.send(names);
        ctx.request_repaint();
    });
    spawned.ok()?;
    Some(rx)
}

fn spawn_switch(ctx: &egui::Context, root: PathBuf, branch: String) -> Option<Receiver<Result<(), String>>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("ankar-git-job".into()).spawn(move || {
        let _ = tx.send(switch_branch(&root, &branch));
        ctx.request_repaint();
    });
    spawned.ok()?;
    Some(rx)
}

fn switch_branch(root: &Path, branch: &str) -> Result<(), String> {
    let out = gitinfo::command(root, &["switch", "--", branch])
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let text = err.trim();
    Err(if text.is_empty() { "git failed".into() } else { text.to_owned() })
}

impl BranchMenu {
    fn dismiss(&mut self) {
        self.open = false;
    }

    fn toggle(&mut self, ctx: &egui::Context, root: &Path) {
        if self.open {
            self.open = false;
            return;
        }
        self.open = true;
        self.root = Some(root.to_path_buf());
        self.query.clear();
        self.names.clear();
        self.error = None;
        self.just_opened = true;
        self.list = spawn_list(ctx, root.to_path_buf());
    }

    /// Applies a finished `git switch` and drops the wait on [`GitWatch::refresh`].
    fn poll(&mut self, watch: &GitWatch) {
        if let Some(Ok(names)) = self.list.as_ref().map(|rx| rx.try_recv()) {
            self.list = None;
            self.names = names;
        }
        if let Some(Ok(result)) = self.job.as_ref().map(|rx| rx.try_recv()) {
            self.job = None;
            watch.invalidate();
            if self.open {
                match result {
                    Ok(()) => self.open = false,
                    Err(e) => self.error = Some(e),
                }
            }
        }
    }

    fn show(&mut self, ctx: &egui::Context, anchor: Pos2, dismiss: Rect, root: Option<&Path>, current: &str) {
        if self.open && self.root.as_deref() != root {
            self.open = false;
        }
        if !self.open {
            return;
        }
        let esc = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let anchor = dir_picker::clamp_footer_popup_anchor(ctx, anchor);
        let mut pick = None;
        let area_id = egui::Id::unique("footer_branch_menu");
        let area = egui::Area::new(area_id)
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(anchor)
            .show(ctx, |ui| {
                ui_theme::popup_chrome_frame()
                    .show(ui, |ui| {
                        ui_theme::apply_popup_open_anim_up(ui, area_id);
                        ui.set_width(MENU_W);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        let edit = egui::TextEdit::singleline(&mut self.query)
                            .hint_text("Search branches...")
                            .font(FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional))
                            .text_color(ui_theme::TEXT)
                            .frame(Frame::NONE)
                            .margin(Vec2::new(8.0, 6.0))
                            .desired_width(f32::INFINITY);
                        let resp = ui.add(edit);
                        if std::mem::take(&mut self.just_opened) {
                            resp.request_focus();
                        }
                        let (line, _) = ui.allocate_exact_size(Vec2::new(MENU_W, 5.0), Sense::hover());
                        ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0, ui_theme::CHIP_BORDER));
                        let q = self.query.trim().to_lowercase();
                        let names: Vec<String> = self
                            .names
                            .iter()
                            .filter(|n| q.is_empty() || n.to_lowercase().contains(&q))
                            .cloned()
                            .collect();
                        let error = self.error.clone();
                        let busy = self.job.is_some();
                        egui::ScrollArea::vertical()
                            .max_height(MENU_ROW_H * MENU_ROWS as f32)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                if let Some(err) = error {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(err).size(ui_theme::SIZE_UI_SMALL).color(ui_theme::ERROR),
                                        )
                                        .wrap(),
                                    );
                                }
                                for name in names {
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(MENU_W, MENU_ROW_H), Sense::click());
                                    let on = name == current;
                                    if resp.hovered() {
                                        ui.painter()
                                            .rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_ROW), ui_theme::ROW_HOVER);
                                    }
                                    let color = if on { ui_theme::TEXT } else { ui_theme::TEXT_MUTED };
                                    let label = if on { format!("\u{2713} {name}") } else { format!("   {name}") };
                                    ui.painter().text(
                                        egui::pos2(rect.left() + 10.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        label,
                                        FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional),
                                        color,
                                    );
                                    if resp.clicked() && !busy {
                                        pick = Some(name);
                                    }
                                }
                            });
                    });
            });
        let clicked_away = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !dismiss.contains(p))
        });
        if esc || clicked_away {
            self.open = false;
            return;
        }
        if self.job.is_none() {
            if let Some((name, root)) = pick.zip(self.root.clone()) {
                self.error = None;
                self.job = spawn_switch(ctx, root, name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_status_morph_runs_then_settles() {
        use SessionStatus::*;
        let ch = |from, to, secs| StatusChange { from, to, secs };
        assert_eq!(status_morph_t(ch(Active, Waiting, 0.0), false), Some(0.0));
        assert!(status_morph_t(ch(Active, Waiting, 0.275), false).is_some_and(|t| t > 0.4 && t < 0.6));
        assert_eq!(status_morph_t(ch(Active, Waiting, 0.55), false), None, "settled: no repaint");
        assert_eq!(status_morph_t(ch(Idle, Idle, 0.0), false), None, "startup: nothing to morph");
        assert_eq!(status_morph_t(ch(Active, Waiting, 0.0), true), None, "reduced motion snaps");
        assert_eq!(status_color(Waiting, true), ui_theme::NEEDS);
        assert_eq!(status_color(Waiting, false), ui_theme::TEXT);
        assert_eq!(status_color(Finished, true), ui_theme::TEXT);
        assert_eq!(session_status_label(Waiting, true, Language::En), "NEEDS YOU");
        assert_eq!(session_status_label(Waiting, false, Language::En), "DONE");
        assert_eq!(session_status_label(Waiting, true, Language::Es), "TE NECESITA");
        assert_eq!(session_status_label(Waiting, false, Language::Es), "LISTO");
    }

    #[test]
    fn the_home_prefix_becomes_a_tilde() {
        let home = Path::new(r"C:\Users\Matias");
        assert_eq!(display_cwd(Path::new(r"C:\Users\Matias\Programacion"), Some(home)), r"~\Programacion");
        assert_eq!(display_cwd(home, Some(home)), "~");
        assert_eq!(display_cwd(Path::new(r"D:\work"), Some(home)), r"D:\work");
        assert_eq!(display_cwd(Path::new(r"C:\Users\Matiasx"), Some(home)), r"C:\Users\Matiasx");
    }

    #[test]
    fn footer_cwd_prefers_osc7_then_launch() {
        let launch = Path::new(r"C:\repo");
        let live = Path::new(r"C:\repo\pkg");
        assert_eq!(footer_cwd(Some(live), launch), live);
        assert_eq!(footer_cwd(None, launch), launch);
    }

    #[test]
    fn fit_usage_icons_hides_icons_that_do_not_fit() {
        assert_eq!(fit_usage_icons(0, 200.0), 0);
        assert_eq!(fit_usage_icons(3, 10.0), 0);
        assert_eq!(fit_usage_icons(3, 22.0), 1);
        assert_eq!(fit_usage_icons(3, 48.0), 2);
        assert_eq!(fit_usage_icons(3, 200.0), 3);
    }
}
