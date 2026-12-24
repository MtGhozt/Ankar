//! Read-only Antigravity SQLite (`~/.gemini/antigravity{,-cli}/conversations/*.db`).
//! Parses bounded protobuf metadata for token counts, model names and timestamps only.
//! Never decodes message text, never writes, and never uses `immutable=1` (WAL must be read).

use super::{
    bump_activity, file_stat, local_calendar_day, merge_days, merge_models, wal_path, window_idx,
    AgentFilter, AgentRow, DayBucket, ModelRow, Source, StatsSnapshot, Tokens,
};
use rusqlite::{Connection, OpenFlags};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const AGENT_NAME: &str = "Antigravity";
const PROVIDER: &str = "antigravity";
const MAX_BLOB_BYTES: usize = 16 * 1024 * 1024;
const MAX_PROTO_DEPTH: u8 = 8;

#[derive(Clone, Debug)]
struct CallRecord {
    response_id: String,
    time_ms: i64,
    model: String,
    tokens: Tokens,
}

type FileStat = (u64, u128);
type DbStamp = (Option<FileStat>, Option<FileStat>);

#[derive(Clone)]
struct CachedDb {
    stamp: DbStamp,
    calls: Vec<CallRecord>,
}

static DB_CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedDb>>> = OnceLock::new();

pub(super) fn conversation_dirs() -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for folder in ["antigravity-cli", "antigravity"] {
        let p = home.join(".gemini").join(folder).join("conversations");
        if p.is_dir() {
            out.push(p);
        }
    }
    out
}

pub fn load_into(
    snaps: &mut [StatsSnapshot],
    tz: &jiff::tz::TimeZone,
    split_ms: i64,
    scan_since: i64,
    until_ms: i64,
    filter: Option<&AgentFilter>,
) {
    let dirs = conversation_dirs();
    if dirs.is_empty() {
        return;
    }
    load_dirs_into(&dirs, snaps, tz, split_ms, scan_since, until_ms, filter, true);
}

#[derive(Default)]
struct Acc {
    tasks: u64,
    sessions: u64,
    steps: u64,
    tokens: Tokens,
    total_tokens: Tokens,
    models: HashMap<(String, String), ModelRow>,
    days: HashMap<String, DayBucket>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn load_dirs_into(
    dirs: &[PathBuf],
    snaps: &mut [StatsSnapshot],
    tz: &jiff::tz::TimeZone,
    split_ms: i64,
    scan_since: i64,
    until_ms: i64,
    filter: Option<&AgentFilter>,
    use_cache: bool,
) {
    let keep = AgentFilter::allows(filter, Source::Antigravity, AGENT_NAME);
    let mut accs: Vec<Acc> = snaps.iter().map(|_| Acc::default()).collect();
    let mut seen_ids: HashSet<String> = HashSet::new();

    let mut any_dir_ok = false;
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        any_dir_ok = true;
        let mut dbs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("db"))
            })
            .collect();
        dbs.sort();
        for db in dbs {
            let calls = if use_cache {
                load_db_cached(&db)
            } else {
                parse_db(&db)
            };
            let mut touched_win = vec![false; snaps.len()];
            for call in calls {
                if !call.response_id.is_empty() && !seen_ids.insert(call.response_id) {
                    continue;
                }
                if call.time_ms <= 0 || call.time_ms < scan_since || call.time_ms >= until_ms {
                    continue;
                }
                let i = window_idx(split_ms, call.time_ms, snaps.len());
                touched_win[i] = true;
                let acc = &mut accs[i];
                acc.tasks = acc.tasks.saturating_add(1);
                acc.tokens.add_assign(&call.tokens);
                if !keep {
                    continue;
                }
                acc.steps = acc.steps.saturating_add(1);
                acc.total_tokens.add_assign(&call.tokens);
                bump_activity(&mut snaps[i].activity, tz, call.time_ms);
                let day = local_calendar_day(tz, call.time_ms);
                let d = acc.days.entry(day.clone()).or_insert_with(|| DayBucket {
                    day,
                    ..DayBucket::default()
                });
                super::add_day_agent(d, AGENT_NAME, call.tokens.input, call.tokens.output);
                d.tasks = d.tasks.saturating_add(1);
                let model = if call.model.is_empty() {
                    "unknown".to_string()
                } else {
                    call.model
                };
                let entry = acc
                    .models
                    .entry((PROVIDER.to_string(), model.clone()))
                    .or_insert_with(|| ModelRow {
                        provider: PROVIDER.into(),
                        model,
                        steps: 0,
                        tokens: Tokens::default(),
                        cost: 0.0,
                        agents: Vec::new(),
                    });
                entry.steps = entry.steps.saturating_add(1);
                entry.tokens.add_assign(&call.tokens);
                super::add_model_agent(&mut entry.agents, AGENT_NAME, call.tokens.total());
            }
            if keep {
                for (i, touched) in touched_win.into_iter().enumerate() {
                    if touched {
                        accs[i].sessions = accs[i].sessions.saturating_add(1);
                    }
                }
            }
        }
    }

    if any_dir_ok {
        super::mark_token_loader_ok(snaps, AGENT_NAME);
    }
    for (snap, acc) in snaps.iter_mut().zip(accs) {
        if acc.tasks == 0 {
            continue;
        }
        let Acc {
            tasks,
            sessions,
            steps,
            tokens,
            total_tokens,
            models,
            days,
        } = acc;
        snap.agents.push(AgentRow {
            source: Source::Antigravity,
            name: AGENT_NAME.into(),
            busy_secs: 0,
            waiting_secs: 0,
            tasks,
            tokens: Some(tokens),
            modes: String::new(),
        });
        snap.sessions = snap.sessions.saturating_add(sessions);
        snap.steps = snap.steps.saturating_add(steps);
        snap.tokens.add_assign(&total_tokens);
        merge_models(&mut snap.models, models.into_values());
        merge_days(&mut snap.days, days.into_values());
    }
}

fn load_db_cached(path: &Path) -> Vec<CallRecord> {
    let stamp = (file_stat(path), file_stat(&wal_path(path)));
    let cache = DB_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(path) {
            if hit.stamp == stamp {
                return hit.calls.clone();
            }
        }
    }
    let calls = parse_db(path);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(
            path.to_path_buf(),
            CachedDb {
                stamp,
                calls: calls.clone(),
            },
        );
    }
    calls
}

fn open_readonly(path: &Path) -> Result<Connection, rusqlite::Error> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_URI;
    let s = path.to_string_lossy().replace('\\', "/");
    let uri = if s.starts_with('/') {
        format!("file:{s}?mode=ro")
    } else {
        format!("file:/{s}?mode=ro")
    };
    let conn = Connection::open_with_flags(uri, flags)?;
    let _ = conn.busy_timeout(Duration::from_millis(200));
    let _ = conn.execute_batch(
        "PRAGMA query_only=ON;
         PRAGMA cache_size=-2000;
         PRAGMA temp_store=MEMORY;",
    );
    Ok(conn)
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1 LIMIT 1",
        [name],
        |_| Ok(()),
    )
    .is_ok()
}

fn parse_db(path: &Path) -> Vec<CallRecord> {
    let Ok(conn) = open_readonly(path) else {
        return Vec::new();
    };
    let mut model_by_id: HashMap<String, String> = HashMap::new();
    let mut last_model = String::new();
    let mut gen_calls: Vec<(String, Tokens, String)> = Vec::new();

    if table_exists(&conn, "gen_metadata") {
        if let Ok(mut stmt) = conn.prepare("SELECT data FROM gen_metadata") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0)) {
                for blob in rows.flatten() {
                    if blob.len() > MAX_BLOB_BYTES {
                        continue;
                    }
                    if let Some(parsed) = parse_gen_metadata(&blob) {
                        if !parsed.model.is_empty() {
                            last_model = parsed.model.clone();
                        }
                        if !parsed.response_id.is_empty() && !parsed.model.is_empty() {
                            model_by_id.insert(parsed.response_id.clone(), parsed.model.clone());
                        }
                        if has_tokens(&parsed.tokens) {
                            gen_calls.push((parsed.response_id, parsed.tokens, parsed.model));
                        }
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    let mut step_ids: HashSet<String> = HashSet::new();
    if table_exists(&conn, "steps") {
        if let Ok(mut stmt) = conn.prepare("SELECT metadata FROM steps") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, Vec<u8>>(0)) {
                for blob in rows.flatten() {
                    if blob.len() > MAX_BLOB_BYTES {
                        continue;
                    }
                    let Some((time_ms, response_id, tokens)) = parse_step_metadata(&blob) else {
                        continue;
                    };
                    if !has_tokens(&tokens) {
                        continue;
                    }
                    if !response_id.is_empty() && !step_ids.insert(response_id.clone()) {
                        continue;
                    }
                    let model = model_by_id
                        .get(&response_id)
                        .cloned()
                        .filter(|m| !m.is_empty())
                        .or_else(|| (!last_model.is_empty()).then(|| last_model.clone()))
                        .unwrap_or_else(|| "unknown".into());
                    out.push(CallRecord {
                        response_id,
                        time_ms,
                        model,
                        tokens,
                    });
                }
            }
        }
    }

    // Add gen_metadata calls absent from steps only when trajectory_metadata_blob gives a time.
    let fallback_time = read_trajectory_time(&conn);
    if let Some(time_ms) = fallback_time {
        for (response_id, tokens, model) in gen_calls {
            if !response_id.is_empty() && !step_ids.insert(response_id.clone()) {
                continue;
            }
            let model = if !model.is_empty() {
                model
            } else if !last_model.is_empty() {
                last_model.clone()
            } else {
                "unknown".into()
            };
            out.push(CallRecord {
                response_id,
                time_ms,
                model,
                tokens,
            });
        }
    }
    out
}

fn read_trajectory_time(conn: &Connection) -> Option<i64> {
    if !table_exists(conn, "trajectory_metadata_blob") {
        return None;
    }
    let mut stmt = conn.prepare("SELECT data FROM trajectory_metadata_blob LIMIT 1").ok()?;
    let blob: Vec<u8> = stmt.query_row([], |r| r.get(0)).ok()?;
    if blob.len() > MAX_BLOB_BYTES {
        return None;
    }
    let mut time_ms = None;
    scan_proto(&blob, 0, |field, val| {
        if field == 2 {
            if let ProtoVal::Bytes(b) = val {
                if let Some(t) = parse_timestamp(b) {
                    time_ms = Some(t);
                }
            }
        }
    });
    time_ms
}

fn has_tokens(t: &Tokens) -> bool {
    t.input > 0 || t.output > 0 || t.reasoning > 0 || t.cache_read > 0 || t.cache_write > 0
}

struct ParsedGen {
    response_id: String,
    model: String,
    tokens: Tokens,
}

fn parse_gen_metadata(blob: &[u8]) -> Option<ParsedGen> {
    let mut out = None;
    scan_proto(blob, 0, |field, val| {
        if field == 1 {
            if let ProtoVal::Bytes(chat) = val {
                let mut model_19 = String::new();
                let mut model_21 = String::new();
                let mut usage = None;
                scan_proto(chat, 1, |cf, cv| match (cf, cv) {
                    (4, ProtoVal::Bytes(u)) => usage = parse_usage(u),
                    (19, ProtoVal::Bytes(b)) => {
                        if let Ok(s) = std::str::from_utf8(b) {
                            model_19 = s.to_string();
                        }
                    }
                    (21, ProtoVal::Bytes(b)) => {
                        if let Ok(s) = std::str::from_utf8(b) {
                            model_21 = s.to_string();
                        }
                    }
                    // Field 17 (retries) is intentionally ignored.
                    _ => {}
                });
                let (response_id, tokens) = usage.unwrap_or_default();
                let model = if !model_19.is_empty() {
                    model_19
                } else {
                    model_21
                };
                out = Some(ParsedGen {
                    response_id,
                    model,
                    tokens,
                });
            }
        }
    });
    out
}

fn parse_step_metadata(blob: &[u8]) -> Option<(i64, String, Tokens)> {
    let mut usage = None;
    let mut ts_8 = None;
    let mut ts_1 = None;
    scan_proto(blob, 0, |field, val| match (field, val) {
        (9, ProtoVal::Bytes(b)) => usage = parse_usage(b),
        (8, ProtoVal::Bytes(b)) => ts_8 = parse_timestamp(b),
        (1, ProtoVal::Bytes(b)) => ts_1 = parse_timestamp(b),
        _ => {}
    });
    let (response_id, tokens) = usage?;
    let time_ms = ts_8.or(ts_1).unwrap_or(0);
    Some((time_ms, response_id, tokens))
}

fn parse_usage(blob: &[u8]) -> Option<(String, Tokens)> {
    let mut input = 0u64;
    let mut total_output = 0u64;
    let mut cache_write = 0u64;
    let mut cache_read = 0u64;
    let mut reasoning = 0u64;
    let mut visible_output = 0u64;
    let mut id_11 = String::new();
    let mut id_12 = String::new();
    let mut id_7 = String::new();

    let ok = scan_proto(blob, 2, |field, val| match (field, val) {
        (2, ProtoVal::Varint(v)) => input = v,
        (3, ProtoVal::Varint(v)) => total_output = v,
        (4, ProtoVal::Varint(v)) => cache_write = v,
        (5, ProtoVal::Varint(v)) => cache_read = v,
        (9, ProtoVal::Varint(v)) => reasoning = v,
        (10, ProtoVal::Varint(v)) => visible_output = v,
        (11, ProtoVal::Bytes(b)) => {
            if let Ok(s) = std::str::from_utf8(b) {
                id_11 = s.to_string();
            }
        }
        (12, ProtoVal::Bytes(b)) => {
            if let Ok(s) = std::str::from_utf8(b) {
                id_12 = s.to_string();
            }
        }
        (7, ProtoVal::Bytes(b)) => {
            if let Ok(s) = std::str::from_utf8(b) {
                id_7 = s.to_string();
            }
        }
        _ => {}
    });
    if !ok {
        return None;
    }
    let response_id = if !id_11.is_empty() {
        id_11
    } else if !id_12.is_empty() {
        id_12
    } else {
        id_7
    };
    let output = if visible_output > 0 {
        visible_output
    } else if total_output >= reasoning {
        total_output - reasoning
    } else {
        total_output
    };
    Some((
        response_id,
        Tokens {
            input,
            output,
            reasoning,
            cache_read,
            cache_write,
        },
    ))
}

fn parse_timestamp(blob: &[u8]) -> Option<i64> {
    let mut secs = 0i64;
    let mut nanos = 0i64;
    let ok = scan_proto(blob, 2, |field, val| match (field, val) {
        (1, ProtoVal::Varint(v)) => secs = v as i64,
        (2, ProtoVal::Varint(v)) => nanos = v as i64,
        _ => {}
    });
    if !ok || secs < 1_000_000_000 {
        return None;
    }
    Some(secs.saturating_mul(1000).saturating_add(nanos / 1_000_000))
}

enum ProtoVal<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}

/// Bounded protobuf wire walker. Returns false if the buffer is truncated or malformed.
fn scan_proto<'a>(buf: &'a [u8], depth: u8, mut on_field: impl FnMut(u64, ProtoVal<'a>)) -> bool {
    if depth > MAX_PROTO_DEPTH || buf.len() > MAX_BLOB_BYTES {
        return false;
    }
    let mut pos = 0usize;
    while pos < buf.len() {
        let Some((tag, next)) = read_varint(buf, pos) else {
            return false;
        };
        pos = next;
        let field = tag >> 3;
        let wire = tag & 0x07;
        if field == 0 {
            return false;
        }
        match wire {
            0 => {
                let Some((v, next)) = read_varint(buf, pos) else {
                    return false;
                };
                pos = next;
                on_field(field, ProtoVal::Varint(v));
            }
            1 => {
                let Some(next) = pos.checked_add(8) else {
                    return false;
                };
                if next > buf.len() {
                    return false;
                }
                pos = next;
            }
            2 => {
                let Some((len, next)) = read_varint(buf, pos) else {
                    return false;
                };
                let Ok(len) = usize::try_from(len) else {
                    return false;
                };
                let Some(end) = next.checked_add(len) else {
                    return false;
                };
                if end > buf.len() {
                    return false;
                }
                on_field(field, ProtoVal::Bytes(&buf[next..end]));
                pos = end;
            }
            5 => {
                let Some(next) = pos.checked_add(4) else {
                    return false;
                };
                if next > buf.len() {
                    return false;
                }
                pos = next;
            }
            _ => return false,
        }
    }
    true
}

fn read_varint(buf: &[u8], mut pos: usize) -> Option<(u64, usize)> {
    let mut out = 0u64;
    for shift in (0..70).step_by(7) {
        let b = *buf.get(pos)?;
        pos += 1;
        out |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Some((out, pos));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc_varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let mut b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }

    fn enc_tag(field: u64, wire: u64, out: &mut Vec<u8>) {
        enc_varint((field << 3) | wire, out);
    }

    fn enc_u64(field: u64, v: u64, out: &mut Vec<u8>) {
        enc_tag(field, 0, out);
        enc_varint(v, out);
    }

    fn enc_bytes(field: u64, data: &[u8], out: &mut Vec<u8>) {
        enc_tag(field, 2, out);
        enc_varint(data.len() as u64, out);
        out.extend_from_slice(data);
    }

    fn usage_blob(id: &str, input: u64, total_out: u64, reasoning: u64, vis_out: u64, cache_read: u64) -> Vec<u8> {
        let mut b = Vec::new();
        enc_u64(2, input, &mut b);
        enc_u64(3, total_out, &mut b);
        enc_u64(5, cache_read, &mut b);
        enc_u64(9, reasoning, &mut b);
        enc_u64(10, vis_out, &mut b);
        enc_bytes(11, id.as_bytes(), &mut b);
        b
    }

    fn ts_blob(secs: u64) -> Vec<u8> {
        let mut b = Vec::new();
        enc_u64(1, secs, &mut b);
        b
    }

    #[test]
    fn steps_gen_metadata_dedup_and_truncated_blob() {
        let dir = std::env::temp_dir().join(format!("ankar-agy-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("conv1.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE steps (metadata BLOB);
             CREATE TABLE gen_metadata (data BLOB);
             CREATE TABLE trajectory_metadata_blob (data BLOB);",
        )
        .unwrap();

        let u1 = usage_blob("resp-1", 1000, 150, 50, 100, 5000);
        let mut step1 = Vec::new();
        enc_bytes(9, &u1, &mut step1);
        enc_bytes(8, &ts_blob(1_760_000_000), &mut step1);
        conn.execute("INSERT INTO steps (metadata) VALUES (?1)", [&step1]).unwrap();
        // Duplicate step with same response id should be counted once.
        conn.execute("INSERT INTO steps (metadata) VALUES (?1)", [&step1]).unwrap();
        // Truncated blob must be ignored safely.
        conn.execute("INSERT INTO steps (metadata) VALUES (?1)", [b"\x4a\xff\xff".as_slice()]).unwrap();

        // gen_metadata provides model name for resp-1 and a retry in field 17.
        let mut chat = Vec::new();
        enc_bytes(4, &u1, &mut chat);
        enc_bytes(19, b"gemini-3.8-flash-n", &mut chat);
        enc_bytes(17, &u1, &mut chat);
        let mut gm = Vec::new();
        enc_bytes(1, &chat, &mut gm);
        conn.execute("INSERT INTO gen_metadata (data) VALUES (?1)", [&gm]).unwrap();

        let mut gen_only_chat = Vec::new();
        let u2 = usage_blob("resp-2", 200, 80, 0, 80, 0);
        enc_bytes(4, &u2, &mut gen_only_chat);
        enc_bytes(21, b"claude-sonnet-4-6", &mut gen_only_chat);
        let mut gm2 = Vec::new();
        enc_bytes(1, &gen_only_chat, &mut gm2);
        conn.execute("INSERT INTO gen_metadata (data) VALUES (?1)", [&gm2]).unwrap();

        let mut traj = Vec::new();
        enc_bytes(2, &ts_blob(1_760_000_100), &mut traj);
        conn.execute("INSERT INTO trajectory_metadata_blob (data) VALUES (?1)", [&traj]).unwrap();
        drop(conn);

        let mut snaps = [StatsSnapshot::default()];
        load_dirs_into(std::slice::from_ref(&dir), &mut snaps, &jiff::tz::TimeZone::UTC, 0, 0, i64::MAX, None, false);
        let snap = &snaps[0];
        assert_eq!(snap.steps, 2);
        assert_eq!(snap.tokens.input, 1200);
        assert_eq!(snap.tokens.output, 180);
        assert_eq!(snap.tokens.reasoning, 50);
        assert_eq!(snap.tokens.cache_read, 5000);
        assert_eq!(snap.agents.len(), 1);
        assert_eq!(snap.agents[0].name, "Antigravity");
        assert!(snap.models.iter().any(|m| m.model == "gemini-3.8-flash-n"));
        assert!(snap.models.iter().any(|m| m.model == "claude-sonnet-4-6"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
