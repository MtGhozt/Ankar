//! Read-only agent quota limits queried directly from each agent's own CLI.
//! Never reads tokens/keys/auth files, never calls private endpoints, never spends quota,
//! never logs command output or account data. Results stay in memory only.
//!
//! Sources checked on this PC:
//! - Antigravity: `agy usage --json` -> `command.data.groups[].buckets[]`.
//! - Copilot CLI 1.0.129: `copilot --headless --stdio --no-auto-update` with Content-Length
//!   framed JSON-RPC 2.0 `account.getQuota` -> `result.quotaSnapshots`.
//! - Junie: no quota command or non-secret local file -> `LimitState::NoData`.
//! - OpenCode: `opencode stats` reports local token totals only (Go API needs a key) -> `LimitState::NoData`.

use crate::agent_history::HistoryAgent;
use crate::config::Config;
use crate::layout::{Tab, Workspace};
use crate::logos;
use crate::i18n::{self, t, Key as I18nKey, Language};
use crate::stats::format::format_tokens;
use crate::stats::loader::{StatsLoader, StatsRange};
use crate::stats::{AgentFilter, AnkarStatsStore, ModelRow, Source, StatsSnapshot, Tokens};
use crate::ui_theme;
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Sense, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const REFRESH_COOLDOWN: Duration = Duration::from_secs(5 * 60);
const CLI_TIMEOUT: Duration = Duration::from_secs(15);

pub const COLOR_GREEN: Color32 = Color32::from_rgb(0x40, 0xE0, 0x50);
pub const COLOR_YELLOW: Color32 = Color32::from_rgb(0xF5, 0xC5, 0x42);
pub const COLOR_GREY: Color32 = Color32::from_rgb(0x5A, 0x5A, 0x5A);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitState {
    Loading,
    Ok,
    Unlimited,
    NoData,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bucket {
    pub group: String,
    pub window: String,
    /// Fraction remaining, clamped to `0.0..=1.0`.
    pub remaining: f32,
    pub resets_at: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AgentLimits {
    #[allow(dead_code)]
    pub agent: HistoryAgent,
    pub buckets: Vec<Bucket>,
    pub fetched_at: Option<Instant>,
    pub state: LimitState,
}

impl AgentLimits {
    pub fn empty(agent: HistoryAgent, state: LimitState) -> Self {
        Self {
            agent,
            buckets: Vec::new(),
            fetched_at: None,
            state,
        }
    }

    pub fn lowest_remaining(&self) -> Option<f32> {
        self.buckets
            .iter()
            .map(|b| b.remaining)
            .reduce(f32::min)
    }

    /// Dot colour follows the bucket with the least left (preserving last good value on error/loading).
    pub fn dot_color(&self) -> Color32 {
        if let Some(low) = self.lowest_remaining() {
            return limit_color_for_fraction(low);
        }
        match self.state {
            LimitState::Unlimited => COLOR_GREEN,
            LimitState::Loading | LimitState::NoData | LimitState::Failed => COLOR_GREY,
            LimitState::Ok => COLOR_GREY,
        }
    }
}

/// Colour thresholds: `> 40%` green, `<= 40%` yellow, `<= 15%` red (`NEEDS`).
pub fn limit_color_for_fraction(remaining: f32) -> Color32 {
    let pct = (remaining.clamp(0.0, 1.0) * 100.0).round() as i32;
    if pct <= 15 {
        ui_theme::NEEDS
    } else if pct <= 40 {
        COLOR_YELLOW
    } else {
        COLOR_GREEN
    }
}

pub fn should_refresh(
    last_attempt: Option<Instant>,
    now: Instant,
    inflight: bool,
    force: bool,
) -> bool {
    if inflight {
        return false;
    }
    if force {
        return true;
    }
    match last_attempt {
        None => true,
        Some(prev) => now.saturating_duration_since(prev) >= REFRESH_COOLDOWN,
    }
}

/// Parse `agy usage --json` output (`command.data.groups[].buckets[]`).
pub(crate) fn parse_antigravity_usage(json: &str) -> Result<Vec<Bucket>, ()> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| ())?;
    let groups = v
        .get("command")
        .and_then(|c| c.get("data"))
        .and_then(|d| d.get("groups"))
        .and_then(|g| g.as_array())
        .ok_or(())?;
    let mut out = Vec::new();
    for g in groups {
        let group = g
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let Some(buckets) = g.get("buckets").and_then(|b| b.as_array()) else {
            continue;
        };
        for b in buckets {
            let Some(frac) = b.get("remaining_fraction").and_then(|f| f.as_f64()) else {
                continue;
            };
            if !frac.is_finite() {
                continue;
            }
            let window = b
                .get("window")
                .and_then(|w| w.as_str())
                .unwrap_or("")
                .to_string();
            let resets_at = b
                .get("reset_time")
                .and_then(|r| r.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            out.push(Bucket {
                group: group.clone(),
                window,
                remaining: (frac as f32).clamp(0.0, 1.0),
                resets_at,
            });
        }
    }
    Ok(out)
}

/// Parse Copilot CLI JSON-RPC `account.getQuota` response.
pub(crate) fn parse_copilot_quota(json: &str) -> Result<(LimitState, Vec<Bucket>), ()> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| ())?;
    let snaps = v
        .get("result")
        .and_then(|r| r.get("quotaSnapshots"))
        .and_then(|q| q.as_object())
        .ok_or(())?;
    let mut limited = Vec::new();
    let mut saw_unlimited = false;
    for (key, snap) in snaps {
        let has_quota = snap
            .get("hasQuota")
            .and_then(|b| b.as_bool())
            .unwrap_or(true);
        if !has_quota {
            continue;
        }
        let is_unlim = snap
            .get("isUnlimitedEntitlement")
            .and_then(|b| b.as_bool())
            .unwrap_or(false)
            || snap
                .get("entitlementRequests")
                .and_then(|n| n.as_i64())
                .is_some_and(|n| n < 0);
        if is_unlim {
            saw_unlimited = true;
            continue;
        }
        let Some(pct) = snap.get("remainingPercentage").and_then(|p| p.as_f64()) else {
            continue;
        };
        if !pct.is_finite() {
            continue;
        }
        let group = match key.as_str() {
            "premium_interactions" => "Premium".to_string(),
            "chat" => "Chat".to_string(),
            "completions" => "Completions".to_string(),
            other => other.replace('_', " "),
        };
        let resets_at = snap
            .get("resetDate")
            .and_then(|r| r.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        limited.push(Bucket {
            group,
            window: "monthly".to_string(),
            remaining: (pct as f32 / 100.0).clamp(0.0, 1.0),
            resets_at,
        });
    }
    if !limited.is_empty() {
        Ok((LimitState::Ok, limited))
    } else if saw_unlimited {
        Ok((LimitState::Unlimited, Vec::new()))
    } else {
        Ok((LimitState::NoData, Vec::new()))
    }
}

fn history_agent_from_name(raw: &str) -> Option<HistoryAgent> {
    let low = raw.trim().to_ascii_lowercase();
    if low.contains("antigravity")
        || low
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| w == "agy")
    {
        Some(HistoryAgent::Antigravity)
    } else if low.contains("copilot") {
        Some(HistoryAgent::Copilot)
    } else if low.contains("junie") {
        Some(HistoryAgent::Junie)
    } else if low.contains("opencode") {
        Some(HistoryAgent::OpenCode)
    } else {
        None
    }
}

/// Identify which tracked agent (if any) a tab is running.
pub fn history_agent_for_tab(tab: &Tab) -> Option<HistoryAgent> {
    if let Some(a) = tab.agent.as_deref().filter(|s| !s.is_empty()) {
        if let Some(h) = history_agent_from_name(a) {
            return Some(h);
        }
    }
    if let Some(d) = tab.detected.as_deref().filter(|s| !s.is_empty()) {
        if let Some(h) = history_agent_from_name(d) {
            return Some(h);
        }
    }
    if let Some(cmd) = tab.command.as_deref() {
        if let Some(h) = history_agent_from_name(cmd) {
            return Some(h);
        }
    }
    None
}

/// Deduplicated list of agents currently running across all non-exited tabs in the window.
pub fn running_agents(workspace: &Workspace) -> Vec<HistoryAgent> {
    let mut out = Vec::new();
    for tab in &workspace.tabs {
        if tab.sessions.values().all(|s| s.is_exited()) && !tab.sessions.is_empty() {
            continue;
        }
        if let Some(agent) = history_agent_for_tab(tab) {
            if !out.contains(&agent) {
                out.push(agent);
            }
        }
    }
    out
}

fn kill_and_wait(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Run a hidden child process (no shell), killing only that child if `timeout` elapses.
pub(crate) fn run_with_timeout(mut cmd: Command, timeout: Duration) -> Result<String, ()> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|_| ())?;
    let stdout = child.stdout.take().ok_or(())?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        let mut reader = stdout;
        let _ = reader.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Err(());
                }
                let bytes = rx.recv_timeout(Duration::from_millis(500)).map_err(|_| ())?;
                return String::from_utf8(bytes).map_err(|_| ());
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_and_wait(&mut child);
                    return Err(());
                }
                thread::sleep(Duration::from_millis(40));
            }
            Err(_) => {
                kill_and_wait(&mut child);
                return Err(());
            }
        }
    }
}

fn fetch_antigravity(exe: &Path, timeout: Duration) -> (LimitState, Vec<Bucket>) {
    let mut cmd = Command::new(exe);
    cmd.args(["usage", "--json"]);
    let Ok(out) = run_with_timeout(cmd, timeout) else {
        return (LimitState::Failed, Vec::new());
    };
    match parse_antigravity_usage(&out) {
        Ok(buckets) if !buckets.is_empty() => (LimitState::Ok, buckets),
        Ok(_) => (LimitState::NoData, Vec::new()),
        Err(()) => (LimitState::Failed, Vec::new()),
    }
}

fn fetch_copilot(exe: &Path, timeout: Duration) -> (LimitState, Vec<Bucket>) {
    let mut cmd = Command::new(exe);
    cmd.args(["--headless", "--stdio", "--no-auto-update"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(mut child) = cmd.spawn() else {
        return (LimitState::Failed, Vec::new());
    };
    let Some(mut stdin) = child.stdin.take() else {
        kill_and_wait(&mut child);
        return (LimitState::Failed, Vec::new());
    };
    let Some(stdout) = child.stdout.take() else {
        kill_and_wait(&mut child);
        return (LimitState::Failed, Vec::new());
    };
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"account.getQuota","params":{}}"#;
    let frame = format!("Content-Length: {}\r\n\r\n{body}", body.len());
    if stdin.write_all(frame.as_bytes()).is_err() || stdin.flush().is_err() {
        kill_and_wait(&mut child);
        return (LimitState::Failed, Vec::new());
    }
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut header = String::new();
        let mut content_len = None;
        loop {
            header.clear();
            let Ok(n) = reader.read_line(&mut header) else {
                break;
            };
            if n == 0 {
                break;
            }
            let trimmed = header.trim();
            if trimmed.is_empty() {
                if let Some(len) = content_len {
                    if len == 0 || len > 1024 * 1024 {
                        break;
                    }
                    let mut buf = vec![0u8; len];
                    if reader.read_exact(&mut buf).is_ok() {
                        if let Ok(text) = String::from_utf8(buf) {
                            let _ = tx.send(text);
                        }
                    }
                    break;
                }
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
                content_len = rest.trim().parse::<usize>().ok();
            }
        }
    });
    let resp = rx.recv_timeout(timeout);
    kill_and_wait(&mut child);
    let Ok(json) = resp else {
        return (LimitState::Failed, Vec::new());
    };
    match parse_copilot_quota(&json) {
        Ok(res) => res,
        Err(()) => (LimitState::Failed, Vec::new()),
    }
}

fn fetch_agent(agent: HistoryAgent, command: &str) -> (LimitState, Vec<Bucket>) {
    match agent {
        HistoryAgent::Antigravity => match logos::resolve_command_path(command) {
            Some(exe) => fetch_antigravity(&exe, CLI_TIMEOUT),
            None => (LimitState::NoData, Vec::new()),
        },
        HistoryAgent::Copilot => match logos::resolve_command_path(command) {
            Some(exe) => fetch_copilot(&exe, CLI_TIMEOUT),
            None => (LimitState::NoData, Vec::new()),
        },
        HistoryAgent::Junie | HistoryAgent::OpenCode => (LimitState::NoData, Vec::new()),
    }
}

struct FetchMsg {
    agent: HistoryAgent,
    state: LimitState,
    buckets: Vec<Bucket>,
}

pub struct UsageLimits {
    entries: HashMap<HistoryAgent, AgentLimits>,
    inflight: HashSet<HistoryAgent>,
    last_attempt: HashMap<HistoryAgent, Instant>,
    seen_running: HashSet<HistoryAgent>,
    tx: Sender<FetchMsg>,
    rx: Receiver<FetchMsg>,
    pub(crate) demo: bool,
    pub(crate) demo_running: Vec<HistoryAgent>,
    pub(crate) open_agent: Option<HistoryAgent>,
    pub(crate) open_anchor: egui::Rect,
    pub(crate) just_opened: bool,
    pub(crate) models_loader: StatsLoader,
    pub(crate) models_snap: Option<(HistoryAgent, StatsSnapshot)>,
}

impl UsageLimits {
    pub fn new(ankar_stats: Arc<Mutex<AnkarStatsStore>>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            entries: HashMap::new(),
            inflight: HashSet::new(),
            last_attempt: HashMap::new(),
            seen_running: HashSet::new(),
            tx,
            rx,
            demo: false,
            demo_running: Vec::new(),
            open_agent: None,
            open_anchor: egui::Rect::NOTHING,
            just_opened: false,
            models_loader: StatsLoader::new(ankar_stats),
            models_snap: None,
        }
    }

    pub fn active_agents(&self, workspace: &Workspace) -> Vec<HistoryAgent> {
        if self.demo {
            self.demo_running.clone()
        } else {
            running_agents(workspace)
        }
    }

    pub fn get(&self, agent: HistoryAgent) -> Option<&AgentLimits> {
        self.entries.get(&agent)
    }

    pub fn sync_running(&mut self, ctx: &egui::Context, running: &[HistoryAgent], config: &Config) {
        if self.demo {
            return;
        }
        let current: HashSet<HistoryAgent> = running.iter().copied().collect();
        self.seen_running.retain(|a| current.contains(a));
        if self.open_agent.is_some_and(|a| !current.contains(&a)) {
            self.open_agent = None;
            set_open(ctx, false);
        }
        for &agent in running {
            if self.seen_running.insert(agent) {
                self.request(ctx, agent, config, false);
            }
        }
    }

    pub fn on_turn_ended(&mut self, ctx: &egui::Context, agent: HistoryAgent, config: &Config) {
        if !self.demo {
            self.request(ctx, agent, config, false);
        }
    }

    pub fn request(&mut self, ctx: &egui::Context, agent: HistoryAgent, config: &Config, force: bool) {
        if self.demo {
            return;
        }
        let now = Instant::now();
        let last = self.last_attempt.get(&agent).copied();
        let inflight = self.inflight.contains(&agent);
        if !should_refresh(last, now, inflight, force) {
            return;
        }
        if matches!(agent, HistoryAgent::Junie | HistoryAgent::OpenCode) {
            self.entries
                .entry(agent)
                .or_insert_with(|| AgentLimits::empty(agent, LimitState::NoData));
            self.last_attempt.insert(agent, now);
            return;
        }
        let cmd = crate::agent_history::resolve_resume_command(agent, config);
        self.last_attempt.insert(agent, now);
        self.inflight.insert(agent);
        self.entries
            .entry(agent)
            .or_insert_with(|| AgentLimits::empty(agent, LimitState::Loading));
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let spawned = thread::Builder::new()
            .name(format!("ankar-usage-{}", agent.as_str()))
            .spawn(move || {
                let (state, buckets) = fetch_agent(agent, &cmd);
                let _ = tx.send(FetchMsg {
                    agent,
                    state,
                    buckets,
                });
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.inflight.remove(&agent);
            let entry = self
                .entries
                .entry(agent)
                .or_insert_with(|| AgentLimits::empty(agent, LimitState::Failed));
            if entry.buckets.is_empty() && entry.state != LimitState::Unlimited {
                entry.state = LimitState::Failed;
            }
        }
    }

    pub fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            self.inflight.remove(&msg.agent);
            let entry = self
                .entries
                .entry(msg.agent)
                .or_insert_with(|| AgentLimits::empty(msg.agent, msg.state));
            match msg.state {
                LimitState::Failed => {
                    // Keep the last good value if we had one.
                    if entry.buckets.is_empty() && entry.state != LimitState::Unlimited {
                        entry.state = LimitState::Failed;
                    }
                }
                LimitState::Ok | LimitState::Unlimited | LimitState::NoData | LimitState::Loading => {
                    entry.state = msg.state;
                    entry.buckets = msg.buckets;
                    entry.fetched_at = Some(Instant::now());
                }
            }
        }
        if let Some(snap) = self.models_loader.poll() {
            if let Some(agent) = self.open_agent {
                self.models_snap = Some((agent, snap));
            }
        }
    }

    pub fn toggle_popover(&mut self, ctx: &egui::Context, agent: HistoryAgent, config: &Config) {
        if self.open_agent == Some(agent) {
            self.open_agent = None;
            set_open(ctx, false);
            return;
        }
        self.open_agent = Some(agent);
        self.just_opened = true;
        set_open(ctx, true);
        if !self.demo {
            self.request(ctx, agent, config, false);
            self.models_snap = None;
            self.models_loader.request(
                StatsRange::Days7,
                Some(AgentFilter {
                    source: Source::Ankar,
                    name: agent.display_name().to_string(),
                }),
                false,
            );
        }
    }

    pub fn popover_open(&self) -> bool {
        self.open_agent.is_some()
    }

    /// Synthetic sample data for `--open-menu usage`. Never runs any agent CLI command.
    pub(crate) fn load_sample(&mut self) {
        self.demo = true;
        self.demo_running = vec![
            HistoryAgent::Antigravity,
            HistoryAgent::Copilot,
            HistoryAgent::OpenCode,
        ];
        let now = Instant::now();
        self.entries.insert(
            HistoryAgent::Antigravity,
            AgentLimits {
                agent: HistoryAgent::Antigravity,
                buckets: vec![
                    Bucket {
                        group: "Gemini Models".into(),
                        window: "5h".into(),
                        remaining: 0.69,
                        resets_at: Some("2026-12-25T04:14:26Z".into()),
                    },
                    Bucket {
                        group: "Gemini Models".into(),
                        window: "weekly".into(),
                        remaining: 0.97,
                        resets_at: Some("2026-12-31T16:39:30Z".into()),
                    },
                ],
                fetched_at: Some(now - Duration::from_secs(12)),
                state: LimitState::Ok,
            },
        );
        self.entries.insert(
            HistoryAgent::Copilot,
            AgentLimits {
                agent: HistoryAgent::Copilot,
                buckets: vec![Bucket {
                    group: "Premium".into(),
                    window: "monthly".into(),
                    remaining: 0.28,
                    resets_at: Some("2027-01-01T00:00:00Z".into()),
                }],
                fetched_at: Some(now - Duration::from_secs(40)),
                state: LimitState::Ok,
            },
        );
        self.entries.insert(
            HistoryAgent::OpenCode,
            AgentLimits::empty(HistoryAgent::OpenCode, LimitState::NoData),
        );
        self.open_agent = Some(HistoryAgent::Antigravity);
        self.just_opened = false;
        let sample_models = StatsSnapshot {
            range: StatsRange::Days7,
            models: vec![
                ModelRow {
                    provider: "antigravity".into(),
                    model: "gemini-3.8-flash-n".into(),
                    steps: 64,
                    tokens: Tokens {
                        input: 1_420_000,
                        output: 158_000,
                        ..Tokens::default()
                    },
                    cost: 0.0,
                    agents: vec![("Antigravity".into(), 1_578_000)],
                },
                ModelRow {
                    provider: "antigravity".into(),
                    model: "gemini-2.5-pro".into(),
                    steps: 14,
                    tokens: Tokens {
                        input: 210_000,
                        output: 28_000,
                        ..Tokens::default()
                    },
                    cost: 0.0,
                    agents: vec![("Antigravity".into(), 238_000)],
                },
            ],
            ..StatsSnapshot::default()
        };
        self.models_snap = Some((HistoryAgent::Antigravity, sample_models));
    }

    pub fn draw_popover(
        &mut self,
        ctx: &egui::Context,
        config: &Config,
        logos: &mut logos::LogoAtlas,
    ) {
        let Some(agent) = self.open_agent else {
            set_open(ctx, false);
            return;
        };
        set_open(ctx, true);
        if self.models_loader.is_loading() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let lang = config.language;
        let screen = ctx.content_rect();
        let anchor_rect = if self.open_anchor.is_positive() {
            self.open_anchor
        } else {
            Rect::from_min_size(
                egui::pos2(screen.right() - 280.0, screen.top() + 8.0),
                Vec2::splat(22.0),
            )
        };
        let (pos, pop_w) = popover_layout(anchor_rect, screen);
        let frame_pad = (ui_theme::POPUP_INNER_PAD + ui_theme::STROKE) * 2.0;
        let max_scroll_h = (screen.bottom() - pos.y - 8.0 - frame_pad).max(80.0);
        let entry = self.entries.get(&agent).cloned();
        let inflight = self.inflight.contains(&agent);
        let models = self
            .models_snap
            .as_ref()
            .filter(|(a, _)| *a == agent)
            .map(|(_, s)| s.models.clone());
        let models_loading = self.models_loader.is_loading() && models.is_none();

        let mut close = false;
        let mut refresh = false;
        let area_id = egui::Id::unique("bar_usage_popover");
        let area = egui::Area::new(area_id)
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_TOP)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui_theme::popup_chrome_frame().show(ui, |ui| {
                    ui_theme::apply_popup_open_anim(ui, area_id);
                    ui.set_width(pop_w);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let draw_body = |ui: &mut egui::Ui| {
                            ui.set_width(pop_w);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;

                    // Header: logo, agent name, data age, refresh button.
                    ui.horizontal(|ui| {
                        let logo_rect = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover()).0;
                        let (icon, icon_color, key) = logos::agent_visual_named(agent.as_str(), config);
                        match key.and_then(|k| logos.get(ui.ctx(), k, 16.0)) {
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
                                    FontId::new(14.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
                                    icon_color,
                                );
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(agent.display_name())
                                .size(ui_theme::SIZE_UI)
                                .color(ui_theme::TEXT),
                        );
                        if let Some(secs) = entry
                            .as_ref()
                            .and_then(|e| e.fetched_at)
                            .map(|t| t.elapsed().as_secs())
                        {
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(format_age_short(secs))
                                    .size(ui_theme::SIZE_UI_SMALL)
                                    .color(ui_theme::TEXT_MUTED),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = t(lang, I18nKey::UsageRefresh);
                            let font = FontId::proportional(ui_theme::SIZE_UI_SMALL);
                            let sz = ui
                                .painter()
                                .layout_no_wrap(label.to_string(), font.clone(), ui_theme::TEXT_MUTED)
                                .size();
                            let (btn_r, btn_resp) = ui.allocate_exact_size(sz + Vec2::new(12.0, 6.0), Sense::click());
                            let fill = if btn_resp.hovered() { ui_theme::HOVER } else { ui_theme::BG };
                            ui.painter().rect(
                                btn_r,
                                CornerRadius::same(ui_theme::RADIUS_PILL),
                                fill,
                                Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().text(
                                btn_r.center(),
                                Align2::CENTER_CENTER,
                                label,
                                font,
                                if inflight { ui_theme::TEXT_MUTED } else { ui_theme::TEXT },
                            );
                            if btn_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if btn_resp.clicked() && !inflight {
                                refresh = true;
                            }
                        });
                    });

                    ui.add_space(8.0);
                    let (d1, _) = ui.allocate_exact_size(Vec2::new(pop_w, 1.0), Sense::hover());
                    ui.painter().rect_filled(d1, CornerRadius::ZERO, ui_theme::BORDER);
                    ui.add_space(8.0);

                    // Limit buckets.
                    match entry.as_ref() {
                        Some(e) if !e.buckets.is_empty() => {
                            for (i, b) in e.buckets.iter().enumerate() {
                                if i > 0 {
                                    ui.add_space(8.0);
                                }
                                let win_label = localized_window(lang, &b.window);
                                let title = if b.group.is_empty() {
                                    win_label.to_string()
                                } else {
                                    format!("{} · {win_label}", b.group)
                                };
                                ui.label(
                                    egui::RichText::new(title)
                                        .size(ui_theme::SIZE_UI_SMALL)
                                        .color(ui_theme::TEXT),
                                );
                                ui.add_space(3.0);
                                let (bar, _) = ui.allocate_exact_size(Vec2::new(pop_w, 4.0), Sense::hover());
                                ui.painter().rect_filled(bar, CornerRadius::same(2), ui_theme::BORDER);
                                let frac = b.remaining.clamp(0.0, 1.0);
                                if frac > 0.0 {
                                    let fill_r = Rect::from_min_size(
                                        bar.min,
                                        Vec2::new((bar.width() * frac).max(2.0), bar.height()),
                                    );
                                    ui.painter().rect_filled(
                                        fill_r,
                                        CornerRadius::same(2),
                                        limit_color_for_fraction(frac),
                                    );
                                }
                                ui.add_space(3.0);
                                let pct = (frac * 100.0).round() as i32;
                                let left_text = i18n::fill(lang, I18nKey::UsagePctLeft, "{pct}", &pct.to_string());
                                let right_text = b
                                    .resets_at
                                    .as_deref()
                                    .and_then(format_reset_local)
                                    .map(|r| i18n::fill(lang, I18nKey::UsageResetsAt, "{time}", &r))
                                    .unwrap_or_default();
                                let (meta_r, _) = ui.allocate_exact_size(Vec2::new(pop_w, 13.0), Sense::hover());
                                ui.painter().text(
                                    egui::pos2(meta_r.left(), meta_r.center().y),
                                    Align2::LEFT_CENTER,
                                    left_text,
                                    FontId::proportional(ui_theme::SIZE_UI_SMALL),
                                    ui_theme::TEXT_MUTED,
                                );
                                if !right_text.is_empty() {
                                    ui.painter().text(
                                        egui::pos2(meta_r.right(), meta_r.center().y),
                                        Align2::RIGHT_CENTER,
                                        right_text,
                                        FontId::proportional(ui_theme::SIZE_UI_SMALL),
                                        ui_theme::TEXT_MUTED,
                                    );
                                }
                            }
                        }
                        Some(e) if e.state == LimitState::Unlimited => {
                            ui.label(
                                egui::RichText::new(t(lang, I18nKey::UsageUnlimited))
                                    .size(ui_theme::SIZE_UI)
                                    .color(COLOR_GREEN),
                            );
                        }
                        Some(e) if e.state == LimitState::Loading => {
                            ui.label(
                                egui::RichText::new(t(lang, I18nKey::LoadingEllipsis))
                                    .size(ui_theme::SIZE_UI_SMALL)
                                    .color(ui_theme::TEXT_MUTED),
                            );
                        }
                        _ => {
                            ui.label(
                                egui::RichText::new(t(lang, I18nKey::UsageNoShare))
                                    .size(ui_theme::SIZE_UI_SMALL)
                                    .color(ui_theme::TEXT_MUTED),
                            );
                        }
                    }

                    // Divider + local 7-day models.
                    ui.add_space(10.0);
                    let (d2, _) = ui.allocate_exact_size(Vec2::new(pop_w, 1.0), Sense::hover());
                    ui.painter().rect_filled(d2, CornerRadius::ZERO, ui_theme::BORDER);
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(t(lang, I18nKey::UsageModels7d))
                            .size(ui_theme::SIZE_UI_SMALL)
                            .color(ui_theme::TEXT),
                    );
                    ui.label(
                        egui::RichText::new(t(lang, I18nKey::UsageLocalPcNote))
                            .size(10.0)
                            .color(ui_theme::TEXT_MUTED),
                    );
                    ui.add_space(4.0);
                    if models_loading {
                        ui.label(
                            egui::RichText::new(t(lang, I18nKey::LoadingEllipsis))
                                .size(ui_theme::SIZE_UI_SMALL)
                                .color(ui_theme::TEXT_MUTED),
                        );
                    } else if let Some(list) = models.filter(|l| !l.is_empty()) {
                        for m in list.iter().take(5) {
                            let (mr, _) = ui.allocate_exact_size(Vec2::new(pop_w, 18.0), Sense::hover());
                            let right_txt = format!(
                                "{} / {}",
                                format_tokens(m.tokens.input),
                                format_tokens(m.tokens.output),
                            );
                            ui.painter().text(
                                egui::pos2(mr.right(), mr.center().y),
                                Align2::RIGHT_CENTER,
                                &right_txt,
                                FontId::proportional(ui_theme::SIZE_UI_SMALL),
                                ui_theme::TEXT_MUTED,
                            );
                            let rw = ui
                                .painter()
                                .layout_no_wrap(
                                    right_txt,
                                    FontId::proportional(ui_theme::SIZE_UI_SMALL),
                                    ui_theme::TEXT_MUTED,
                                )
                                .size()
                                .x;
                            let name_max = (mr.width() - rw - 10.0).max(40.0);
                            let max_chars = (name_max / 6.2).floor().max(4.0) as usize;
                            let short_name = if m.model.chars().count() <= max_chars {
                                m.model.clone()
                            } else {
                                let mut s: String = m.model.chars().take(max_chars - 1).collect();
                                s.push('…');
                                s
                            };
                            ui.painter().text(
                                egui::pos2(mr.left(), mr.center().y),
                                Align2::LEFT_CENTER,
                                short_name,
                                FontId::proportional(ui_theme::SIZE_UI_SMALL),
                                ui_theme::TEXT,
                            );
                        }
                    } else {
                        ui.label(
                            egui::RichText::new(t(lang, I18nKey::UsageNoLocalModels))
                                .size(ui_theme::SIZE_UI_SMALL)
                                .color(ui_theme::TEXT_MUTED),
                        );
                    }
                    };
                    if max_scroll_h < 360.0 {
                        egui::ScrollArea::vertical()
                            .id_salt("bar_usage_popover_scroll")
                            .max_height(max_scroll_h)
                            .auto_shrink([false, true])
                            .show(ui, draw_body);
                    } else {
                        draw_body(ui);
                    }
                });
            });

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            close = true;
        }
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| {
                    !area.response.rect.contains(p) && !anchor_rect.contains(p)
                })
        });
        if self.just_opened {
            self.just_opened = false;
        } else if outside {
            close = true;
        }
        if refresh {
            self.request(ctx, agent, config, true);
        }
        if close {
            self.open_agent = None;
            set_open(ctx, false);
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
    }
}

pub(crate) fn usage_tooltip(
    agent: HistoryAgent,
    entry: Option<&AgentLimits>,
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

/// Top-left position and inner width for the usage popover anchored below a top-bar icon.
pub(crate) fn popover_layout(anchor_rect: Rect, screen: Rect) -> (egui::Pos2, f32) {
    let margin = 8.0;
    let frame_pad = (ui_theme::POPUP_INNER_PAD + ui_theme::STROKE) * 2.0;
    let max_outer_w = (screen.width() - margin * 2.0).max(160.0);
    let inner_w = 296.0_f32.min((max_outer_w - frame_pad).max(120.0));
    let outer_w = inner_w + frame_pad;
    let min_x = screen.left() + margin;
    let max_x = (screen.right() - outer_w - margin).max(min_x);
    let x = (anchor_rect.right() - outer_w).clamp(min_x, max_x);
    let y = anchor_rect.bottom() + 6.0;
    (egui::pos2(x, y), inner_w)
}

fn open_flag_id() -> egui::Id {
    egui::Id::unique("ankar_usage_popover_open")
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

fn localized_window(lang: Language, window: &str) -> &'static str {
    match window.trim().to_ascii_lowercase().as_str() {
        "5h" | "5 hours" => t(lang, I18nKey::UsageWin5h),
        "weekly" | "week" => t(lang, I18nKey::UsageWinWeek),
        "monthly" | "month" => t(lang, I18nKey::UsageWinMonth),
        _ => "",
    }
}

fn format_age_short(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

/// Format an RFC3339 UTC timestamp into the PC's local time (`HH:MM` today, else `dd/mm HH:MM`).
pub(crate) fn format_reset_local(rfc3339: &str) -> Option<String> {
    let ts: jiff::Timestamp = rfc3339.trim().parse().ok()?;
    let tz = jiff::tz::TimeZone::system();
    let z = ts.to_zoned_datetime(tz.clone());
    let now = jiff::ZonedDateTime::now();
    if z.date() == now.date() {
        Some(z.strftime("%H:%M").to_string())
    } else {
        Some(z.strftime("%d/%m %H:%M").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGY_SAMPLE: &str = r#"{
        "command": {
            "name": "usage",
            "data": {
                "groups": [
                    {
                        "name": "Gemini Models",
                        "buckets": [
                            {
                                "id": "gemini-weekly",
                                "window": "weekly",
                                "remaining_fraction": 0.968,
                                "reset_time": "2026-12-31T16:39:30Z"
                            },
                            {
                                "id": "gemini-5h",
                                "window": "5h",
                                "remaining_fraction": 0.68
                            }
                        ]
                    }
                ]
            }
        }
    }"#;

    const COPILOT_SAMPLE: &str = r#"{
        "jsonrpc": "2.0",
        "id": 1,
        "result": {
            "quotaSnapshots": {
                "chat": {"isUnlimitedEntitlement": true, "entitlementRequests": 0, "remainingPercentage": 100, "hasQuota": true},
                "premium_interactions": {"isUnlimitedEntitlement": false, "entitlementRequests": 200, "remainingPercentage": 7.6, "resetDate": "2027-01-01T00:00:00.000Z", "hasQuota": true}
            }
        }
    }"#;

    #[test]
    fn parses_antigravity_and_copilot_and_rejects_broken_json() {
        let agy = parse_antigravity_usage(AGY_SAMPLE).unwrap();
        assert_eq!(agy.len(), 2);
        assert_eq!(agy[0].group, "Gemini Models");
        assert_eq!(agy[0].window, "weekly");
        assert_eq!(agy[0].resets_at.as_deref(), Some("2026-12-31T16:39:30Z"));
        assert_eq!(agy[1].window, "5h");
        assert!(agy[1].resets_at.is_none());

        let (state, cop) = parse_copilot_quota(COPILOT_SAMPLE).unwrap();
        assert_eq!(state, LimitState::Ok);
        assert_eq!(cop.len(), 1);
        assert_eq!(cop[0].group, "Premium");
        assert!((cop[0].remaining - 0.076).abs() < 0.001);
        assert_eq!(cop[0].resets_at.as_deref(), Some("2027-01-01T00:00:00.000Z"));

        let unlim_json = r#"{"result":{"quotaSnapshots":{"chat":{"isUnlimitedEntitlement":true,"hasQuota":true}}}}"#;
        assert_eq!(parse_copilot_quota(unlim_json).unwrap(), (LimitState::Unlimited, vec![]));

        assert!(parse_antigravity_usage("{broken").is_err());
        assert!(parse_copilot_quota("{broken").is_err());
    }

    #[test]
    fn refresh_respects_five_minute_cooldown_and_inflight_guard() {
        let now = Instant::now();
        assert!(should_refresh(None, now, false, false));
        assert!(!should_refresh(None, now, true, true));
        assert!(!should_refresh(Some(now - Duration::from_secs(60)), now, false, false));
        assert!(should_refresh(Some(now - Duration::from_secs(60)), now, false, true));
        assert!(should_refresh(Some(now - Duration::from_secs(300)), now, false, false));
    }

    #[test]
    fn colors_and_lowest_bucket_thresholds() {
        assert_eq!(limit_color_for_fraction(0.41), COLOR_GREEN);
        assert_eq!(limit_color_for_fraction(0.40), COLOR_YELLOW);
        assert_eq!(limit_color_for_fraction(0.16), COLOR_YELLOW);
        assert_eq!(limit_color_for_fraction(0.15), ui_theme::NEEDS);
        assert_eq!(limit_color_for_fraction(0.0), ui_theme::NEEDS);

        let mixed = AgentLimits {
            agent: HistoryAgent::Antigravity,
            buckets: vec![
                Bucket { group: "G".into(), window: "weekly".into(), remaining: 0.90, resets_at: None },
                Bucket { group: "G".into(), window: "5h".into(), remaining: 0.14, resets_at: None },
            ],
            fetched_at: None,
            state: LimitState::Ok,
        };
        assert_eq!(mixed.dot_color(), ui_theme::NEEDS);
        assert_eq!(AgentLimits::empty(HistoryAgent::Copilot, LimitState::Unlimited).dot_color(), COLOR_GREEN);
        assert_eq!(AgentLimits::empty(HistoryAgent::OpenCode, LimitState::NoData).dot_color(), COLOR_GREY);
        assert_eq!(AgentLimits::empty(HistoryAgent::Antigravity, LimitState::Loading).dot_color(), COLOR_GREY);
        assert_eq!(AgentLimits::empty(HistoryAgent::Antigravity, LimitState::Failed).dot_color(), COLOR_GREY);
    }

    #[test]
    fn two_tabs_with_same_agent_dedupe_to_one_entry() {
        let mut ws = crate::layout::tests::bare(&[("a", false), ("b", false), ("c", false)]);
        ws.tabs[0].agent = Some("antigravity".into());
        ws.tabs[1].agent = Some("agy".into());
        assert_eq!(running_agents(&ws), vec![HistoryAgent::Antigravity]);
    }

    #[cfg(windows)]
    #[test]
    fn timeout_kills_slow_child_process() {
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 5"]);
        let t0 = Instant::now();
        assert!(run_with_timeout(cmd, Duration::from_millis(250)).is_err());
        assert!(t0.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn reset_time_and_window_labels_format_cleanly() {
        use crate::i18n::Language;
        let out = format_reset_local("2026-12-31T16:39:30Z").unwrap();
        assert!(out.contains(':'), "{out}");
        assert!(format_reset_local("not-a-date").is_none());
        assert_eq!(localized_window(Language::En, "5h"), "5 hours");
        assert_eq!(localized_window(Language::Es, "5h"), "5 horas");
        assert_eq!(localized_window(Language::En, "weekly"), "Week");
        assert_eq!(localized_window(Language::Es, "weekly"), "Semana");
        assert_eq!(localized_window(Language::En, "monthly"), "Month");
        assert_eq!(localized_window(Language::Es, "monthly"), "Mes");
        assert_eq!(
            t(Language::Es, I18nKey::UsageNoShare),
            "Este agente no comparte su límite"
        );
    }

    #[test]
    fn popover_stays_inside_narrow_window() {
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(320.0, 500.0));
        for anchor_x in [10.0, 290.0] {
            let anchor = Rect::from_min_size(egui::pos2(anchor_x, 8.0), Vec2::splat(22.0));
            let (pos, inner_w) = popover_layout(anchor, screen);
            let outer_w = inner_w + (ui_theme::POPUP_INNER_PAD + ui_theme::STROKE) * 2.0;
            assert!(pos.x >= screen.left(), "left overflow at anchor_x={anchor_x}: {pos:?}");
            assert!(pos.x + outer_w <= screen.right(), "right overflow at anchor_x={anchor_x}: {pos:?}");
            assert!(pos.y >= anchor.bottom(), "should open below anchor: {pos:?}");

            let ctx = egui::Context::default();
            ui_theme::apply(&ctx);
            let stats = Arc::new(Mutex::new(AnkarStatsStore::default()));
            let mut usage = UsageLimits::new(stats);
            usage.load_sample();
            usage.open_anchor = anchor;
            let config = Config::default();
            let mut logos = logos::LogoAtlas::new(&ctx, Vec::new());
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                usage.draw_popover(ui.ctx(), &config, &mut logos);
            });
            out.textures_delta.clear();
            let rect = egui::AreaState::load(&ctx, egui::Id::unique("bar_usage_popover"))
                .expect("popover area")
                .rect();
            assert!(rect.left() >= screen.left() - 0.5, "got {rect:?}");
            assert!(rect.right() <= screen.right() + 0.5, "got {rect:?}");
            assert!(rect.top() >= anchor.bottom(), "got {rect:?}");
            assert!(rect.bottom() <= screen.bottom() + 0.5, "got {rect:?}");
        }
    }

    #[test]
    fn e2e_usage_popover_open_close_restores_focus() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(900.0, 600.0));
        let anchor = Rect::from_min_size(egui::pos2(700.0, 6.0), Vec2::splat(22.0));
        let stats = Arc::new(Mutex::new(AnkarStatsStore::default()));
        let mut usage = UsageLimits::new(stats);
        usage.load_sample();
        usage.open_anchor = anchor;
        let config = Config::default();
        let mut logos = logos::LogoAtlas::new(&ctx, Vec::new());

        let mut run = |usage: &mut UsageLimits, events: Vec<egui::Event>| {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                focused: true,
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                usage.draw_popover(ui.ctx(), &config, &mut logos);
            });
            out.textures_delta.clear();
        };

        run(&mut usage, Vec::new());
        assert!(usage.popover_open());
        assert!(is_open(&ctx));

        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("dummy_focus")));
        run(
            &mut usage,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!usage.popover_open());
        assert!(!is_open(&ctx));
        assert!(ctx.memory(|m| m.focused()).is_none(), "closing popover surrenders focus");

        // Reopen and close via outside click.
        usage.open_agent = Some(HistoryAgent::Antigravity);
        usage.just_opened = true;
        run(&mut usage, Vec::new());
        assert!(usage.popover_open());
        run(
            &mut usage,
            vec![egui::Event::PointerButton {
                pos: egui::pos2(20.0, 20.0),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!usage.popover_open());
        assert!(!is_open(&ctx));
    }
}
