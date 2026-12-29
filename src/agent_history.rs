//! Read-only saved session history for OpenCode, Copilot CLI, Junie, and Antigravity.
//! Reads metadata fields only (no prompts, messages, transcripts, or auth files).
//! Never logs session titles or ids.

use crate::persist;
use crate::sidebar;
use crate::stats::{copilot, junie, opencode};
use crate::terminal::safe;
use rusqlite::types::ValueRef;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

const MAX_META_BYTES: u64 = 64 * 1024;
const MAX_TITLE_CHARS: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HistoryAgent {
    OpenCode,
    Copilot,
    Junie,
    Antigravity,
}

impl HistoryAgent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenCode => "opencode",
            Self::Copilot => "copilot",
            Self::Junie => "junie",
            Self::Antigravity => "antigravity",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::OpenCode => "OpenCode",
            Self::Copilot => "Copilot",
            Self::Junie => "Junie",
            Self::Antigravity => "Antigravity",
        }
    }

    pub fn from_name(raw: &str) -> Option<Self> {
        let low = raw.trim().to_ascii_lowercase();
        match low.as_str() {
            "opencode" => Some(Self::OpenCode),
            "copilot" => Some(Self::Copilot),
            "junie" => Some(Self::Junie),
            "antigravity" | "agy" => Some(Self::Antigravity),
            _ => None,
        }
    }

    pub fn matches_name(self, raw: &str) -> bool {
        Self::from_name(raw) == Some(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSession {
    pub agent: HistoryAgent,
    pub id: String,
    pub title: String,
    pub has_title: bool,
    pub cwd: PathBuf,
    pub group_key: String,
    pub updated_ms: i64,
    /// Live process IDs holding this session (Copilot `inuse.<pid>.lock`).
    pub active_pids: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneSessionQuery {
    pub tab_id: u64,
    pub pane_id: u64,
    pub agent: HistoryAgent,
    pub group_key: String,
    pub cwd: PathBuf,
    pub agent_pids: Vec<u32>,
    pub agent_started_ms: i64,
    pub reported_id: Option<String>,
    pub reported_title: Option<String>,
    /// Session id already claimed by this pane (resumed or previously resolved).
    pub current_session_id: Option<String>,
    /// Unix epoch ms of the last Enter sent to this pane (for `/new` disambiguation).
    pub last_submit_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedSession {
    pub id: String,
    pub title: Option<String>,
}

/// Compare two Windows paths case-insensitively after slash and trailing-separator normalization.
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let s = p.to_string_lossy().replace('/', "\\");
        let trimmed = if s.len() > 3 {
            s.trim_end_matches('\\')
        } else {
            s.as_str()
        };
        trimmed.to_ascii_lowercase()
    };
    let na = norm(a);
    let nb = norm(b);
    !na.is_empty() && na == nb
}

/// Compare a session timestamp against a millisecond threshold, tolerating whole-second
/// truncation on real epoch timestamps (`>= 1_000_000_000_000` with `updated_ms % 1000 == 0`).
pub(crate) fn meets_threshold(updated_ms: i64, threshold_ms: i64) -> bool {
    let eff = if updated_ms >= 1_000_000_000_000 && updated_ms % 1000 == 0 {
        (threshold_ms / 1000) * 1000
    } else {
        threshold_ms
    };
    updated_ms >= eff
}

/// Resolve the current session for a running agent pane.
/// Priority: (1) OSC 7501 `reported_id`, (2) PID-tied lock file (`active_pids`),
/// (3) newest session in the same folder updated `>= agent_started_ms`, ONLY when exactly one
/// pane runs that agent in that folder/group. Returns `None` when uncertain.
pub fn resolve_pane_session(
    query: &PaneSessionQuery,
    all_queries: &[PaneSessionQuery],
    sessions: &[AgentSession],
) -> Option<ResolvedSession> {
    if let Some(id) = query.reported_id.as_deref().filter(|s| !s.trim().is_empty()) {
        let title = query
            .reported_title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .or_else(|| {
                sessions
                    .iter()
                    .find(|s| s.agent == query.agent && s.id == id && s.has_title)
                    .map(|s| s.title.clone())
            });
        return Some(ResolvedSession {
            id: id.to_string(),
            title,
        });
    }

    if !query.agent_pids.is_empty() {
        if let Some(s) = sessions
            .iter()
            .filter(|s| {
                s.agent == query.agent && s.active_pids.iter().any(|p| query.agent_pids.contains(p))
            })
            .max_by_key(|s| s.updated_ms)
        {
            return Some(ResolvedSession {
                id: s.id.clone(),
                title: s.has_title.then(|| s.title.clone()),
            });
        }
    }

    let same_project = |a: &PaneSessionQuery, b: &PaneSessionQuery| {
        same_folder(&a.cwd, &b.cwd) || sidebar::same_project_group(&a.group_key, &b.group_key)
    };
    let same_agent_here = all_queries
        .iter()
        .filter(|q| q.agent == query.agent && same_project(q, query))
        .count();
    if same_agent_here != 1 {
        let mut claimed_by_siblings = std::collections::HashSet::new();
        let mut has_unclaimed_sibling = false;
        for q in all_queries {
            if (q.tab_id == query.tab_id && q.pane_id == query.pane_id)
                || q.agent != query.agent
                || !same_project(q, query)
            {
                continue;
            }
            let mut sibling_claimed = false;
            if let Some(id) = q.reported_id.as_deref().filter(|s| !s.trim().is_empty()) {
                claimed_by_siblings.insert(id);
                sibling_claimed = true;
            }
            if let Some(id) = q
                .current_session_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                claimed_by_siblings.insert(id);
                sibling_claimed = true;
            }
            if !q.agent_pids.is_empty() {
                for s in sessions {
                    if s.agent == q.agent && s.active_pids.iter().any(|p| q.agent_pids.contains(p))
                    {
                        claimed_by_siblings.insert(s.id.as_str());
                        sibling_claimed = true;
                    }
                }
            }
            if !sibling_claimed {
                has_unclaimed_sibling = true;
            }
        }

        if let Some(cur_id) = query
            .current_session_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            if let Some(sub_ms) = query.last_submit_ms {
                let threshold = sub_ms.max(query.agent_started_ms);
                let mut newer = sessions.iter().filter(|s| {
                    s.agent == query.agent
                        && same_folder(&s.cwd, &query.cwd)
                        && s.id != cur_id
                        && !claimed_by_siblings.contains(s.id.as_str())
                        && meets_threshold(s.updated_ms, threshold)
                });
                if let Some(first) = newer.next() {
                    if newer.next().is_none() {
                        return Some(ResolvedSession {
                            id: first.id.clone(),
                            title: first.has_title.then(|| first.title.clone()),
                        });
                    }
                }
                // Fallback when the user pressed Enter again (e.g. tool approval) after `/new`
                // before the new session's DB timestamp advanced past the second Enter.
                if let Some(cur_ms) = sessions
                    .iter()
                    .find(|s| s.agent == query.agent && s.id == cur_id)
                    .map(|s| s.updated_ms)
                {
                    if sub_ms > cur_ms {
                        let sibling_submitted = all_queries.iter().any(|q| {
                            !(q.tab_id == query.tab_id && q.pane_id == query.pane_id)
                                && q.agent == query.agent
                                && same_project(q, query)
                                && q.last_submit_ms.is_some_and(|ms| ms > cur_ms)
                        });
                        if !sibling_submitted {
                            let mut after_cur = sessions.iter().filter(|s| {
                                s.agent == query.agent
                                    && same_folder(&s.cwd, &query.cwd)
                                    && s.id != cur_id
                                    && !claimed_by_siblings.contains(s.id.as_str())
                                    && s.updated_ms > cur_ms
                                    && meets_threshold(s.updated_ms, query.agent_started_ms)
                            });
                            if let Some(first) = after_cur.next() {
                                if after_cur.next().is_none() {
                                    return Some(ResolvedSession {
                                        id: first.id.clone(),
                                        title: first.has_title.then(|| first.title.clone()),
                                    });
                                }
                            }
                        }
                    }
                }
            }
            if claimed_by_siblings.contains(cur_id) {
                return None;
            }
            return sessions
                .iter()
                .find(|s| s.agent == query.agent && s.id == cur_id)
                .map(|s| ResolvedSession {
                    id: s.id.clone(),
                    title: s.has_title.then(|| s.title.clone()),
                });
        }

        // When another sibling tab in the same project is also unclaimed, refuse to guess.
        if has_unclaimed_sibling {
            return None;
        }
        let min_ms = query
            .last_submit_ms
            .map(|s| s.max(query.agent_started_ms))
            .unwrap_or(query.agent_started_ms);
        let mut unclaimed = sessions.iter().filter(|s| {
            s.agent == query.agent
                && same_folder(&s.cwd, &query.cwd)
                && !claimed_by_siblings.contains(s.id.as_str())
                && meets_threshold(s.updated_ms, min_ms)
        });
        let first = unclaimed.next()?;
        if unclaimed.next().is_some() {
            return None;
        }
        return Some(ResolvedSession {
            id: first.id.clone(),
            title: first.has_title.then(|| first.title.clone()),
        });
    }

    sessions
        .iter()
        .filter(|s| {
            s.agent == query.agent
                && same_folder(&s.cwd, &query.cwd)
                && meets_threshold(s.updated_ms, query.agent_started_ms)
        })
        .max_by_key(|s| s.updated_ms)
        .map(|s| ResolvedSession {
            id: s.id.clone(),
            title: s.has_title.then(|| s.title.clone()),
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RawSession {
    agent: HistoryAgent,
    id: String,
    title: String,
    cwd: PathBuf,
    updated_ms: i64,
    active_pids: Vec<u32>,
}

#[derive(Default)]
pub(crate) struct SessionRechecks {
    pending: HashMap<HistoryAgent, std::collections::VecDeque<std::time::Instant>>,
}

impl SessionRechecks {
    /// Schedule three bounded one-shot deferred re-checks (+2 s, +5 s, +12 s) for late DB writes/title updates.
    pub fn schedule_after_turn_end(&mut self, agent: HistoryAgent, now: std::time::Instant) {
        let mut slots = std::collections::VecDeque::with_capacity(3);
        slots.push_back(now + std::time::Duration::from_secs(2));
        slots.push_back(now + std::time::Duration::from_secs(5));
        slots.push_back(now + std::time::Duration::from_secs(12));
        self.pending.insert(agent, slots);
    }

    pub fn take_due(&mut self, now: std::time::Instant) -> Vec<HistoryAgent> {
        let mut due = Vec::new();
        let mut empty = Vec::new();
        for (&agent, slots) in &mut self.pending {
            let mut fired = false;
            while slots.front().is_some_and(|&at| at <= now) {
                slots.pop_front();
                fired = true;
            }
            if fired {
                due.push(agent);
            }
            if slots.is_empty() {
                empty.push(agent);
            }
        }
        for agent in empty {
            self.pending.remove(&agent);
        }
        due
    }

    pub fn cancel(&mut self, agent: HistoryAgent) {
        self.pending.remove(&agent);
    }

    pub fn next_wakeup(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        self.pending
            .values()
            .filter_map(|slots| slots.front().copied())
            .min()
            .map(|at| at.saturating_duration_since(now))
    }
}

#[derive(Default)]
pub struct AgentHistoryLoader {
    sessions: Vec<AgentSession>,
    rx: Option<Receiver<Vec<AgentSession>>>,
    agent_rx: HashMap<HistoryAgent, Receiver<Vec<AgentSession>>>,
    loaded_once: bool,
}

impl AgentHistoryLoader {
    pub fn request(&mut self, ctx: &egui::Context) {
        if self.rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        let spawned = thread::Builder::new()
            .name("ankar-history".into())
            .spawn(move || {
                let sessions = load_all();
                let _ = tx.send(sessions);
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.rx = None;
        }
    }

    /// Check one agent's saved sessions off the UI thread. At most one read at a time per agent.
    pub fn request_agent_check(&mut self, ctx: &egui::Context, agent: HistoryAgent) {
        if self.agent_rx.contains_key(&agent) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.agent_rx.insert(agent, rx);
        let ctx = ctx.clone();
        let spawned = thread::Builder::new()
            .name(format!("ankar-hist-{}", agent.as_str()))
            .spawn(move || {
                let sessions = load_for_agent(agent);
                let _ = tx.send(sessions);
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.agent_rx.remove(&agent);
        }
    }

    /// Non-blocking poll of any completed per-agent session checks.
    pub fn poll_agent_checks(&mut self) -> Vec<(HistoryAgent, Vec<AgentSession>)> {
        let mut ready = Vec::new();
        let mut done = Vec::new();
        for (&agent, rx) in &self.agent_rx {
            match rx.try_recv() {
                Ok(list) => {
                    ready.push((agent, list));
                    done.push(agent);
                }
                Err(TryRecvError::Disconnected) => done.push(agent),
                Err(TryRecvError::Empty) => {}
            }
        }
        for agent in done {
            self.agent_rx.remove(&agent);
        }
        ready
    }

    /// Replace only `agent`'s rows in the cached history list and keep newest-first order.
    pub fn merge_agent(&mut self, agent: HistoryAgent, fresh: Vec<AgentSession>) {
        self.sessions.retain(|s| s.agent != agent);
        self.sessions.extend(fresh);
        self.sessions.sort_by_key(|a| std::cmp::Reverse(a.updated_ms));
    }

    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else {
            return false;
        };
        match rx.try_recv() {
            Ok(list) => {
                self.sessions = list;
                self.rx = None;
                self.loaded_once = true;
                true
            }
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.loaded_once = true;
                false
            }
            Err(TryRecvError::Empty) => false,
        }
    }

    pub fn is_loading(&self) -> bool {
        self.rx.is_some()
    }

    pub fn has_loaded(&self) -> bool {
        self.loaded_once
    }

    pub fn sessions(&self) -> &[AgentSession] {
        &self.sessions
    }

    /// Synthetic sessions for `--open-menu history` screenshot captures. Never touches real stores.
    #[allow(dead_code)]
    pub(crate) fn load_sample(&mut self, group_key: &str, cwd: PathBuf) {
        let now_ms = jiff::Timestamp::now().as_millisecond();
        let min = 60_000_i64;
        let hr = 60 * min;
        self.sessions = vec![
            AgentSession {
                agent: HistoryAgent::OpenCode,
                id: "ses_1234567890abcdefghijklmnop".into(),
                title: "Refactorear barras del panel Stats".into(),
                has_title: true,
                cwd: cwd.clone(),
                group_key: group_key.to_string(),
                updated_ms: now_ms - 12 * min,
                active_pids: Vec::new(),
            },
            AgentSession {
                agent: HistoryAgent::Antigravity,
                id: "11111111-2222-3333-4444-555555555555".into(),
                title: "Revisar probe OSC 7501 en ConPTY".into(),
                has_title: true,
                cwd: cwd.clone(),
                group_key: group_key.to_string(),
                updated_ms: now_ms - 2 * hr,
                active_pids: Vec::new(),
            },
            AgentSession {
                agent: HistoryAgent::Copilot,
                id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into(),
                title: "Fix claude parser edge cases".into(),
                has_title: true,
                cwd: cwd.clone(),
                group_key: group_key.to_string(),
                updated_ms: now_ms - 5 * hr,
                active_pids: Vec::new(),
            },
            AgentSession {
                agent: HistoryAgent::Junie,
                id: "session-261224-120000-ab12".into(),
                title: "Tests de confirmación de cierre".into(),
                has_title: true,
                cwd: cwd.clone(),
                group_key: group_key.to_string(),
                updated_ms: now_ms - 26 * hr,
                active_pids: Vec::new(),
            },
            AgentSession {
                agent: HistoryAgent::OpenCode,
                id: "ses_00000000000000000000000001".into(),
                title: "Ajustar colores de modelos".into(),
                has_title: true,
                cwd: cwd.clone(),
                group_key: group_key.to_string(),
                updated_ms: now_ms - 3 * 24 * hr,
                active_pids: Vec::new(),
            },
            AgentSession {
                agent: HistoryAgent::Copilot,
                id: "22222222-3333-4444-5555-666666666666".into(),
                title: "Limpiar strings en español".into(),
                has_title: true,
                cwd,
                group_key: group_key.to_string(),
                updated_ms: now_ms - 7 * 24 * hr,
                active_pids: Vec::new(),
            },
        ];
        self.loaded_once = true;
        self.rx = None;
    }
}

fn load_all() -> Vec<AgentSession> {
    let mut raw = Vec::new();
    for agent in [
        HistoryAgent::OpenCode,
        HistoryAgent::Copilot,
        HistoryAgent::Junie,
        HistoryAgent::Antigravity,
    ] {
        raw.extend(read_raw_for_agent(agent));
    }
    finalize_sessions(raw, true)
}

fn load_for_agent(agent: HistoryAgent) -> Vec<AgentSession> {
    finalize_sessions(read_raw_for_agent(agent), true)
}

fn read_raw_for_agent(agent: HistoryAgent) -> Vec<RawSession> {
    match agent {
        HistoryAgent::OpenCode => opencode::db_path()
            .map(|db| read_opencode_from(&db))
            .unwrap_or_default(),
        HistoryAgent::Copilot => copilot::sessions_root()
            .map(|root| read_copilot_from(&root))
            .unwrap_or_default(),
        HistoryAgent::Junie => junie::sessions_root()
            .map(|root| read_junie_from(&root))
            .unwrap_or_default(),
        HistoryAgent::Antigravity => antigravity_summaries_db()
            .map(|db| read_antigravity_from(&db))
            .unwrap_or_default(),
    }
}

fn antigravity_summaries_db() -> Option<PathBuf> {
    let p = dirs::home_dir()?
        .join(".gemini")
        .join("antigravity-cli")
        .join("conversation_summaries.db");
    p.is_file().then_some(p)
}

fn finalize_sessions(raw: Vec<RawSession>, require_existing_dir: bool) -> Vec<AgentSession> {
    let mut key_cache: HashMap<PathBuf, String> = HashMap::new();
    let mut out = Vec::with_capacity(raw.len());
    for r in raw {
        if require_existing_dir && !r.cwd.is_dir() {
            continue;
        }
        let group_key = key_cache
            .entry(r.cwd.clone())
            .or_insert_with(|| {
                let pk = persist::project_key_for(Some(&r.cwd));
                sidebar::project_group_key(&pk)
            })
            .clone();
        let (title, has_title) = clean_title_flagged(&r.title, r.agent, r.updated_ms);
        out.push(AgentSession {
            agent: r.agent,
            id: r.id,
            title,
            has_title,
            cwd: r.cwd,
            group_key,
            updated_ms: r.updated_ms,
            active_pids: r.active_pids,
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.updated_ms));
    out
}

fn has_columns(cols: &[String], required: &[&str]) -> bool {
    required
        .iter()
        .all(|want| cols.iter().any(|c| c.eq_ignore_ascii_case(want)))
}

fn read_opencode_from(db: &Path) -> Vec<RawSession> {
    let Ok(conn) = opencode::open_readonly(db) else {
        return Vec::new();
    };
    if !opencode::table_names(&conn).iter().any(|t| t == "session_v2") {
        return Vec::new();
    }
    let cols = opencode::table_columns(&conn, "session_v2");
    if !has_columns(
        &cols,
        &["id", "parent_id", "directory", "title", "time_updated", "time_archived"],
    ) {
        return Vec::new();
    }
    let sql = "SELECT id, parent_id, directory, title, time_updated, time_archived FROM session_v2";
    let Ok(mut stmt) = conn.prepare(sql) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, Option<i64>>(5)?,
        ))
    }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for row in rows.flatten() {
        let (id, parent_id, dir, title, updated, archived) = row;
        if parent_id.as_deref().is_some_and(|p| !p.trim().is_empty()) {
            continue;
        }
        if archived.is_some_and(|v| v > 0) {
            continue;
        }
        let Some(id) = id.filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let Some(cwd) = dir.as_deref().and_then(normalize_windows_path) else {
            continue;
        };
        out.push(RawSession {
            agent: HistoryAgent::OpenCode,
            id,
            title: title.unwrap_or_default(),
            cwd,
            updated_ms: updated.unwrap_or(0),
            active_pids: Vec::new(),
        });
    }
    out
}

fn read_copilot_from(root: &Path) -> Vec<RawSession> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        // Only check existence; never open events.jsonl.
        if !dir.join("events.jsonl").is_file() {
            continue;
        }
        let yaml_path = dir.join("workspace.yaml");
        let Ok(meta) = yaml_path.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_META_BYTES {
            continue;
        }
        let Ok(text) = fs::read_to_string(&yaml_path) else {
            continue;
        };
        let scalars = parse_yaml_scalars(&text);
        let Some(id) = scalars.get("id").filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(cwd) = scalars.get("cwd").and_then(|s| normalize_windows_path(s)) else {
            continue;
        };
        let title = scalars.get("name").cloned().unwrap_or_default();
        let updated_ms = scalars
            .get("updated_at")
            .and_then(|s| parse_timestamp_ms(s))
            .unwrap_or(0);
        let active_pids = copilot_inuse_pids(&dir);
        out.push(RawSession {
            agent: HistoryAgent::Copilot,
            id: id.clone(),
            title,
            cwd,
            updated_ms,
            active_pids,
        });
    }
    out
}

fn copilot_inuse_pids(session_dir: &Path) -> Vec<u32> {
    let Ok(entries) = fs::read_dir(session_dir) else {
        return Vec::new();
    };
    let mut pids = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if let Some(pid_str) = s.strip_prefix("inuse.").and_then(|r| r.strip_suffix(".lock")) {
            if let Ok(pid) = pid_str.parse::<u32>() {
                if pid > 0 {
                    pids.push(pid);
                }
            }
        }
    }
    pids
}

/// Tiny top-level scalar YAML line parser (`key: value`). Ignores indented/nested blocks and lists.
fn parse_yaml_scalars(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        if line.is_empty()
            || line.starts_with(' ')
            || line.starts_with('\t')
            || line.starts_with('#')
            || line.starts_with('-')
        {
            continue;
        }
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let mut val = val.trim();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = &val[1..val.len() - 1];
        }
        if !key.is_empty() && val != "null" && val != "~" {
            out.insert(key.to_string(), val.to_string());
        }
    }
    out
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JunieSummary {
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    project_dir: String,
    #[serde(default)]
    task_name: String,
    #[serde(default)]
    updated_at: i64,
}

fn read_junie_from(root: &Path) -> Vec<RawSession> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let path = dir.join("summary.json");
        let Ok(meta) = path.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_META_BYTES {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(summary) = serde_json::from_str::<JunieSummary>(&text) else {
            continue;
        };
        let id = summary.session_id.trim();
        if id.is_empty() {
            continue;
        }
        let Some(cwd) = normalize_windows_path(&summary.project_dir) else {
            continue;
        };
        out.push(RawSession {
            agent: HistoryAgent::Junie,
            id: id.to_string(),
            title: summary.task_name,
            cwd,
            updated_ms: summary.updated_at,
            active_pids: Vec::new(),
        });
    }
    out
}

fn read_antigravity_from(db: &Path) -> Vec<RawSession> {
    let Ok(conn) = opencode::open_readonly(db) else {
        return Vec::new();
    };
    if !opencode::table_names(&conn)
        .iter()
        .any(|t| t == "conversation_summaries")
    {
        return Vec::new();
    }
    let cols = opencode::table_columns(&conn, "conversation_summaries");
    if !has_columns(
        &cols,
        &[
            "conversation_id",
            "title",
            "workspace_uris",
            "last_modified_time",
            "parent_conversation_id",
            "nesting_depth",
        ],
    ) {
        return Vec::new();
    }
    let sql = "SELECT conversation_id, title, workspace_uris, last_modified_time, parent_conversation_id, nesting_depth FROM conversation_summaries";
    let Ok(mut stmt) = conn.prepare(sql) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |r| {
        let id: Option<String> = r.get(0)?;
        let title: Option<String> = r.get(1)?;
        let uris: Option<String> = r.get(2)?;
        let updated_ms = value_ref_to_ms(r.get_ref(3)?).unwrap_or(0);
        let parent: Option<String> = r.get(4)?;
        let depth: Option<i64> = r.get(5)?;
        Ok((id, title, uris, updated_ms, parent, depth))
    }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for row in rows.flatten() {
        let (id, title, uris, updated_ms, parent, depth) = row;
        if parent.as_deref().is_some_and(|p| !p.trim().is_empty()) {
            continue;
        }
        if depth.unwrap_or(0) > 0 {
            continue;
        }
        let Some(id) = id.filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let Some(uris) = uris else {
            continue;
        };
        let Ok(list) = serde_json::from_str::<Vec<String>>(&uris) else {
            continue;
        };
        let Some(cwd) = list.iter().find_map(|u| decode_file_uri(u)) else {
            continue;
        };
        out.push(RawSession {
            agent: HistoryAgent::Antigravity,
            id,
            title: title.unwrap_or_default(),
            cwd,
            updated_ms,
            active_pids: Vec::new(),
        });
    }
    out
}

fn value_ref_to_ms(v: ValueRef<'_>) -> Option<i64> {
    match v {
        ValueRef::Integer(n) => Some(normalize_epoch_to_ms(n)),
        ValueRef::Real(f) if f.is_finite() => Some(normalize_epoch_to_ms(f as i64)),
        ValueRef::Text(bytes) => std::str::from_utf8(bytes).ok().and_then(parse_timestamp_ms),
        _ => None,
    }
}

fn normalize_epoch_to_ms(n: i64) -> i64 {
    if n <= 0 {
        0
    } else if n >= 100_000_000_000_000_000 {
        n / 1_000_000 // nanoseconds -> ms
    } else if n >= 100_000_000_000_000 {
        n / 1_000 // microseconds -> ms
    } else if n < 10_000_000_000 {
        n * 1000 // seconds -> ms
    } else {
        n
    }
}

fn parse_timestamp_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<i64>() {
        return Some(normalize_epoch_to_ms(n));
    }
    if let Ok(ts) = s.parse::<jiff::Timestamp>() {
        return Some(ts.as_millisecond());
    }
    if s.len() >= 19
        && s.as_bytes().get(10) == Some(&b' ')
        && !s.ends_with('Z')
        && !s[11..].contains(['+', '-'])
    {
        return format!("{}T{}Z", &s[..10], &s[11..])
            .parse::<jiff::Timestamp>()
            .ok()
            .map(|ts| ts.as_millisecond());
    }
    None
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn decode_file_uri(uri: &str) -> Option<PathBuf> {
    let trimmed = uri.trim();
    let rest = trimmed
        .strip_prefix("file:///")
        .or_else(|| trimmed.strip_prefix("file://localhost/"))?;
    let decoded = percent_decode(rest);
    normalize_windows_path(&decoded)
}

pub(crate) fn normalize_windows_path(raw: &str) -> Option<PathBuf> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let mut s = s.replace('/', "\\");
    // Uppercase Windows drive letter (`c:\...` -> `C:\...`).
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let up = (bytes[0] as char).to_ascii_uppercase();
        s.replace_range(0..1, &up.to_string());
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    Some(PathBuf::from(s))
}

fn clean_title_flagged(raw: &str, agent: HistoryAgent, updated_ms: i64) -> (String, bool) {
    let collapsed = raw
        .replace(['\r', '\n', '\t'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let sanitized = safe::sanitize_osc_text(&collapsed, MAX_TITLE_CHARS);
    if !sanitized.is_empty() {
        return (sanitized, true);
    }
    if updated_ms > 0 {
        if let Ok(ts) = jiff::Timestamp::from_millisecond(updated_ms) {
            let day = ts
                .to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d");
            return (format!("{} {day}", agent.display_name()), false);
        }
    }
    (agent.display_name().to_string(), false)
}

#[cfg(test)]
fn clean_title(raw: &str, agent: HistoryAgent, updated_ms: i64) -> String {
    clean_title_flagged(raw, agent, updated_ms).0
}

/// Strict ID validation before passing a saved session id to a PowerShell resume command.
pub fn is_valid_session_id(agent: HistoryAgent, id: &str) -> bool {
    match agent {
        HistoryAgent::OpenCode => {
            id.len() == 30
                && id
                    .strip_prefix("ses_")
                    .is_some_and(|rest| rest.len() == 26 && rest.bytes().all(|b| b.is_ascii_alphanumeric()))
        }
        HistoryAgent::Copilot | HistoryAgent::Antigravity => {
            let b = id.as_bytes();
            b.len() == 36
                && b[8] == b'-'
                && b[13] == b'-'
                && b[18] == b'-'
                && b[23] == b'-'
                && b.iter().enumerate().all(|(i, ch)| {
                    matches!(i, 8 | 13 | 18 | 23) || ch.is_ascii_hexdigit()
                })
        }
        HistoryAgent::Junie => {
            let Some(rest) = id.strip_prefix("session-") else {
                return false;
            };
            let b = rest.as_bytes();
            b.len() == 18
                && b[6] == b'-'
                && b[13] == b'-'
                && b[0..6].iter().all(|c| c.is_ascii_digit())
                && b[7..13].iter().all(|c| c.is_ascii_digit())
                && b[14..18]
                    .iter()
                    .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
        }
    }
}

/// Resolve the CLI command used to resume a session. Copilot always runs `copilot` directly.
pub fn resolve_resume_command(agent: HistoryAgent, config: &crate::config::Config) -> String {
    match agent {
        HistoryAgent::Copilot => "copilot".to_string(),
        HistoryAgent::OpenCode => config
            .launchers
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case("opencode"))
            .map(|l| l.command.clone())
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| "opencode".to_string()),
        HistoryAgent::Junie => config
            .launchers
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case("junie"))
            .map(|l| l.command.clone())
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| "junie".to_string()),
        HistoryAgent::Antigravity => config
            .launchers
            .iter()
            .find(|l| {
                l.name.eq_ignore_ascii_case("antigravity") || l.name.eq_ignore_ascii_case("agy")
            })
            .map(|l| l.command.clone())
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| "agy".to_string()),
    }
}

/// Argument list for resuming a validated session id.
pub fn resume_args(agent: HistoryAgent, id: &str) -> Option<Vec<String>> {
    if !is_valid_session_id(agent, id) {
        return None;
    }
    Some(match agent {
        HistoryAgent::OpenCode => vec!["--session".into(), id.to_string()],
        HistoryAgent::Copilot => vec![format!("--resume={id}")],
        HistoryAgent::Junie => vec!["--resume".into(), "--session-id".into(), id.to_string()],
        HistoryAgent::Antigravity => vec!["--conversation".into(), id.to_string()],
    })
}

/// Returns `(command, powershell_script)` or `None` if `id` fails validation.
pub fn resume_powershell_script(
    agent: HistoryAgent,
    id: &str,
    config: &crate::config::Config,
) -> Option<(String, String)> {
    let args = resume_args(agent, id)?;
    let cmd = resolve_resume_command(agent, config);
    let script = crate::launchers::launcher_powershell_script(&cmd, &args);
    Some((cmd, script))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn temp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ankar_hist_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn decode_file_uri_and_normalize_windows_paths() {
        assert_eq!(
            decode_file_uri("file:///c%3A/Programacion/Terminal/"),
            Some(PathBuf::from(r"C:\Programacion\Terminal"))
        );
        assert_eq!(
            decode_file_uri("file:///C:/My%20Project"),
            Some(PathBuf::from(r"C:\My Project"))
        );
        assert_eq!(decode_file_uri("https://example.com/a"), None);
        assert_eq!(
            normalize_windows_path("c:/foo/bar/"),
            Some(PathBuf::from(r"C:\foo\bar"))
        );
        assert_eq!(normalize_windows_path("   "), None);
    }

    #[test]
    fn clean_title_sanitizes_and_falls_back_to_agent_and_date() {
        assert_eq!(
            clean_title("  fix\nbug\u{0007}\tnow  ", HistoryAgent::OpenCode, 0),
            "fix bug now"
        );
        let fallback = clean_title("  \n  ", HistoryAgent::Copilot, 1_700_000_000_000);
        assert!(fallback.starts_with("Copilot 2023-"), "{fallback}");
        assert_eq!(clean_title("", HistoryAgent::Junie, 0), "Junie");
    }

    #[test]
    fn opencode_reader_skips_parent_and_archived_rows() {
        let dir = temp_dir("opencode");
        let db = dir.join("opencode.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE session_v2 (id TEXT, parent_id TEXT, directory TEXT, title TEXT, time_updated INTEGER, time_archived INTEGER);
             INSERT INTO session_v2 VALUES ('ses_ok', NULL, 'c:/work', 'Keep me', 1000, NULL);
             INSERT INTO session_v2 VALUES ('ses_child', 'ses_ok', 'c:/work', 'Child', 2000, NULL);
             INSERT INTO session_v2 VALUES ('ses_arch', NULL, 'c:/work', 'Archived', 3000, 999);",
        )
        .unwrap();
        drop(conn);
        let rows = read_opencode_from(&db);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "ses_ok");
        assert_eq!(rows[0].cwd, PathBuf::from(r"C:\work"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copilot_reader_requires_events_jsonl_and_parses_yaml_scalars() {
        let dir = temp_dir("copilot");
        let ok = dir.join("s1");
        let no_events = dir.join("s2");
        fs::create_dir_all(&ok).unwrap();
        fs::create_dir_all(&no_events).unwrap();
        fs::write(ok.join("events.jsonl"), b"").unwrap();
        fs::write(
            ok.join("workspace.yaml"),
            "id: abc-123\ncwd: C:\\proj\nname: \"Ship feature\"\nupdated_at: 2026-12-24T12:00:00Z\nnested:\n  id: wrong\n",
        )
        .unwrap();
        fs::write(no_events.join("workspace.yaml"), "id: skip-me\ncwd: C:\\proj\n").unwrap();
        let rows = read_copilot_from(&dir);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "abc-123");
        assert_eq!(rows[0].title, "Ship feature");
        assert!(rows[0].updated_ms > 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn junie_reader_parses_summary_json_and_skips_missing() {
        let dir = temp_dir("junie");
        let ok = dir.join("j1");
        let empty = dir.join("j2");
        fs::create_dir_all(&ok).unwrap();
        fs::create_dir_all(&empty).unwrap();
        fs::write(
            ok.join("summary.json"),
            r#"{"sessionId":"session-261224-120000-ab12","projectDir":"c:/repo","taskName":"Refactor","updatedAt":1700000000000}"#,
        )
        .unwrap();
        let rows = read_junie_from(&dir);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "session-261224-120000-ab12");
        assert_eq!(rows[0].title, "Refactor");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn antigravity_reader_skips_nested_and_decodes_uri_and_timestamps() {
        let dir = temp_dir("agy");
        let db = dir.join("conversation_summaries.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id TEXT, title TEXT, workspace_uris TEXT, last_modified_time TEXT, parent_conversation_id TEXT, nesting_depth INTEGER);
             INSERT INTO conversation_summaries VALUES ('c1', 'Main', '[\"file:///c%3A/app\"]', '2026-12-24T10:00:00Z', '', 0);
             INSERT INTO conversation_summaries VALUES ('c2', 'Child', '[\"file:///c%3A/app\"]', '2026-12-24T11:00:00Z', 'c1', 0);
             INSERT INTO conversation_summaries VALUES ('c3', 'Deep', '[\"file:///c%3A/app\"]', '2026-12-24T12:00:00Z', NULL, 1);",
        )
        .unwrap();
        drop(conn);
        let rows = read_antigravity_from(&db);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "c1");
        assert_eq!(rows[0].cwd, PathBuf::from(r"C:\app"));
        assert!(rows[0].updated_ms > 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_or_broken_stores_return_empty_and_finalize_groups_and_skips_missing_dirs() {
        let dir = temp_dir("broken");
        let bad = dir.join("bad.db");
        fs::write(&bad, b"not sqlite").unwrap();
        assert!(read_opencode_from(&bad).is_empty());
        assert!(read_antigravity_from(&bad).is_empty());
        assert!(read_opencode_from(&dir.join("missing.db")).is_empty());
        assert!(read_copilot_from(&dir.join("missing_dir")).is_empty());
        assert!(read_junie_from(&dir.join("missing_dir")).is_empty());

        let real_folder = dir.join("proj");
        fs::create_dir_all(&real_folder).unwrap();
        let finalized = finalize_sessions(
            vec![
                RawSession {
                    agent: HistoryAgent::OpenCode,
                    id: "1".into(),
                    title: "A".into(),
                    cwd: real_folder.clone(),
                    updated_ms: 10,
                    active_pids: Vec::new(),
                },
                RawSession {
                    agent: HistoryAgent::Copilot,
                    id: "2".into(),
                    title: "B".into(),
                    cwd: dir.join("gone"),
                    updated_ms: 20,
                    active_pids: Vec::new(),
                },
            ],
            true,
        );
        assert_eq!(finalized.len(), 1);
        assert_eq!(finalized[0].id, "1");
        assert_eq!(
            finalized[0].group_key,
            sidebar::project_group_key(&persist::project_key_for(Some(&real_folder)))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_id_validation_rejects_hostile_inputs() {
        let oc_ok = "ses_1234567890abcdefghijklmnop";
        let uuid_ok = "11111111-2222-3333-4444-555555555555";
        let junie_ok = "session-261224-120000-ab12";
        assert!(is_valid_session_id(HistoryAgent::OpenCode, oc_ok));
        assert!(is_valid_session_id(HistoryAgent::Copilot, uuid_ok));
        assert!(is_valid_session_id(HistoryAgent::Antigravity, uuid_ok));
        assert!(is_valid_session_id(HistoryAgent::Junie, junie_ok));

        for bad in ["", " ", "ses_123;rm", "a'b", "a&b", "a|b", "..", "ses_short", "SESSION-261224-120000-ab12", "session-261224-120000-AB12"] {
            assert!(!is_valid_session_id(HistoryAgent::OpenCode, bad), "oc {bad:?}");
            assert!(!is_valid_session_id(HistoryAgent::Copilot, bad), "cop {bad:?}");
            assert!(!is_valid_session_id(HistoryAgent::Antigravity, bad), "agy {bad:?}");
            assert!(!is_valid_session_id(HistoryAgent::Junie, bad), "junie {bad:?}");
        }
    }

    #[test]
    fn resume_powershell_scripts_match_each_agent() {
        let cfg = crate::config::Config::default();
        let (c, s) = resume_powershell_script(HistoryAgent::OpenCode, "ses_1234567890abcdefghijklmnop", &cfg).unwrap();
        assert_eq!(c, "opencode");
        assert_eq!(s, "& 'opencode' '--session' 'ses_1234567890abcdefghijklmnop'");

        // Default Copilot launcher is `gh copilot`; resume must use `copilot` directly.
        let (c, s) = resume_powershell_script(HistoryAgent::Copilot, "11111111-2222-3333-4444-555555555555", &cfg).unwrap();
        assert_eq!(c, "copilot");
        assert_eq!(s, "& 'copilot' '--resume=11111111-2222-3333-4444-555555555555'");

        let (c, s) = resume_powershell_script(HistoryAgent::Junie, "session-261224-120000-ab12", &cfg).unwrap();
        assert_eq!(c, "junie");
        assert_eq!(s, "& 'junie' '--resume' '--session-id' 'session-261224-120000-ab12'");

        let (c, s) = resume_powershell_script(HistoryAgent::Antigravity, "11111111-2222-3333-4444-555555555555", &cfg).unwrap();
        assert_eq!(c, "agy");
        assert_eq!(s, "& 'agy' '--conversation' '11111111-2222-3333-4444-555555555555'");

        assert!(resume_powershell_script(HistoryAgent::OpenCode, "bad;id", &cfg).is_none());
    }

    #[test]
    fn resolve_pane_session_handles_osc_pid_locks_ambiguity_and_age() {
        let sess = |agent, id: &str, title: &str, has_title, cwd: &str, updated_ms, active_pids| {
            AgentSession {
                agent,
                id: id.into(),
                title: title.into(),
                has_title,
                cwd: PathBuf::from(cwd),
                group_key: "proj".into(),
                updated_ms,
                active_pids,
            }
        };
        let q = |tab_id, pane_id, agent, agent_pids, agent_started_ms, reported_id: Option<&str>| {
            PaneSessionQuery {
                tab_id,
                pane_id,
                agent,
                group_key: "proj".into(),
                cwd: PathBuf::from(r"C:\dev\proj"),
                agent_pids,
                agent_started_ms,
                reported_id: reported_id.map(str::to_string),
                reported_title: None,
                current_session_id: None,
                last_submit_ms: None,
            }
        };

        // 1. OSC 7501 id wins over everything else, even with two tabs in the same folder.
        let sessions = vec![
            sess(HistoryAgent::OpenCode, "ses_a", "Old", true, r"C:\dev\proj", 100, vec![]),
            sess(HistoryAgent::OpenCode, "ses_b", "New", true, r"C:\dev\proj", 200, vec![]),
        ];
        let q1 = q(1, 1, HistoryAgent::OpenCode, vec![10], 50, Some("ses_b"));
        let q2 = q(2, 2, HistoryAgent::OpenCode, vec![20], 50, Some("ses_a"));
        let r1 = resolve_pane_session(&q1, &[q1.clone(), q2.clone()], &sessions).unwrap();
        assert_eq!((r1.id.as_str(), r1.title.as_deref()), ("ses_b", Some("New")));

        // 2. Two Copilot tabs in the same folder with PID locks each get their own session.
        let cop_sessions = vec![
            sess(HistoryAgent::Copilot, "id-1", "First", true, r"C:\dev\proj", 100, vec![111]),
            sess(HistoryAgent::Copilot, "id-2", "Second", true, r"C:\dev\proj", 200, vec![222]),
        ];
        let c1 = q(1, 1, HistoryAgent::Copilot, vec![111], 50, None);
        let c2 = q(2, 2, HistoryAgent::Copilot, vec![222], 50, None);
        assert_eq!(resolve_pane_session(&c1, &[c1.clone(), c2.clone()], &cop_sessions).unwrap().id, "id-1");
        assert_eq!(resolve_pane_session(&c2, &[c1, c2.clone()], &cop_sessions).unwrap().id, "id-2");

        // 3. Two Antigravity tabs in the same folder with no PID/OSC source -> None (change nothing).
        let agy_sessions = vec![
            sess(HistoryAgent::Antigravity, "agy-old", "Old", true, r"C:\dev\proj", 100, vec![]),
            sess(HistoryAgent::Antigravity, "agy-new", "New", true, r"C:\dev\proj", 500, vec![]),
        ];
        let a1 = q(1, 1, HistoryAgent::Antigravity, vec![10], 200, None);
        let a2 = q(2, 2, HistoryAgent::Antigravity, vec![20], 200, None);
        assert!(resolve_pane_session(&a1, &[a1.clone(), a2], &agy_sessions).is_none());

        // 4. Single tab ignores sessions older than agent_started_ms, picks newer one.
        let a_old_only = q(1, 1, HistoryAgent::Antigravity, vec![10], 900, None);
        assert!(resolve_pane_session(&a_old_only, std::slice::from_ref(&a_old_only), &agy_sessions).is_none());
        let a_single = q(1, 1, HistoryAgent::Antigravity, vec![10], 200, None);
        let picked = resolve_pane_session(&a_single, std::slice::from_ref(&a_single), &agy_sessions).unwrap();
        assert_eq!(picked.id, "agy-new");
        assert_eq!(picked.title.as_deref(), Some("New"));
    }

    #[cfg(windows)]
    #[test]
    fn resolve_pane_session_treats_case_and_slash_variants_as_same_group() {
        let sessions = vec![AgentSession {
            agent: HistoryAgent::Antigravity,
            id: "agy-1".into(),
            title: "One".into(),
            has_title: true,
            cwd: PathBuf::from("c:/programacion/terminal/"),
            group_key: "terminal".into(),
            updated_ms: 500,
            active_pids: vec![],
        }];
        let q_upper = PaneSessionQuery {
            tab_id: 1,
            pane_id: 1,
            agent: HistoryAgent::Antigravity,
            group_key: "Terminal".into(),
            cwd: PathBuf::from(r"C:\Programacion\Terminal"),
            agent_pids: vec![10],
            agent_started_ms: 200,
            reported_id: None,
            reported_title: None,
            current_session_id: None,
            last_submit_ms: None,
        };
        let q_lower = PaneSessionQuery {
            tab_id: 2,
            pane_id: 2,
            agent: HistoryAgent::Antigravity,
            group_key: "terminal".into(),
            cwd: PathBuf::from(r"C:\Other\terminal"),
            agent_pids: vec![20],
            agent_started_ms: 200,
            reported_id: None,
            reported_title: None,
            current_session_id: None,
            last_submit_ms: None,
        };
        assert!(same_folder(
            Path::new(r"C:\Programacion\Terminal"),
            Path::new("c:/programacion/terminal/"),
        ));
        assert!(resolve_pane_session(&q_upper, &[q_upper.clone(), q_lower], &sessions).is_none());
        let picked = resolve_pane_session(&q_upper, std::slice::from_ref(&q_upper), &sessions).unwrap();
        assert_eq!(picked.id, "agy-1");
    }

    #[test]
    fn multi_tab_excludes_claimed_sibling_sessions_and_handles_new() {
        let sess = |agent, id: &str, title: &str, updated_ms| AgentSession {
            agent,
            id: id.into(),
            title: title.into(),
            has_title: true,
            cwd: PathBuf::from(r"C:\dev\proj"),
            group_key: "proj".into(),
            updated_ms,
            active_pids: vec![],
        };
        let mk_q = |tab_id, agent, started, cur: Option<&str>, submit: Option<i64>| PaneSessionQuery {
            tab_id,
            pane_id: tab_id,
            agent,
            group_key: "proj".into(),
            cwd: PathBuf::from(r"C:\dev\proj"),
            agent_pids: vec![],
            agent_started_ms: started,
            reported_id: None,
            reported_title: None,
            current_session_id: cur.map(str::to_string),
            last_submit_ms: submit,
        };

        for agent in [HistoryAgent::Antigravity, HistoryAgent::Junie] {
            let sessions = vec![
                sess(agent, "ses_1", "First", 200),
                sess(agent, "ses_2", "Second", 300),
            ];
            let t1 = mk_q(1, agent, 100, Some("ses_1"), None);
            let t2 = mk_q(2, agent, 150, None, None);
            let all = [t1.clone(), t2.clone()];

            // Tab 1 keeps ses_1; Tab 2 binds sole unclaimed ses_2 (never steals ses_1).
            assert_eq!(resolve_pane_session(&t1, &all, &sessions).unwrap().id, "ses_1");
            assert_eq!(resolve_pane_session(&t2, &all, &sessions).unwrap().id, "ses_2");

            // Tab 2 submits /new producing a single newer unclaimed ses_3 -> switches to ses_3.
            let mut sessions_new = sessions.clone();
            sessions_new.push(sess(agent, "ses_3", "Fresh", 500));
            let t2_bound = mk_q(2, agent, 150, Some("ses_2"), Some(400));
            let all_new = [t1.clone(), t2_bound.clone()];
            assert_eq!(resolve_pane_session(&t1, &all_new, &sessions_new).unwrap().id, "ses_1");
            assert_eq!(resolve_pane_session(&t2_bound, &all_new, &sessions_new).unwrap().id, "ses_3");

            // Ambiguity guard: 2 unclaimed newer sessions -> keep existing / leave unmatched.
            sessions_new.push(sess(agent, "ses_4", "AlsoFresh", 550));
            assert_eq!(resolve_pane_session(&t2_bound, &all_new, &sessions_new).unwrap().id, "ses_2");
            let t2_unmatched = mk_q(2, agent, 400, None, Some(400));
            assert!(resolve_pane_session(&t2_unmatched, &[t1, t2_unmatched.clone()], &sessions_new).is_none());
        }
    }

    #[test]
    fn resolve_pane_session_handles_second_precision_timestamps_and_extra_enter() {
        let sess = |id: &str, title: &str, updated_ms| AgentSession {
            agent: HistoryAgent::Antigravity,
            id: id.into(),
            title: title.into(),
            has_title: true,
            cwd: PathBuf::from(r"C:\dev\proj"),
            group_key: "proj".into(),
            updated_ms,
            active_pids: vec![],
        };
        let mk_q = |tab_id, started, cur: Option<&str>, submit: Option<i64>| PaneSessionQuery {
            tab_id,
            pane_id: tab_id,
            agent: HistoryAgent::Antigravity,
            group_key: "proj".into(),
            cwd: PathBuf::from(r"C:\dev\proj"),
            agent_pids: vec![],
            agent_started_ms: started,
            reported_id: None,
            reported_title: None,
            current_session_id: cur.map(str::to_string),
            last_submit_ms: submit,
        };

        // Second-precision timestamp (..5000 ms) matches submit later in the same second (..5850 ms),
        // while a session from the previous second (..4000 ms) is rejected.
        let base = 1_700_000_000_000_i64;
        let sec_sessions = vec![
            sess("ses_prev", "Prev", base + 4_000),
            sess("ses_same", "SameSec", base + 5_000),
        ];
        let q_single = mk_q(1, base + 5_850, None, Some(base + 5_850));
        assert_eq!(
            resolve_pane_session(&q_single, std::slice::from_ref(&q_single), &sec_sessions)
                .unwrap()
                .id,
            "ses_same"
        );
        let q_only_prev = mk_q(1, base + 5_850, None, Some(base + 5_850));
        assert!(resolve_pane_session(&q_only_prev, std::slice::from_ref(&q_only_prev), &sec_sessions[..1]).is_none());

        // Multi-tab: Tab 2 ran /new (creating ses_3 at 400) then pressed Enter again at 450 (e.g. approval).
        let multi = vec![
            sess("ses_1", "First", 200),
            sess("ses_2", "Second", 300),
            sess("ses_3", "Fresh", 400),
        ];
        let t1_idle = mk_q(1, 100, Some("ses_1"), None);
        let t2_extra_enter = mk_q(2, 150, Some("ses_2"), Some(450));
        assert_eq!(
            resolve_pane_session(&t2_extra_enter, &[t1_idle.clone(), t2_extra_enter.clone()], &multi)
                .unwrap()
                .id,
            "ses_3"
        );
        // If Tab 1 also submitted after ses_2's updated_ms, ambiguity guard keeps ses_2.
        let t1_also_submitted = mk_q(1, 100, Some("ses_1"), Some(420));
        assert_eq!(
            resolve_pane_session(&t2_extra_enter, &[t1_also_submitted, t2_extra_enter.clone()], &multi)
                .unwrap()
                .id,
            "ses_2"
        );
    }

    #[test]
    fn normalize_epoch_and_sqlite_timestamp_formats() {
        assert_eq!(normalize_epoch_to_ms(0), 0);
        assert_eq!(normalize_epoch_to_ms(1_700_000_000), 1_700_000_000_000);
        assert_eq!(normalize_epoch_to_ms(1_700_000_000_123), 1_700_000_000_123);
        assert_eq!(normalize_epoch_to_ms(1_700_000_000_123_456), 1_700_000_000_123);
        assert_eq!(normalize_epoch_to_ms(1_700_000_000_123_456_789), 1_700_000_000_123);

        let rfc = parse_timestamp_ms("2026-12-24T10:00:00Z").unwrap();
        let sql = parse_timestamp_ms("2026-12-24 10:00:00").unwrap();
        assert_eq!(sql, rfc);
    }

    #[test]
    fn session_rechecks_fire_twice_and_stop_at_idle() {
        use std::time::{Duration, Instant};
        let mut r = SessionRechecks::default();
        let t0 = Instant::now();
        assert_eq!(r.next_wakeup(t0), None);

        r.schedule_after_turn_end(HistoryAgent::Antigravity, t0);
        assert_eq!(r.next_wakeup(t0), Some(Duration::from_secs(2)));
        assert!(r.take_due(t0 + Duration::from_secs(1)).is_empty());

        assert_eq!(r.take_due(t0 + Duration::from_secs(2)), vec![HistoryAgent::Antigravity]);
        assert_eq!(
            r.next_wakeup(t0 + Duration::from_secs(2)),
            Some(Duration::from_secs(3))
        );
        assert_eq!(r.take_due(t0 + Duration::from_secs(5)), vec![HistoryAgent::Antigravity]);
        assert_eq!(
            r.next_wakeup(t0 + Duration::from_secs(5)),
            Some(Duration::from_secs(7))
        );
        assert_eq!(r.take_due(t0 + Duration::from_secs(12)), vec![HistoryAgent::Antigravity]);
        assert_eq!(r.next_wakeup(t0 + Duration::from_secs(12)), None);

        r.schedule_after_turn_end(HistoryAgent::Antigravity, t0);
        r.cancel(HistoryAgent::Antigravity);
        assert_eq!(r.next_wakeup(t0), None);
    }

    #[test]
    fn e2e_restored_hidden_tabs_new_session_switch_and_delayed_rechecks() {
        use std::time::{Duration, Instant};
        let mut ws = crate::layout::tests::bare(&[("Tab1", false), ("Tab2", false)]);
        ws.tabs[0].resumed_session_id = Some("ses_a".into());
        ws.tabs[1].resumed_session_id = Some("ses_b".into());
        let tab2_id = ws.tabs[1].id;
        let tab2_pane = ws.tabs[1].focused_pane;
        ws.tabs[1]
            .pending_panes
            .insert(tab2_pane, crate::layout::PaneSpawnState::Starting);
        let sess2 = crate::terminal::TerminalSession::spawn_test_harness();
        ws.attach_restored(tab2_id, tab2_pane, sess2);
        assert_eq!(
            ws.tabs[1].sessions[&tab2_pane]
                .agent()
                .resolved_session_id
                .as_deref(),
            Some("ses_b")
        );

        let now_ms = 2_000_000_i64;
        let cwd = PathBuf::from(r"C:\Work\App");
        let sessions = vec![
            AgentSession {
                agent: HistoryAgent::Antigravity,
                id: "ses_a".into(),
                title: "First".into(),
                has_title: true,
                cwd: cwd.clone(),
                group_key: "App".into(),
                updated_ms: now_ms - 5000,
                active_pids: Vec::new(),
            },
            AgentSession {
                agent: HistoryAgent::Antigravity,
                id: "ses_b".into(),
                title: "Sibling".into(),
                has_title: true,
                cwd: cwd.clone(),
                group_key: "App".into(),
                updated_ms: now_ms - 1000,
                active_pids: Vec::new(),
            },
        ];
        let q1 = PaneSessionQuery {
            tab_id: ws.tabs[0].id,
            pane_id: ws.tabs[0].focused_pane,
            agent: HistoryAgent::Antigravity,
            group_key: "App".into(),
            cwd: cwd.clone(),
            agent_pids: Vec::new(),
            agent_started_ms: now_ms - 10_000,
            reported_id: None,
            reported_title: None,
            current_session_id: Some("ses_a".into()),
            last_submit_ms: None,
        };
        let q2 = PaneSessionQuery {
            tab_id: tab2_id,
            pane_id: tab2_pane,
            agent: HistoryAgent::Antigravity,
            group_key: "App".into(),
            cwd: cwd.clone(),
            agent_pids: Vec::new(),
            agent_started_ms: now_ms - 10_000,
            reported_id: Some("ses_b".into()),
            reported_title: None,
            current_session_id: Some("ses_b".into()),
            last_submit_ms: None,
        };
        let all = [q1.clone(), q2];
        let picked = resolve_pane_session(&q1, &all, &sessions);
        assert_eq!(picked.map(|s| s.id), Some("ses_a".into()));

        // Simulate /new switching tab1 to ses_c while tab2 keeps ses_b.
        assert!(ws.tabs[0].apply_session_update(
            HistoryAgent::Antigravity,
            "ses_c".into(),
            Some("Fresh turn".into()),
        ));
        assert_eq!(ws.tabs[0].resumed_session_id.as_deref(), Some("ses_c"));
        assert_eq!(ws.tabs[0].shown_name(), "Fresh turn");
        assert_eq!(ws.tabs[1].resumed_session_id.as_deref(), Some("ses_b"));

        let mut rechecks = SessionRechecks::default();
        let t0 = Instant::now();
        rechecks.schedule_after_turn_end(HistoryAgent::Antigravity, t0);
        assert_eq!(rechecks.take_due(t0 + Duration::from_secs(2)), vec![HistoryAgent::Antigravity]);
        assert_eq!(rechecks.take_due(t0 + Duration::from_secs(5)), vec![HistoryAgent::Antigravity]);
        assert_eq!(rechecks.take_due(t0 + Duration::from_secs(12)), vec![HistoryAgent::Antigravity]);
        assert_eq!(rechecks.next_wakeup(t0 + Duration::from_secs(12)), None);
    }
}
