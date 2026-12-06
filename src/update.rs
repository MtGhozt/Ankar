//! GitHub release check. One HTTPS GET, no other network, no identifiers.
//! Download and install are Step 4 (`begin_update_and_restart`).

use crate::i18n::{self, t, Key, Language};
use egui::{CornerRadius, CursorIcon, Sense, Stroke, Ui, Vec2};
use serde::Deserialize;
use serde::Serialize;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{SystemTime, UNIX_EPOCH};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const HOST: &str = "api.github.com";
const PATH: &str = "/repos/MtGhozt/Ankar/releases/latest";
pub(crate) const CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;
const TIMEOUT_MS: i32 = 10_000;
const MAX_BODY: usize = 512 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub notes_url: String,
    pub setup_url: Option<String>,
    pub sums_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedRelease {
    pub version: String,
    pub draft: bool,
    pub prerelease: bool,
    pub notes_url: String,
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

pub struct UpdateState {
    disk: Disk,
    phase: Phase,
    rx: Option<Receiver<Result<CheckResult, String>>>,
    auto_done: bool,
    popover: bool,
    block_outside: bool,
    anchor: egui::Rect,
    coming_soon: bool,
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
            coming_soon: false,
        }
    }

    /// Startup check, at most once per process and once per 24 h. Never blocks.
    pub fn tick(&mut self, ctx: &egui::Context, check_on_startup: bool) {
        self.poll();
        if self.auto_done {
            return;
        }
        self.auto_done = true;
        if check_on_startup && check_is_due(self.disk.last_check_unix, now_unix()) {
            self.spawn(ctx);
        }
    }

    /// Settings button: ignores the toggle and the 24 h throttle.
    pub fn check_now(&mut self, ctx: &egui::Context) {
        self.spawn(ctx);
    }

    /// Step 4 replaces this body: download the setup exe, check SHA256SUMS, install, restart.
    pub fn begin_update_and_restart(&mut self) {
        self.coming_soon = true;
    }

    pub fn draw_settings(&mut self, ui: &mut Ui, lang: Language) {
        let busy = self.rx.is_some();
        let button = ui.add_enabled(
            !busy,
            egui::Button::new(t(lang, if busy { Key::UpdateChecking } else { Key::CheckUpdatesNow })),
        );
        if button.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if button.clicked() {
            self.check_now(ui.ctx());
        }
        let line = match &self.phase {
            Phase::Idle => None,
            Phase::Checking => Some(t(lang, Key::UpdateChecking).to_string()),
            Phase::UpToDate => Some(t(lang, Key::UpdateUpToDate).to_string()),
            Phase::Available(offer) => {
                Some(i18n::fill(lang, Key::UpdateAvailable, "{version}", &offer.version))
            }
            Phase::Failed(detail) => {
                Some(i18n::fill(lang, Key::UpdateCheckFailed, "{detail}", detail))
            }
        };
        if let Some(line) = line {
            ui.add_space(4.0);
            ui.label(crate::ui_theme::text_sub(line));
        }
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
            crate::ui_theme::ACCENT,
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
            crate::ui_theme::ACCENT,
        );
        let (rect, resp) = ui.allocate_exact_size(
            Vec2::new(galley.size().x + 16.0, 22.0),
            Sense::click(),
        );
        let bg = if resp.hovered() || self.popover {
            crate::ui_theme::ACCENT.gamma_multiply(0.28)
        } else {
            crate::ui_theme::ACCENT.gamma_multiply(0.16)
        };
        ui.painter().rect_filled(rect, CornerRadius::same(11), bg);
        ui.painter().galley(
            egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
            galley,
            crate::ui_theme::ACCENT,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.popover = !self.popover;
            self.block_outside = self.popover;
            self.coming_soon = false;
        }
        self.anchor = rect;
    }

    pub fn draw_popover(&mut self, ui: &mut Ui, lang: Language) {
        if !self.popover || self.visible_version().is_none() {
            return;
        }
        let anchor = self.anchor;
        let mut close = false;
        let mut later = false;
        let mut notes = false;
        let mut restart = false;
        let coming = self.coming_soon;
        let version = self.visible_version().unwrap_or("").to_string();
        let area = egui::Area::new(ui.scope_id().with("ankar_update_popover"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(egui::pos2(anchor.right(), anchor.bottom() + 4.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(crate::ui_theme::SURFACE_2)
                    .stroke(Stroke::new(1.0, crate::ui_theme::CHIP_BORDER))
                    .corner_radius(CornerRadius::same(crate::ui_theme::RADIUS_POPUP))
                    .shadow(crate::ui_theme::popup_shadow())
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_min_width(220.0);
                        ui.set_max_width(260.0);
                        ui.label(crate::ui_theme::text_title(i18n::fill(
                            lang,
                            Key::UpdateAvailable,
                            "{version}",
                            &version,
                        )));
                        ui.add_space(8.0);
                        let link = ui.add(
                            egui::Button::new(
                                egui::RichText::new(t(lang, Key::ReleaseNotes))
                                    .color(crate::ui_theme::ACCENT),
                            )
                            .frame(false),
                        );
                        hand(ui, &link);
                        notes = link.clicked();
                        let go = ui.button(t(lang, Key::UpdateRestart));
                        hand(ui, &go);
                        restart = go.clicked();
                        let wait = ui.button(t(lang, Key::Later));
                        hand(ui, &wait);
                        later = wait.clicked();
                        if coming {
                            ui.add_space(4.0);
                            ui.label(crate::ui_theme::text_sub(t(lang, Key::UpdateComingSoon)));
                        }
                    })
                    .response
                    .rect
            })
            .response
            .rect;

        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            close = true;
        }
        let outside = ui.ctx().input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| !area.contains(p) && !anchor.contains(p))
        });
        if self.block_outside {
            self.block_outside = false;
        } else if outside {
            close = true;
        }
        if notes {
            self.open_notes();
        }
        if restart {
            self.begin_update_and_restart();
        }
        if later {
            self.later();
        } else if close {
            self.popover = false;
        }
    }

    fn visible_version(&self) -> Option<&str> {
        match &self.phase {
            Phase::Available(offer) if self.disk.dismissed.as_deref() != Some(offer.version.as_str()) => {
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
        self.coming_soon = false;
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
        self.coming_soon = false;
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
    let setup_url = asset_url(&v, &format!("Ankar-Setup-{version}.exe"));
    let sums_url = asset_url(&v, "SHA256SUMS.txt");
    Ok(ParsedRelease { version, draft, prerelease, notes_url, setup_url, sums_url })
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
    }
}
