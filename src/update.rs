//! GitHub release check and verified installer download. HTTPS only, no identifiers.
//! Redirects are accepted only for the GitHub hosts in `parse_download_url`.

use crate::i18n::{self, t, Key, Language};
use egui::{CornerRadius, CursorIcon, Sense, Ui, Vec2};
use serde::Deserialize;
use serde::Serialize;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{SystemTime, UNIX_EPOCH};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const HOST: &str = "api.github.com";
const PATH: &str = "/repos/MtGhozt/Ankar/releases/latest";
pub(crate) const CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;
const TIMEOUT_MS: i32 = 10_000;
const DOWNLOAD_TIMEOUT_MS: i32 = 30_000;
const MAX_BODY: usize = 512 * 1024;
const MAX_NOTES_BYTES: usize = 16 * 1024;
const MAX_INSTALLER: u64 = 100 * 1024 * 1024;
const MAX_SUMS: u64 = 1024 * 1024;
const MAX_REDIRECTS: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub notes_url: String,
    pub notes: String,
    pub setup_url: Option<String>,
    pub sums_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedRelease {
    pub version: String,
    pub draft: bool,
    pub prerelease: bool,
    pub notes_url: String,
    pub notes: String,
    pub setup_url: Option<String>,
    pub sums_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CheckResult {
    UpToDate,
    Available(Offer),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Disk {
    #[serde(default)]
    last_check_unix: Option<i64>,
    #[serde(default)]
    dismissed: Option<String>,
}

enum Phase {
    Idle,
    Checking,
    UpToDate,
    Available(Offer),
    Failed(String),
}

#[derive(Clone)]
struct Progress {
    got: u64,
    total: Option<u64>,
    verifying: bool,
}

#[derive(Clone)]
enum DlFail {
    Hash,
    Host,
    Other(String),
}

enum DlMsg {
    Progress(Progress),
    Done(Result<std::path::PathBuf, DlFail>),
}

pub struct UpdateState {
    disk: Disk,
    phase: Phase,
    rx: Option<Receiver<Result<CheckResult, String>>>,
    auto_done: bool,
    popover: bool,
    block_outside: bool,
    anchor: egui::Rect,
    confirm_n: Option<u32>,
    progress: Option<Progress>,
    dl_rx: Option<Receiver<DlMsg>>,
    dl_error: Option<DlFail>,
    quit: bool,
    demo: bool,
}

fn open_flag_id() -> egui::Id {
    egui::Id::unique("ankar_update_screen_open")
}

pub fn set_open(ctx: &egui::Context, open: bool) {
    ctx.data_mut(|d| {
        if open {
            d.insert_temp(open_flag_id(), true);
        } else {
            d.remove::<bool>(open_flag_id());
        }
    });
}

pub fn is_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(open_flag_id()).unwrap_or(false))
}

impl UpdateState {
    pub fn load() -> Self {
        Self {
            disk: read_disk(),
            phase: Phase::Idle,
            rx: None,
            auto_done: false,
            popover: false,
            block_outside: false,
            anchor: egui::Rect::NOTHING,
            confirm_n: None,
            progress: None,
            dl_rx: None,
            dl_error: None,
            quit: false,
            demo: false,
        }
    }

    /// Loads synthetic release notes for dev screenshot captures (`--open-menu update`).
    pub(crate) fn load_sample_offer(&mut self) {
        self.demo = true;
        self.popover = true;
        self.block_outside = true;
        self.phase = Phase::Available(sample_offer());
    }

    /// Startup check, at most once per process and once per 24 h. Never blocks.
    pub fn tick(&mut self, ctx: &egui::Context, check_on_startup: bool) {
        self.poll();
        self.poll_download();
        if self.auto_done {
            return;
        }
        self.auto_done = true;
        if startup_check_wanted(check_on_startup, crate::config::is_portable(), self.disk.last_check_unix, now_unix()) {
            self.spawn(ctx);
        }
    }

    /// Settings button: ignores the toggle and the 24 h throttle.
    pub fn check_now(&mut self, ctx: &egui::Context) {
        self.spawn(ctx);
    }

    /// Download the setup exe, check SHA256SUMS, then launch it and quit.
    /// `running` terminals ask for confirmation before anything is downloaded.
    pub fn begin_update_and_restart(&mut self, ctx: &egui::Context, running: u32) {
        if self.dl_rx.is_some() {
            return;
        }
        self.dl_error = None;
        if running > 0 {
            self.confirm_n = Some(running);
            return;
        }
        self.start_download(ctx);
    }

    pub fn take_quit(&mut self) -> bool {
        let quit = self.quit;
        self.quit = false;
        quit
    }

    pub(crate) fn popover_open(&self) -> bool {
        self.popover
    }

    /// Subtitle for the "Check for updates now" settings row.
    pub fn settings_status_line(&self, lang: Language) -> String {
        match &self.phase {
            Phase::Idle => String::new(),
            Phase::Checking => t(lang, Key::UpdateChecking).to_string(),
            Phase::UpToDate => t(lang, Key::UpdateUpToDate).to_string(),
            Phase::Available(offer) => {
                i18n::fill(lang, Key::UpdateAvailable, "{version}", &offer.version)
            }
            Phase::Failed(detail) => i18n::fill(lang, Key::UpdateCheckFailed, "{detail}", detail),
        }
    }

    pub fn checking(&self) -> bool {
        self.rx.is_some()
    }

    /// Draw the check-now pill (+ spinner while busy). Returns true if clicked.
    pub fn draw_check_now_pill(&mut self, ui: &mut Ui, lang: Language) -> bool {
        let busy = self.checking();
        let label = t(lang, if busy { Key::UpdateChecking } else { Key::CheckUpdatesNow });
        let button = crate::settings_controls::outline_pill(ui, label);
        if busy {
            let t = ui.input(|i| i.time) as f32;
            let center = button.rect.right_center() + egui::vec2(14.0, 0.0);
            for i in 0..8 {
                let a = t * 6.0 + i as f32 * std::f32::consts::TAU / 8.0;
                let dot = center + egui::vec2(a.cos(), a.sin()) * 5.0;
                let alpha = 48 + i * 24;
                ui.painter().circle_filled(
                    dot,
                    1.3,
                    egui::Color32::from_white_alpha(alpha),
                );
            }
            ui.ctx().request_repaint();
        }
        button.clicked() && !busy
    }

    /// Width reserved in the tab bar, including the gap before the pill. Zero when hidden.
    pub fn pill_width(&self, ui: &Ui, lang: Language) -> f32 {
        let Some(version) = self.visible_version() else {
            return 0.0;
        };
        let label = i18n::fill(lang, Key::UpdatePill, "{version}", version);
        let galley = ui.painter().layout_no_wrap(
            label,
            egui::FontId::proportional(crate::ui_theme::SIZE_UI_SMALL),
            crate::ui_theme::TEXT,
        );
        galley.size().x + 16.0 + 6.0
    }

    pub fn draw_bar_pill(&mut self, ui: &mut Ui, lang: Language) {
        let Some(version) = self.visible_version().map(str::to_string) else {
            self.popover = false;
            return;
        };
        ui.add_space(6.0);
        let label = i18n::fill(lang, Key::UpdatePill, "{version}", &version);
        let galley = ui.painter().layout_no_wrap(
            label,
            egui::FontId::proportional(crate::ui_theme::SIZE_UI_SMALL),
            crate::ui_theme::TEXT,
        );
        let (rect, resp) = ui.allocate_exact_size(
            Vec2::new(galley.size().x + 16.0, 22.0),
            Sense::click(),
        );
        let bg = if resp.hovered() || self.popover {
            crate::ui_theme::HOVER
        } else {
            crate::ui_theme::BG
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(crate::ui_theme::RADIUS_PILL),
            bg,
            egui::Stroke::new(crate::ui_theme::STROKE, crate::ui_theme::BORDER),
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(
            egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
            galley,
            crate::ui_theme::TEXT,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        crate::ui_theme::paint_focus_if_keyboard(ui.painter(), &resp);
        if resp.clicked() {
            self.popover = !self.popover;
            self.block_outside = self.popover;
        }
        self.anchor = rect;
    }

    pub fn draw_popover(&mut self, ui: &mut Ui, lang: Language, running: u32) {
        if !self.popover || self.visible_version().is_none() {
            set_open(ui.ctx(), false);
            return;
        }
        set_open(ui.ctx(), true);
        let anchor = self.anchor;
        let mut close = false;
        let mut later = false;
        let mut notes_click = false;
        let mut restart = false;
        let mut confirmed = false;
        let mut cancelled = false;
        let confirm_n = self.confirm_n;
        let progress = self.progress.clone();
        let dl_error = self.dl_error.clone();
        let busy = self.dl_rx.is_some();
        let version = self.visible_version().unwrap_or("").to_string();
        let notes_body = match &self.phase {
            Phase::Available(offer) => offer.notes.clone(),
            _ => String::new(),
        };
        let screen = ui.ctx().content_rect();
        let modal_w = 420.0_f32.min((screen.width() - 48.0).max(260.0));
        let scroll_h = (screen.height() - 220.0).clamp(120.0, 290.0);
        let win_id = ui.scope_id().with("ankar_update_screen");
        let win = egui::Window::new(t(lang, Key::UpdateScreenTitle))
            .id(win_id)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Foreground)
            .frame(crate::ui_theme::confirm_dialog_frame())
            .show(ui.ctx(), |ui| {
                ui.set_width(modal_w);
                ui.label(
                    egui::RichText::new(t(lang, Key::UpdateScreenTitle))
                        .font(egui::FontId::new(
                            crate::ui_theme::SIZE_UI + 2.0,
                            egui::FontFamily::Name(crate::ui_theme::FONT_MEDIUM.into()),
                        ))
                        .color(crate::ui_theme::TEXT),
                );
                ui.add_space(2.0);
                ui.label(crate::ui_theme::text_sub(i18n::fill_many(
                    lang,
                    Key::UpdateVersionsLine,
                    &[("{current}", CURRENT), ("{new}", &version)],
                )));
                ui.add_space(10.0);
                let (div, _) = ui.allocate_exact_size(Vec2::new(modal_w, 1.0), Sense::hover());
                ui.painter()
                    .rect_filled(div, CornerRadius::ZERO, crate::ui_theme::BORDER);
                ui.add_space(8.0);

                egui::ScrollArea::vertical()
                    .id_salt("ankar_update_notes")
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        draw_notes_body(ui, &notes_body, lang);
                    });

                ui.add_space(10.0);
                let (div2, _) = ui.allocate_exact_size(Vec2::new(modal_w, 1.0), Sense::hover());
                ui.painter()
                    .rect_filled(div2, CornerRadius::ZERO, crate::ui_theme::BORDER);
                ui.add_space(10.0);

                if let Some(n) = confirm_n {
                    ui.label(crate::ui_theme::text_sub(i18n::fill(
                        lang,
                        Key::UpdateCloseTerminals,
                        "{n}",
                        &n.to_string(),
                    )));
                    ui.add_space(8.0);
                } else if busy || progress.is_some() {
                    let verifying = progress.as_ref().is_some_and(|p| p.verifying);
                    ui.label(crate::ui_theme::text_sub(t(
                        lang,
                        if verifying {
                            Key::UpdateVerifying
                        } else {
                            Key::UpdateDownloading
                        },
                    )));
                    if let Some(p) = progress.as_ref().filter(|p| !p.verifying) {
                        if let Some(total) = p.total.filter(|t| *t > 0) {
                            let frac = (p.got as f32 / total as f32).clamp(0.0, 1.0);
                            ui.add_space(4.0);
                            ui.add(
                                egui::ProgressBar::new(frac)
                                    .fill(crate::ui_theme::TEXT)
                                    .show_percentage(),
                            );
                        }
                    }
                    ui.add_space(8.0);
                } else if let Some(err) = &dl_error {
                    ui.label(crate::ui_theme::text_sub(dl_fail_line(lang, err)));
                    ui.add_space(8.0);
                }

                ui.horizontal(|ui| {
                    let link_label = t(lang, Key::ReleaseNotes);
                    let link_font = egui::FontId::proportional(crate::ui_theme::SIZE_UI_SMALL);
                    let link_size = ui
                        .painter()
                        .layout_no_wrap(link_label.to_string(), link_font.clone(), crate::ui_theme::TEXT)
                        .size();
                    let (link_rect, link_resp) =
                        ui.allocate_exact_size(link_size, Sense::click());
                    let link_color = if link_resp.hovered() {
                        crate::ui_theme::TEXT
                    } else {
                        crate::ui_theme::TEXT_MUTED
                    };
                    ui.painter().text(
                        link_rect.left_center(),
                        egui::Align2::LEFT_CENTER,
                        link_label,
                        link_font,
                        link_color,
                    );
                    hand(ui, &link_resp);
                    crate::ui_theme::paint_focus_if_keyboard(ui.painter(), &link_resp);
                    notes_click = link_resp.clicked();

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if confirm_n.is_some() {
                            let go = crate::ui_theme::dialog_pill_btn(
                                ui,
                                t(lang, Key::UpdateInstallRestart),
                            );
                            hand(ui, &go);
                            crate::ui_theme::paint_focus_if_keyboard(ui.painter(), &go);
                            confirmed = go.clicked()
                                || (crate::ui_theme::keyboard_focused(&go)
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                            ui.add_space(6.0);
                            let cancel =
                                crate::ui_theme::dialog_pill_btn(ui, t(lang, Key::Cancel));
                            hand(ui, &cancel);
                            crate::ui_theme::paint_focus_if_keyboard(ui.painter(), &cancel);
                            cancelled = cancel.clicked()
                                || (crate::ui_theme::keyboard_focused(&cancel)
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                        } else if !(busy || progress.is_some()) {
                            let go = crate::ui_theme::dialog_pill_btn(
                                ui,
                                t(lang, Key::UpdateInstallRestart),
                            );
                            hand(ui, &go);
                            crate::ui_theme::paint_focus_if_keyboard(ui.painter(), &go);
                            restart = go.clicked()
                                || (crate::ui_theme::keyboard_focused(&go)
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                            ui.add_space(6.0);
                            let wait = crate::ui_theme::dialog_pill_btn(ui, t(lang, Key::Later));
                            hand(ui, &wait);
                            crate::ui_theme::paint_focus_if_keyboard(ui.painter(), &wait);
                            later = wait.clicked()
                                || (crate::ui_theme::keyboard_focused(&wait)
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                        }
                    });
                });
            });
        let area = win.map(|w| w.response.rect).unwrap_or(egui::Rect::NOTHING);

        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            close = true;
        }
        let outside = ui.ctx().input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.contains(p) && !anchor.contains(p))
        });
        if self.block_outside {
            self.block_outside = false;
        } else if outside {
            close = true;
        }
        if notes_click {
            self.open_notes();
        }
        if confirmed {
            self.confirm_n = None;
            self.start_download(ui.ctx());
        } else if cancelled {
            self.confirm_n = None;
        } else if restart {
            self.begin_update_and_restart(ui.ctx(), running);
        }
        if later {
            self.later();
            set_open(ui.ctx(), false);
        } else if close {
            self.popover = false;
            set_open(ui.ctx(), false);
        }
    }

    fn visible_version(&self) -> Option<&str> {
        if !self.demo && crate::config::is_portable() {
            return None;
        }
        match &self.phase {
            Phase::Available(offer)
                if self.demo || self.disk.dismissed.as_deref() != Some(offer.version.as_str()) =>
            {
                Some(offer.version.as_str())
            }
            _ => None,
        }
    }

    fn later(&mut self) {
        if let Phase::Available(offer) = &self.phase {
            self.disk.dismissed = Some(offer.version.clone());
            save_disk(&self.disk);
        }
        self.popover = false;
        self.confirm_n = None;
        self.dl_error = None;
    }

    fn open_notes(&self) {
        let Phase::Available(offer) = &self.phase else {
            return;
        };
        if !crate::terminal::browser_url_allowed(&offer.notes_url) {
            return;
        }
        if let Err(e) = crate::procs::explorer().arg(&offer.notes_url).spawn() {
            log::warn!("open release notes: {e}");
        }
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.rx = None;
                self.disk.last_check_unix = Some(now_unix());
                save_disk(&self.disk);
                self.phase = match result {
                    Ok(CheckResult::UpToDate) => Phase::UpToDate,
                    Ok(CheckResult::Available(offer)) => Phase::Available(offer),
                    Err(detail) => Phase::Failed(detail),
                };
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.disk.last_check_unix = Some(now_unix());
                save_disk(&self.disk);
                self.phase = Phase::Failed("check stopped".into());
            }
        }
    }

    fn spawn(&mut self, ctx: &egui::Context) {
        if self.rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.phase = Phase::Checking;
        self.confirm_n = None;
        self.dl_error = None;
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("ankar-update".into())
            .spawn(move || {
                let result = run_check();
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        if let Err(e) = spawned {
            self.rx = None;
            self.phase = Phase::Failed(e.to_string());
        }
    }

    fn start_download(&mut self, ctx: &egui::Context) {
        if self.dl_rx.is_some() {
            return;
        }
        let Phase::Available(offer) = &self.phase else {
            return;
        };
        if offer.setup_url.is_none() || offer.sums_url.is_none() {
            self.dl_error = Some(DlFail::Other("release has no installer".into()));
            return;
        }
        let offer = offer.clone();
        self.dl_error = None;
        self.confirm_n = None;
        self.progress = Some(Progress { got: 0, total: None, verifying: false });
        let (tx, rx) = mpsc::channel();
        self.dl_rx = Some(rx);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("ankar-update-dl".into())
            .spawn(move || {
                let result = run_download(&offer, &tx, &ctx);
                let _ = tx.send(DlMsg::Done(result));
                ctx.request_repaint();
            });
        if let Err(e) = spawned {
            self.dl_rx = None;
            self.progress = None;
            self.dl_error = Some(DlFail::Other(e.to_string()));
        }
    }

    fn poll_download(&mut self) {
        let Some(rx) = &self.dl_rx else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(DlMsg::Progress(progress)) => self.progress = Some(progress),
                Ok(DlMsg::Done(result)) => {
                    self.dl_rx = None;
                    self.progress = None;
                    match result {
                        Ok(path) => match spawn_installer(&path) {
                            Ok(()) => {
                                log::info!("update installer launched");
                                self.quit = true;
                            }
                            Err(detail) => {
                                log::warn!("update installer: {detail}");
                                self.dl_error = Some(DlFail::Other(detail));
                                self.popover = true;
                            }
                        },
                        Err(err) => {
                            log::warn!("update download failed");
                            self.dl_error = Some(err);
                            self.popover = true;
                        }
                    }
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.dl_rx = None;
                    self.progress = None;
                    self.dl_error = Some(DlFail::Other("download stopped".into()));
                    self.popover = true;
                    return;
                }
            }
        }
    }
}

fn hand(ui: &Ui, resp: &egui::Response) {
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

fn run_check() -> Result<CheckResult, String> {
    if let Some(version) = debug_fake_newer() {
        return Ok(CheckResult::Available(fake_offer(&version)));
    }
    let body = https_get_latest()?;
    let parsed = parse_latest(&body)?;
    Ok(decide(&parsed, CURRENT))
}

/// Debug builds only. Release builds compile this to `None`.
fn debug_fake_newer() -> Option<String> {
    #[cfg(not(debug_assertions))]
    {
        return None;
    }
    #[cfg(debug_assertions)]
    {
        let raw = std::env::var("ANKAR_UPDATE_FAKE_VERSION").ok()?;
        let version = normalize_version(&raw)?;
        version_is_newer(&version, CURRENT).then_some(version)
    }
}

fn fake_offer(version: &str) -> Offer {
    Offer {
        version: version.to_string(),
        notes_url: format!("https://github.com/MtGhozt/Ankar/releases/tag/v{version}"),
        notes: String::new(),
        setup_url: Some(format!(
            "https://github.com/MtGhozt/Ankar/releases/download/v{version}/Ankar-Setup-{version}.exe"
        )),
        sums_url: Some(format!(
            "https://github.com/MtGhozt/Ankar/releases/download/v{version}/SHA256SUMS.txt"
        )),
    }
}

pub(crate) fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

fn startup_check_wanted(toggle: bool, portable: bool, last_unix: Option<i64>, now_unix: i64) -> bool {
    toggle && !portable && check_is_due(last_unix, now_unix)
}

pub(crate) fn check_is_due(last_unix: Option<i64>, now_unix: i64) -> bool {
    match last_unix {
        Some(last) => now_unix.saturating_sub(last) >= CHECK_INTERVAL_SECS,
        None => true,
    }
}

pub(crate) fn version_is_newer(candidate: &str, current: &str) -> bool {
    match (parse_parts(candidate), parse_parts(current)) {
        (Some(a), Some(b)) => cmp_parts(&a, &b) == std::cmp::Ordering::Greater,
        _ => false,
    }
}

fn normalize_version(raw: &str) -> Option<String> {
    let parts = parse_parts(raw)?;
    Some(parts.iter().map(u64::to_string).collect::<Vec<_>>().join("."))
}

fn parse_parts(raw: &str) -> Option<Vec<u64>> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    if s.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for piece in s.split('.') {
        if piece.is_empty() || !piece.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts.push(piece.parse().ok()?);
    }
    Some(parts)
}

fn cmp_parts(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    let n = a.len().max(b.len());
    for i in 0..n {
        let ord = a.get(i).copied().unwrap_or(0).cmp(&b.get(i).copied().unwrap_or(0));
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    std::cmp::Ordering::Equal
}

pub(crate) fn sanitize_release_notes(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(MAX_NOTES_BYTES));
    let mut prev_cr = false;
    for ch in raw.chars() {
        let ch = match ch {
            '\r' => {
                prev_cr = true;
                '\n'
            }
            '\n' if prev_cr => {
                prev_cr = false;
                continue;
            }
            other => {
                prev_cr = false;
                other
            }
        };
        if ch.is_control() && ch != '\n' && ch != '\t' {
            continue;
        }
        if cleaned.len() + ch.len_utf8() > MAX_NOTES_BYTES {
            break;
        }
        cleaned.push(ch);
    }
    let mut lines = Vec::new();
    for line in cleaned.split('\n') {
        if line.trim() == "## Instalar" {
            break;
        }
        lines.push(line);
    }
    lines.join("\n").trim_end().to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NoteSpan {
    text: String,
    bold: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum NoteLine {
    Blank,
    Heading(Vec<NoteSpan>),
    Bullet(Vec<NoteSpan>),
    Paragraph(Vec<NoteSpan>),
}

fn push_span(out: &mut Vec<NoteSpan>, text: &str, bold: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut().filter(|s| s.bold == bold) {
        last.text.push_str(text);
    } else {
        out.push(NoteSpan {
            text: text.to_string(),
            bold,
        });
    }
}

fn parse_inline_spans(input: &str) -> Vec<NoteSpan> {
    let mut out = Vec::new();
    let mut bold = false;
    let mut i = 0;
    let bytes = input.as_bytes();
    while i < bytes.len() {
        let rest = &input[i..];
        if rest.starts_with("**") {
            bold = !bold;
            i += 2;
            continue;
        }
        if rest.starts_with('`') {
            i += 1;
            continue;
        }
        if rest.starts_with('[') {
            if let Some(mid) = rest.find("](") {
                let after_mid = &rest[mid + 2..];
                if let Some(end) = after_mid.find(')') {
                    let link_text = &rest[1..mid];
                    for sp in parse_inline_spans(link_text) {
                        push_span(&mut out, &sp.text, bold || sp.bold);
                    }
                    i += mid + 2 + end + 1;
                    continue;
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        let mut buf = [0u8; 4];
        push_span(&mut out, ch.encode_utf8(&mut buf), bold);
        i += ch.len_utf8();
    }
    out
}

fn parse_notes_lines(notes: &str) -> Vec<NoteLine> {
    let mut out = Vec::new();
    let mut prev_blank = true;
    for raw in notes.split('\n') {
        let line = raw.trim();
        if line.is_empty() {
            if !prev_blank {
                out.push(NoteLine::Blank);
                prev_blank = true;
            }
            continue;
        }
        prev_blank = false;
        let heading = line
            .strip_prefix("### ")
            .or_else(|| line.strip_prefix("## "))
            .or_else(|| line.strip_prefix("# "));
        if let Some(h) = heading {
            out.push(NoteLine::Heading(parse_inline_spans(h.trim())));
        } else if let Some(b) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            out.push(NoteLine::Bullet(parse_inline_spans(b.trim())));
        } else {
            out.push(NoteLine::Paragraph(parse_inline_spans(line)));
        }
    }
    while matches!(out.last(), Some(NoteLine::Blank)) {
        out.pop();
    }
    out
}

fn spans_job(spans: &[NoteSpan], force_bold: bool, size: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for sp in spans {
        let is_bold = force_bold || sp.bold;
        let family = if is_bold {
            egui::FontFamily::Name(crate::ui_theme::FONT_MEDIUM.into())
        } else {
            egui::FontFamily::Proportional
        };
        job.append(
            &sp.text,
            0.0,
            egui::text::TextFormat {
                font_id: egui::FontId::new(size, family),
                color: crate::ui_theme::TEXT,
                ..Default::default()
            },
        );
    }
    job
}

fn draw_notes_body(ui: &mut Ui, notes: &str, lang: Language) {
    if notes.trim().is_empty() {
        ui.label(crate::ui_theme::text_sub(t(lang, Key::UpdateNoReleaseNotes)));
        return;
    }
    for (idx, line) in parse_notes_lines(notes).into_iter().enumerate() {
        match line {
            NoteLine::Blank => ui.add_space(6.0),
            NoteLine::Heading(spans) => {
                if idx > 0 {
                    ui.add_space(8.0);
                }
                ui.add(
                    egui::Label::new(spans_job(&spans, true, crate::ui_theme::SIZE_UI)).wrap(),
                );
                ui.add_space(3.0);
            }
            NoteLine::Bullet(spans) => {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(12.0, crate::ui_theme::SIZE_UI + 2.0),
                        egui::Layout::left_to_right(egui::Align::Min),
                        |ui| {
                            ui.label(
                                egui::RichText::new("•")
                                    .size(crate::ui_theme::SIZE_UI)
                                    .color(crate::ui_theme::TEXT_MUTED),
                            );
                        },
                    );
                    ui.add(
                        egui::Label::new(spans_job(&spans, false, crate::ui_theme::SIZE_UI)).wrap(),
                    );
                });
                ui.add_space(2.0);
            }
            NoteLine::Paragraph(spans) => {
                ui.add(
                    egui::Label::new(spans_job(&spans, false, crate::ui_theme::SIZE_UI)).wrap(),
                );
                ui.add_space(2.0);
            }
        }
    }
}

fn sample_offer() -> Offer {
    let raw = "# Highlights\n\n\
- **Agent colours** on the stats day chart and model origin logos.\n\
* Expandable `N more` model rows with full totals.\n\n\
## Close dialog\n\
- Answers the `OSC 7501;?` probe so **Antigravity** reports state.\n\
- See [the changelog](https://github.com/MtGhozt/Ankar/releases) for details.\n\n\
### Notes\n\
No extra timers or idle CPU.\n\n\
## Instalar\n\
Esta sección no debe aparecer.\n";
    Offer {
        version: "0.3.0".into(),
        notes_url: "https://github.com/MtGhozt/Ankar/releases/tag/v0.3.0".into(),
        notes: sanitize_release_notes(raw),
        setup_url: None,
        sums_url: None,
    }
}

pub(crate) fn parse_latest(body: &str) -> Result<ParsedRelease, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "release JSON was not valid".to_string())?;
    let tag = v.get("tag_name").and_then(|t| t.as_str()).ok_or("release has no tag_name")?;
    let version = normalize_version(tag).ok_or_else(|| "release tag is not a version".to_string())?;
    let draft = v.get("draft").and_then(|d| d.as_bool()).unwrap_or(false);
    let prerelease = v.get("prerelease").and_then(|d| d.as_bool()).unwrap_or(false);
    let notes_url = v
        .get("html_url")
        .and_then(|u| u.as_str())
        .filter(|u| u.starts_with("https://"))
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://github.com/MtGhozt/Ankar/releases/tag/v{version}"));
    let notes = v
        .get("body")
        .and_then(|b| b.as_str())
        .map(sanitize_release_notes)
        .unwrap_or_default();
    let setup_url = asset_url(&v, &format!("Ankar-Setup-{version}.exe"));
    let sums_url = asset_url(&v, "SHA256SUMS.txt");
    Ok(ParsedRelease { version, draft, prerelease, notes_url, notes, setup_url, sums_url })
}

fn asset_url(v: &serde_json::Value, name: &str) -> Option<String> {
    let assets = v.get("assets")?.as_array()?;
    assets.iter().find_map(|asset| {
        let got = asset.get("name")?.as_str()?;
        if got != name {
            return None;
        }
        let url = asset.get("browser_download_url")?.as_str()?;
        url.starts_with("https://").then(|| url.to_string())
    })
}

pub(crate) fn decide(parsed: &ParsedRelease, current: &str) -> CheckResult {
    if parsed.draft || parsed.prerelease || !version_is_newer(&parsed.version, current) {
        CheckResult::UpToDate
    } else {
        CheckResult::Available(Offer {
            version: parsed.version.clone(),
            notes_url: parsed.notes_url.clone(),
            notes: parsed.notes.clone(),
            setup_url: parsed.setup_url.clone(),
            sums_url: parsed.sums_url.clone(),
        })
    }
}

fn state_path() -> anyhow::Result<std::path::PathBuf> {
    Ok(crate::config::Config::config_dir()?.join("update.json"))
}

fn read_disk() -> Disk {
    let Ok(path) = state_path() else {
        return Disk::default();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Disk::default();
    };
    match serde_json::from_str(&text) {
        Ok(disk) => disk,
        Err(e) => {
            log::warn!("update.json parse failed: {e}");
            Disk::default()
        }
    }
}

fn save_disk(disk: &Disk) {
    let Ok(path) = state_path() else {
        return;
    };
    if let Some(dir) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            log::warn!("update state dir: {e}");
            return;
        }
    }
    let Ok(text) = serde_json::to_string_pretty(disk) else {
        return;
    };
    if let Err(e) = crate::persist::atomic_write(&path, &text) {
        log::warn!("update state save failed: {e}");
    }
}

#[cfg(windows)]
fn https_get_latest() -> Result<String, String> {
    use std::ptr;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, ERROR_WINHTTP_TIMEOUT,
        INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
        WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
        WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    struct Internet(*mut core::ffi::c_void);
    impl Drop for Internet {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn fail(what: &str) -> String {
        let code = unsafe { GetLastError() };
        if code == ERROR_WINHTTP_TIMEOUT {
            "timed out".into()
        } else {
            format!("{what} ({code})")
        }
    }

    // SAFETY: WinHTTP handles below are closed on drop. Wide strings are null-terminated and
    // live for the call. Read buffers are sized to the count WinHTTP just reported.
    unsafe {
        let ua = wide(&format!("Ankar/{CURRENT}"));
        let mut raw = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        );
        if raw.is_null() {
            raw = WinHttpOpen(ua.as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, ptr::null(), ptr::null(), 0);
        }
        if raw.is_null() {
            return Err(fail("could not open WinHTTP"));
        }
        let session = Internet(raw);
        if WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS) == 0 {
            return Err(fail("could not set timeouts"));
        }
        let both = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        if WinHttpSetOption(
            session.0 as *const _,
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            &both as *const u32 as *const _,
            4,
        ) == 0
        {
            let tls12 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2;
            let _ = WinHttpSetOption(
                session.0 as *const _,
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                &tls12 as *const u32 as *const _,
                4,
            );
        }
        let host = wide(HOST);
        let connect = Internet(WinHttpConnect(session.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if connect.0.is_null() {
            return Err(fail("could not connect"));
        }
        let path = wide(PATH);
        let verb = wide("GET");
        let request = Internet(WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err(fail("could not open the request"));
        }
        let headers = wide(&format!(
            "User-Agent: Ankar/{CURRENT}\r\nAccept: application/vnd.github+json\r\n"
        ));
        if WinHttpAddRequestHeaders(
            request.0,
            headers.as_ptr(),
            u32::MAX,
            WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
        ) == 0
        {
            return Err(fail("could not set headers"));
        }
        if WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) == 0 {
            return Err(fail("could not send the request"));
        }
        if WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0 {
            return Err(fail("could not read the response"));
        }
        let mut status = 0u32;
        let mut len = 4u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status as *mut u32 as *mut _,
            &mut len,
            ptr::null_mut(),
        ) == 0
        {
            return Err(fail("could not read the HTTP status"));
        }
        if status != 200 {
            return Err(format!("GitHub returned HTTP {status}"));
        }
        let mut body = Vec::new();
        loop {
            if body.len() >= MAX_BODY {
                return Err("response too large".into());
            }
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(request.0, &mut avail) == 0 {
                return Err(fail("could not read the body"));
            }
            if avail == 0 {
                break;
            }
            let room = MAX_BODY - body.len();
            let want = usize::try_from(avail).unwrap_or(room).min(room);
            let mut buf = vec![0u8; want];
            let mut read = 0u32;
            if WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast(),
                u32::try_from(want).unwrap_or(0),
                &mut read,
            ) == 0
            {
                return Err(fail("could not read the body"));
            }
            let n = usize::try_from(read).unwrap_or(0).min(buf.len());
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
        if body.is_empty() {
            return Err("empty response".into());
        }
        String::from_utf8(body).map_err(|_| "response was not text".into())
    }
}

#[cfg(not(windows))]
fn https_get_latest() -> Result<String, String> {
    Err("update check is Windows-only".into())
}

fn dl_fail_line(lang: Language, err: &DlFail) -> String {
    match err {
        DlFail::Hash => t(lang, Key::UpdateHashMismatch).to_string(),
        DlFail::Host => t(lang, Key::UpdateBadHost).to_string(),
        DlFail::Other(detail) => i18n::fill(lang, Key::UpdateFailed, "{detail}", detail),
    }
}

pub fn cleanup_stale_downloads() {
    let dir = std::env::temp_dir().join("ankar-update");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let result = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(e) = result {
            log::warn!("update cleanup {}: {e}", path.display());
        }
    }
}

/// First hop and every redirect. HTTPS only, no userinfo, port 443, exact host.
pub(crate) fn parse_download_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://")?;
    if rest.starts_with('[') {
        return None;
    }
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, "/".to_string()),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return None;
    }
    let host = if let Some((host, port)) = authority.rsplit_once(':') {
        if port != "443" {
            return None;
        }
        host
    } else {
        authority
    };
    redirect_host_allowed(host).then(|| (host.to_string(), path))
}

pub(crate) fn redirect_host_allowed(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "github.com" | "objects.githubusercontent.com" | "release-assets.githubusercontent.com"
    )
}

/// `SHA256SUMS.txt`: 64 hex digits, then the file name (`*` marks binary mode).
pub(crate) fn sums_line_hash(text: &str, filename: &str) -> Option<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        if parts.next().is_some() || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let name = name.strip_prefix('*').unwrap_or(name);
        if name == filename {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub(crate) fn hash_matches(expected_hex: &str, digest: &[u8; 32]) -> bool {
    if expected_hex.len() != 64 {
        return false;
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut got = [0u8; 64];
    for (i, byte) in digest.iter().enumerate() {
        got[i * 2] = HEX[(byte >> 4) as usize];
        got[i * 2 + 1] = HEX[(byte & 0xf) as usize];
    }
    expected_hex.as_bytes().eq_ignore_ascii_case(&got)
}

fn run_download(offer: &Offer, tx: &std::sync::mpsc::Sender<DlMsg>, ctx: &egui::Context) -> Result<std::path::PathBuf, DlFail> {
    #[cfg(windows)]
    {
        run_download_windows(offer, tx, ctx)
    }
    #[cfg(not(windows))]
    {
        let _ = (offer, tx, ctx);
        Err(DlFail::Other("update install is Windows-only".into()))
    }
}

fn spawn_installer(path: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_BREAKAWAY_FROM_JOB;
        let mut cmd = std::process::Command::new(path);
        cmd.args(["/S", "/RELAUNCH"]);
        cmd.stdin(std::process::Stdio::null());
        cmd.stdout(std::process::Stdio::null());
        cmd.stderr(std::process::Stdio::null());
        // The child job kills whatever is still in it when Ankar exits.
        cmd.creation_flags(CREATE_BREAKAWAY_FROM_JOB);
        cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("update install is Windows-only".into())
    }
}

#[cfg(windows)]
fn run_download_windows(
    offer: &Offer,
    tx: &std::sync::mpsc::Sender<DlMsg>,
    ctx: &egui::Context,
) -> Result<std::path::PathBuf, DlFail> {
    let setup_url = offer.setup_url.as_deref().ok_or_else(|| DlFail::Other("release has no installer".into()))?;
    let sums_url = offer.sums_url.as_deref().ok_or_else(|| DlFail::Other("release has no installer".into()))?;
    let name = format!("Ankar-Setup-{}.exe", offer.version);
    let dir = std::env::temp_dir().join("ankar-update");
    std::fs::create_dir_all(&dir).map_err(|e| DlFail::Other(e.to_string()))?;
    let sums = https_download_vec(sums_url, MAX_SUMS).map_err(net_fail)?;
    let text = String::from_utf8(sums).map_err(|_| DlFail::Other("SHA256SUMS was not text".into()))?;
    let expected = sums_line_hash(&text, &name).ok_or_else(|| DlFail::Other("SHA256SUMS has no matching line".into()))?;
    let path = dir.join(&name);
    let _ = std::fs::remove_file(&path);
    let fetched = https_download_file(setup_url, &path, MAX_INSTALLER, |got, total| {
        let _ = tx.send(DlMsg::Progress(Progress { got, total, verifying: false }));
        ctx.request_repaint();
    });
    if let Err(err) = fetched {
        let _ = std::fs::remove_file(&path);
        return Err(net_fail(err));
    }
    let _ = tx.send(DlMsg::Progress(Progress { got: 0, total: None, verifying: true }));
    ctx.request_repaint();
    let digest = match sha256_file(&path) {
        Ok(digest) => digest,
        Err(detail) => {
            let _ = std::fs::remove_file(&path);
            return Err(DlFail::Other(detail));
        }
    };
    if !hash_matches(&expected, &digest) {
        let _ = std::fs::remove_file(&path);
        return Err(DlFail::Hash);
    }
    Ok(path)
}

fn net_fail(err: NetErr) -> DlFail {
    match err {
        NetErr::Host => DlFail::Host,
        NetErr::Other(detail) => DlFail::Other(detail),
    }
}

enum NetErr {
    Host,
    Other(String),
}

#[cfg(windows)]
fn https_download_vec(url: &str, max: u64) -> Result<Vec<u8>, NetErr> {
    let mut body = Vec::new();
    https_fetch(
        url,
        max,
        &mut |chunk: &[u8]| {
            body.extend_from_slice(chunk);
            Ok(())
        },
        &mut |_, _| {},
    )?;
    Ok(body)
}

#[cfg(windows)]
fn https_download_file(
    url: &str,
    path: &std::path::Path,
    max: u64,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<(), NetErr> {
    use std::io::Write;
    let mut file = std::fs::File::create(path).map_err(|e| NetErr::Other(e.to_string()))?;
    https_fetch(
        url,
        max,
        &mut |chunk: &[u8]| file.write_all(chunk).map_err(|e| e.to_string()),
        &mut progress,
    )?;
    file.sync_all().map_err(|e| NetErr::Other(e.to_string()))?;
    Ok(())
}

#[cfg(windows)]
fn https_fetch(
    url: &str,
    max: u64,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), NetErr> {
    use std::ptr;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, ERROR_WINHTTP_TIMEOUT,
        INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
        WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_FLAG_SECURE,
        WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
        WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_SECURE_PROTOCOLS,
        WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
    };

    struct Internet(*mut core::ffi::c_void);
    impl Drop for Internet {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn fail(what: &str) -> NetErr {
        let code = unsafe { GetLastError() };
        if code == ERROR_WINHTTP_TIMEOUT {
            NetErr::Other("timed out".into())
        } else {
            NetErr::Other(format!("{what} ({code})"))
        }
    }

    fn query_status(request: *mut core::ffi::c_void) -> Result<u32, NetErr> {
        let mut status = 0u32;
        let mut len = 4u32;
        let ok = unsafe {
            WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                &mut status as *mut u32 as *mut _,
                &mut len,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(fail("could not read the HTTP status"));
        }
        Ok(status)
    }

    fn query_wide(request: *mut core::ffi::c_void, info: u32) -> Option<String> {
        let mut buf = [0u16; 4096];
        let mut len = (buf.len() * 2) as u32;
        let ok = unsafe {
            WinHttpQueryHeaders(
                request,
                info,
                ptr::null(),
                buf.as_mut_ptr().cast(),
                &mut len,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        let nchars = (len as usize / 2).min(buf.len());
        let text = String::from_utf16_lossy(&buf[..nchars]);
        let text = text.trim_end_matches('\0').trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    // SAFETY: WinHTTP handles are closed on drop. Wide strings are null-terminated and live for
    // the call. Read buffers are sized to the count WinHTTP just reported. Redirects are not
    // followed by WinHTTP; each hop is checked against the host allowlist first.
    unsafe {
        let ua = wide(&format!("Ankar/{CURRENT}"));
        let mut raw = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        );
        if raw.is_null() {
            raw = WinHttpOpen(ua.as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, ptr::null(), ptr::null(), 0);
        }
        if raw.is_null() {
            return Err(fail("could not open WinHTTP"));
        }
        let session = Internet(raw);
        if WinHttpSetTimeouts(session.0, DOWNLOAD_TIMEOUT_MS, DOWNLOAD_TIMEOUT_MS, DOWNLOAD_TIMEOUT_MS, DOWNLOAD_TIMEOUT_MS) == 0 {
            return Err(fail("could not set timeouts"));
        }
        let both = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        if WinHttpSetOption(
            session.0 as *const _,
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            &both as *const u32 as *const _,
            4,
        ) == 0
        {
            let tls12 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2;
            let _ = WinHttpSetOption(
                session.0 as *const _,
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                &tls12 as *const u32 as *const _,
                4,
            );
        }

        let mut current = url.to_string();
        for hop in 0..=MAX_REDIRECTS {
            let Some((host, path)) = parse_download_url(&current) else {
                log::warn!("update download blocked a non-allowlisted host");
                return Err(NetErr::Host);
            };
            let host_w = wide(&host);
            let connect = Internet(WinHttpConnect(
                session.0,
                host_w.as_ptr(),
                INTERNET_DEFAULT_HTTPS_PORT,
                0,
            ));
            if connect.0.is_null() {
                return Err(fail("could not connect"));
            }
            let path_w = wide(&path);
            let verb = wide("GET");
            let request = Internet(WinHttpOpenRequest(
                connect.0,
                verb.as_ptr(),
                path_w.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            ));
            if request.0.is_null() {
                return Err(fail("could not open the request"));
            }
            let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            if WinHttpSetOption(
                request.0 as *const _,
                WINHTTP_OPTION_REDIRECT_POLICY,
                &never as *const u32 as *const _,
                4,
            ) == 0
            {
                return Err(fail("could not disable redirects"));
            }
            let headers = wide(&format!("User-Agent: Ankar/{CURRENT}\r\n"));
            if WinHttpAddRequestHeaders(
                request.0,
                headers.as_ptr(),
                u32::MAX,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            ) == 0
            {
                return Err(fail("could not set headers"));
            }
            if WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) == 0 {
                return Err(fail("could not send the request"));
            }
            if WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0 {
                return Err(fail("could not read the response"));
            }
            let status = query_status(request.0)?;
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if hop == MAX_REDIRECTS {
                    return Err(NetErr::Other("too many redirects".into()));
                }
                let loc = query_wide(request.0, WINHTTP_QUERY_LOCATION).ok_or_else(|| NetErr::Other("redirect had no location".into()))?;
                current = resolve_redirect(&host, &loc);
                continue;
            }
            if status != 200 {
                return Err(NetErr::Other(format!("download returned HTTP {status}")));
            }
            let announced = query_wide(request.0, WINHTTP_QUERY_CONTENT_LENGTH).and_then(|s| s.parse::<u64>().ok());
            if announced.is_some_and(|n| n > max) {
                return Err(NetErr::Other("download is larger than the limit".into()));
            }
            let mut got = 0u64;
            let mut reported = 0u64;
            loop {
                let mut avail = 0u32;
                if WinHttpQueryDataAvailable(request.0, &mut avail) == 0 {
                    return Err(fail("could not read the body"));
                }
                if avail == 0 {
                    break;
                }
                let room = max.saturating_sub(got);
                if room == 0 {
                    return Err(NetErr::Other("download is larger than the limit".into()));
                }
                let want = usize::try_from(avail).unwrap_or(room as usize).min(room as usize).min(64 * 1024);
                let mut buf = vec![0u8; want];
                let mut read = 0u32;
                if WinHttpReadData(request.0, buf.as_mut_ptr().cast(), u32::try_from(want).unwrap_or(0), &mut read) == 0 {
                    return Err(fail("could not read the body"));
                }
                let n = usize::try_from(read).unwrap_or(0).min(buf.len());
                if n == 0 {
                    break;
                }
                sink(&buf[..n]).map_err(NetErr::Other)?;
                got += n as u64;
                if reported == 0 || got.saturating_sub(reported) >= 256 * 1024 {
                    reported = got;
                    progress(got, announced);
                }
            }
            progress(got, announced.or(Some(got)));
            return Ok(());
        }
        Err(NetErr::Other("too many redirects".into()))
    }
}

fn resolve_redirect(current_host: &str, location: &str) -> String {
    let loc = location.trim();
    if loc.starts_with("https://") || loc.starts_with("http://") {
        loc.to_string()
    } else if let Some(path) = loc.strip_prefix('/') {
        format!("https://{current_host}/{path}")
    } else {
        loc.to_string()
    }
}

#[cfg(windows)]
fn sha256_file(path: &std::path::Path) -> Result<[u8; 32], String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::open()?;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n])?;
    }
    hasher.finish()
}

#[cfg(all(windows, test))]
fn sha256_bytes(data: &[u8]) -> Result<[u8; 32], String> {
    let mut hasher = Sha256::open()?;
    hasher.update(data)?;
    hasher.finish()
}

#[cfg(windows)]
struct Sha256 {
    alg: windows_sys::Win32::Security::Cryptography::BCRYPT_ALG_HANDLE,
    hash: windows_sys::Win32::Security::Cryptography::BCRYPT_HASH_HANDLE,
    // CNG writes through this buffer for the life of `hash`. It must not move or drop early.
    #[allow(dead_code)]
    object: Vec<u8>,
}

#[cfg(windows)]
impl Sha256 {
    fn open() -> Result<Self, String> {
        use std::ptr;
        use windows_sys::Win32::Security::Cryptography::{
            BCryptCreateHash, BCryptOpenAlgorithmProvider, BCRYPT_HASH_LENGTH,
            BCRYPT_OBJECT_LENGTH, BCRYPT_SHA256_ALGORITHM,
        };
        unsafe {
            let mut alg = ptr::null_mut();
            let status = BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_SHA256_ALGORITHM, ptr::null(), 0);
            if status < 0 {
                return Err(format!("could not open SHA-256 ({status})"));
            }
            let obj_len = bcrypt_u32(alg, BCRYPT_OBJECT_LENGTH)?;
            let hash_len = bcrypt_u32(alg, BCRYPT_HASH_LENGTH)?;
            if obj_len == 0 || obj_len > 4096 || hash_len != 32 {
                let _ = windows_sys::Win32::Security::Cryptography::BCryptCloseAlgorithmProvider(alg, 0);
                return Err("unexpected SHA-256 sizes".into());
            }
            let mut object = vec![0u8; obj_len as usize];
            let mut hash = ptr::null_mut();
            let status = BCryptCreateHash(alg, &mut hash, object.as_mut_ptr(), obj_len, ptr::null(), 0, 0);
            if status < 0 {
                let _ = windows_sys::Win32::Security::Cryptography::BCryptCloseAlgorithmProvider(alg, 0);
                return Err(format!("could not create SHA-256 ({status})"));
            }
            Ok(Self { alg, hash, object })
        }
    }

    fn update(&mut self, data: &[u8]) -> Result<(), String> {
        if data.is_empty() {
            return Ok(());
        }
        let status = unsafe {
            windows_sys::Win32::Security::Cryptography::BCryptHashData(
                self.hash,
                data.as_ptr(),
                u32::try_from(data.len()).unwrap_or(u32::MAX),
                0,
            )
        };
        if status < 0 {
            return Err(format!("could not hash ({status})"));
        }
        Ok(())
    }

    fn finish(self) -> Result<[u8; 32], String> {
        let mut out = [0u8; 32];
        let status = unsafe {
            windows_sys::Win32::Security::Cryptography::BCryptFinishHash(self.hash, out.as_mut_ptr(), 32, 0)
        };
        if status < 0 {
            return Err(format!("could not finish SHA-256 ({status})"));
        }
        Ok(out)
    }
}

#[cfg(windows)]
impl Drop for Sha256 {
    fn drop(&mut self) {
        use windows_sys::Win32::Security::Cryptography::{BCryptCloseAlgorithmProvider, BCryptDestroyHash};
        unsafe {
            if !self.hash.is_null() {
                BCryptDestroyHash(self.hash);
            }
            if !self.alg.is_null() {
                BCryptCloseAlgorithmProvider(self.alg, 0);
            }
        }
    }
}

#[cfg(windows)]
fn bcrypt_u32(
    handle: windows_sys::Win32::Security::Cryptography::BCRYPT_HANDLE,
    property: windows_sys::core::PCWSTR,
) -> Result<u32, String> {
    use windows_sys::Win32::Security::Cryptography::BCryptGetProperty;
    let mut value = 0u32;
    let mut cb = 0u32;
    let status = unsafe { BCryptGetProperty(handle, property, &mut value as *mut u32 as *mut u8, 4, &mut cb, 0) };
    if status < 0 {
        return Err(format!("could not read a hash property ({status})"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{
        "tag_name": "v0.1.10",
        "draft": false,
        "prerelease": false,
        "html_url": "https://github.com/MtGhozt/Ankar/releases/tag/v0.1.10",
        "assets": [
            {"name": "notes.txt", "browser_download_url": "https://example.com/notes.txt"},
            {"name": "Ankar-Setup-0.1.10.exe", "browser_download_url": "https://github.com/MtGhozt/Ankar/releases/download/v0.1.10/Ankar-Setup-0.1.10.exe"},
            {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/MtGhozt/Ankar/releases/download/v0.1.10/SHA256SUMS.txt"}
        ]
    }"#;

    #[test]
    fn newer_version_is_numeric() {
        assert!(version_is_newer("0.1.10", "0.1.9"));
        assert!(version_is_newer("v0.1.10", "0.1.9"));
        assert!(version_is_newer("1.0.0", "0.9.9"));
        assert!(version_is_newer("0.2", "0.1.9"));
        assert!(!version_is_newer("0.1.9", "0.1.9"));
        assert!(!version_is_newer("0.1.9", "0.1.10"));
        assert!(!version_is_newer("0.1", "0.1.0"));
        assert!(!version_is_newer("0.1.0", "0.1"));
        assert!(!version_is_newer("beta", "0.1.0"));
        assert!(!version_is_newer("0.1.10-rc.1", "0.1.9"));
    }

    #[test]
    fn release_json_parses_tag_and_assets() {
        let parsed = parse_latest(FIXTURE).unwrap();
        assert_eq!(parsed.version, "0.1.10");
        assert!(!parsed.draft);
        assert!(!parsed.prerelease);
        assert_eq!(parsed.notes_url, "https://github.com/MtGhozt/Ankar/releases/tag/v0.1.10");
        assert_eq!(
            parsed.setup_url.as_deref(),
            Some("https://github.com/MtGhozt/Ankar/releases/download/v0.1.10/Ankar-Setup-0.1.10.exe")
        );
        assert_eq!(
            parsed.sums_url.as_deref(),
            Some("https://github.com/MtGhozt/Ankar/releases/download/v0.1.10/SHA256SUMS.txt")
        );
        let mut draft = parsed.clone();
        draft.draft = true;
        assert_eq!(decide(&draft, "0.1.0"), CheckResult::UpToDate);
        let mut pre = parsed.clone();
        pre.prerelease = true;
        assert_eq!(decide(&pre, "0.1.0"), CheckResult::UpToDate);
        assert!(matches!(decide(&parsed, "0.1.9"), CheckResult::Available(_)));
        assert_eq!(decide(&parsed, "0.1.10"), CheckResult::UpToDate);
        assert!(parse_latest(r#"{"draft":false}"#).is_err());
    }

    #[test]
    fn startup_check_waits_a_day() {
        let t = 1_700_000_000;
        assert!(check_is_due(None, t));
        assert!(!check_is_due(Some(t), t));
        assert!(!check_is_due(Some(t - CHECK_INTERVAL_SECS + 1), t));
        assert!(check_is_due(Some(t - CHECK_INTERVAL_SECS), t));
        assert!(check_is_due(Some(t - CHECK_INTERVAL_SECS - 5), t));
        assert!(!check_is_due(Some(t + 60), t));
        assert!(startup_check_wanted(true, false, None, t));
        assert!(!startup_check_wanted(true, true, None, t), "portable never auto-checks");
        assert!(!startup_check_wanted(false, false, None, t));
    }

    #[test]
    fn sha256sums_line_matches_the_installer_name() {
        let text = "\
# comment
not-a-hash
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  Ankar-Setup-1.2.3.exe
ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff *other.exe
";
        assert_eq!(
            sums_line_hash(text, "Ankar-Setup-1.2.3.exe").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert!(sums_line_hash(text, "missing.exe").is_none());
        let star = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA *Ankar-Setup-1.2.3.exe\n";
        assert_eq!(
            sums_line_hash(star, "Ankar-Setup-1.2.3.exe").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert!(sums_line_hash(star, "Ankar-Setup-1.2.3.exe\n").is_none());
    }

    #[test]
    fn redirect_host_allowlist() {
        assert!(parse_download_url("https://github.com/MtGhozt/Ankar/releases/download/v1/Ankar-Setup-1.exe").is_some());
        assert!(parse_download_url("https://objects.githubusercontent.com/a/b").is_some());
        assert!(parse_download_url("https://release-assets.githubusercontent.com/a").is_some());
        assert!(parse_download_url("https://GitHub.com/a").is_some());
        assert!(parse_download_url("https://github.com:443/a").is_some());
        assert!(parse_download_url("http://github.com/a").is_none());
        assert!(parse_download_url("https://github.com:8443/a").is_none());
        assert!(parse_download_url("https://api.github.com/repos").is_none());
        assert!(parse_download_url("https://evil.com/a").is_none());
        assert!(parse_download_url("https://github.com.evil.com/a").is_none());
        assert!(parse_download_url("https://user@github.com/a").is_none());
        assert!(parse_download_url("https://objects.githubusercontent.com.evil.com/a").is_none());
        assert!(parse_download_url("https://release-assets.githubusercontent.com.evil.com/a").is_none());
    }

    #[test]
    fn release_notes_sanitized_cut_bounded_and_stripped() {
        let json = serde_json::json!({
            "tag_name": "v0.3.0",
            "draft": false,
            "prerelease": false,
            "body": "# Title\r\n- **Bold** item with `code` and [link](https://evil.example)\u{0007}\n## Instalar\nHidden"
        })
        .to_string();
        let parsed = parse_latest(&json).unwrap();
        assert!(!parsed.notes.contains("Instalar"));
        assert!(!parsed.notes.contains("Hidden"));
        assert!(!parsed.notes.contains('\u{0007}'));
        assert!(!parsed.notes.contains('\r'));
        let lines = parse_notes_lines(&parsed.notes);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], NoteLine::Heading(vec![NoteSpan { text: "Title".into(), bold: false }]));
        assert_eq!(
            lines[1],
            NoteLine::Bullet(vec![
                NoteSpan { text: "Bold".into(), bold: true },
                NoteSpan { text: " item with code and link".into(), bold: false },
            ])
        );

        let empty = parse_latest(r#"{"tag_name":"v0.3.0","body":""}"#).unwrap();
        assert!(empty.notes.is_empty());

        let long = "é".repeat(MAX_NOTES_BYTES);
        let bounded = sanitize_release_notes(&long);
        assert!(bounded.len() <= MAX_NOTES_BYTES);
        assert!(std::str::from_utf8(bounded.as_bytes()).is_ok());

        let sample = sample_offer();
        assert!(!sample.notes.contains("Instalar"));
        assert!(!sample.notes.contains("Esta sección"));
    }

    #[test]
    fn hash_comparison_rejects_a_different_digest() {
        let digest = [
            0xab, 0xcd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x11,
        ];
        let hex = "abcd000000000000000000000000000000000000000000000000000000000011";
        assert!(hash_matches(hex, &digest));
        assert!(hash_matches(&hex.to_ascii_uppercase(), &digest));
        let mut bad = digest;
        bad[0] ^= 1;
        assert!(!hash_matches(hex, &bad));
        assert!(!hash_matches("abcd", &digest));
        assert!(!hash_matches("", &digest));
    }

    #[cfg(windows)]
    #[test]
    fn bcrypt_sha256_of_abc() {
        let got = sha256_bytes(b"abc").unwrap();
        assert!(hash_matches(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            &got
        ));
    }
}
