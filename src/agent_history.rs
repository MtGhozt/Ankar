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

    pub fn matches_name(self, raw: &str) -> bool {
        let low = raw.trim().to_ascii_lowercase();
        match self {
            Self::OpenCode => low == "opencode",
            Self::Copilot => low == "copilot",
            Self::Junie => low == "junie",
            Self::Antigravity => low == "antigravity" || low == "agy",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSession {
    pub agent: HistoryAgent,
    pub id: String,
    pub title: String,
    pub cwd: PathBuf,
    pub group_key: String,
    pub updated_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RawSession {
    agent: HistoryAgent,
    id: String,
    title: String,
    cwd: PathBuf,
    updated_ms: i64,
}

#[derive(Default)]
pub struct AgentHistoryLoader {
    sessions: Vec<AgentSession>,
    rx: Option<Receiver<Vec<AgentSession>>>,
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
                cwd: cwd.clone(),
                group_key: group_key.to_string(),
                updated_ms: now_ms - 12 * min,
            },
            AgentSession {
                agent: HistoryAgent::Antigravity,
                id: "11111111-2222-3333-4444-555555555555".into(),
                title: "Revisar probe OSC 7501 en ConPTY".into(),
                cwd: cwd.clone(),
                group_key: group_key.to_string(),
                updated_ms: now_ms - 2 * hr,
            },
            AgentSession {
                agent: HistoryAgent::Copilot,
                id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into(),
                title: "Fix claude parser edge cases".into(),
                cwd: cwd.clone(),
                group_key: group_key.to_string(),
                updated_ms: now_ms - 5 * hr,
            },
            AgentSession {
                agent: HistoryAgent::Junie,
                id: "session-261224-120000-ab12".into(),
                title: "Tests de confirmación de cierre".into(),
                cwd: cwd.clone(),
                group_key: group_key.to_string(),
                updated_ms: now_ms - 26 * hr,
            },
            AgentSession {
                agent: HistoryAgent::OpenCode,
                id: "ses_00000000000000000000000001".into(),
                title: "Ajustar colores de modelos".into(),
                cwd: cwd.clone(),
                group_key: group_key.to_string(),
                updated_ms: now_ms - 3 * 24 * hr,
            },
            AgentSession {
                agent: HistoryAgent::Copilot,
                id: "22222222-3333-4444-5555-666666666666".into(),
                title: "Limpiar strings en español".into(),
                cwd,
                group_key: group_key.to_string(),
                updated_ms: now_ms - 7 * 24 * hr,
            },
        ];
        self.loaded_once = true;
        self.rx = None;
    }
}

fn load_all() -> Vec<AgentSession> {
    let mut raw = Vec::new();
    if let Some(db) = opencode::db_path() {
        raw.extend(read_opencode_from(&db));
    }
    if let Some(root) = copilot::sessions_root() {
        raw.extend(read_copilot_from(&root));
    }
    if let Some(root) = junie::sessions_root() {
        raw.extend(read_junie_from(&root));
    }
    if let Some(db) = antigravity_summaries_db() {
        raw.extend(read_antigravity_from(&db));
    }
    finalize_sessions(raw, true)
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
        let title = clean_title(&r.title, r.agent, r.updated_ms);
        out.push(AgentSession {
            agent: r.agent,
            id: r.id,
            title,
            cwd: r.cwd,
            group_key,
            updated_ms: r.updated_ms,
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
        out.push(RawSession {
            agent: HistoryAgent::Copilot,
            id: id.clone(),
            title,
            cwd,
            updated_ms,
        });
    }
    out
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
    } else if n > 100_000_000_000_000 {
        n / 1_000_000 // nanoseconds -> ms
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
    s.parse::<jiff::Timestamp>()
        .ok()
        .map(|ts| ts.as_millisecond())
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

fn clean_title(raw: &str, agent: HistoryAgent, updated_ms: i64) -> String {
    let collapsed = raw
        .replace(['\r', '\n', '\t'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let sanitized = safe::sanitize_osc_text(&collapsed, MAX_TITLE_CHARS);
    if !sanitized.is_empty() {
        return sanitized;
    }
    if updated_ms > 0 {
        if let Ok(ts) = jiff::Timestamp::from_millisecond(updated_ms) {
            let day = ts
                .to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d");
            return format!("{} {day}", agent.display_name());
        }
    }
    agent.display_name().to_string()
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
                },
                RawSession {
                    agent: HistoryAgent::Copilot,
                    id: "2".into(),
                    title: "B".into(),
                    cwd: dir.join("gone"),
                    updated_ms: 20,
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
}
