//! Read-only Copilot CLI usage (`~/.copilot/session-state/<uuid>/events.jsonl`).
//! Streams lines incrementally with a per-file cache and never decodes message text.

use super::{
    bump_activity, bytes_contains, file_stat, local_calendar_day, merge_days, merge_models,
    window_idx, AgentFilter, AgentRow, DayBucket, ModelRow, Source, StatsSnapshot, Tokens,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const AGENT_NAME: &str = "Copilot";
const PROVIDER: &str = "github-copilot";
const MARKER: &[u8] = b"session.usage_record";

#[derive(Clone, Debug)]
struct CallRecord {
    usage_id: String,
    time_ms: i64,
    model: String,
    tokens: Tokens,
}

#[derive(Clone, Default)]
struct CachedJsonl {
    offset: u64,
    size: u64,
    mtime_ns: u128,
    records: Vec<CallRecord>,
}

static FILE_CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedJsonl>>> = OnceLock::new();

pub(super) fn sessions_root() -> Option<PathBuf> {
    let p = dirs::home_dir()?.join(".copilot").join("session-state");
    p.is_dir().then_some(p)
}

pub fn load_into(
    snaps: &mut [StatsSnapshot],
    tz: &jiff::tz::TimeZone,
    split_ms: i64,
    scan_since: i64,
    until_ms: i64,
    filter: Option<&AgentFilter>,
) {
    let Some(root) = sessions_root() else {
        return;
    };
    load_root_into(&root, snaps, tz, split_ms, scan_since, until_ms, filter, true);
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
pub(super) fn load_root_into(
    root: &Path,
    snaps: &mut [StatsSnapshot],
    tz: &jiff::tz::TimeZone,
    split_ms: i64,
    scan_since: i64,
    until_ms: i64,
    filter: Option<&AgentFilter>,
    use_cache: bool,
) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    super::mark_token_loader_ok(snaps, AGENT_NAME);
    let keep = AgentFilter::allows(filter, Source::Copilot, AGENT_NAME);
    let mut accs: Vec<Acc> = snaps.iter().map(|_| Acc::default()).collect();
    let mut seen_ids: HashSet<String> = HashSet::new();

    for entry in entries.flatten() {
        let path = entry.path().join("events.jsonl");
        if !path.is_file() {
            continue;
        }
        let records = if use_cache {
            read_cached(&path)
        } else {
            let mut state = CachedJsonl::default();
            read_incremental(&path, &mut state);
            state.records
        };
        let mut touched_win = vec![false; snaps.len()];
        for call in records {
            if !call.usage_id.is_empty() && !seen_ids.insert(call.usage_id) {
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
            let m = acc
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
            m.steps = m.steps.saturating_add(1);
            m.tokens.add_assign(&call.tokens);
            super::add_model_agent(&mut m.agents, AGENT_NAME, call.tokens.total());
        }
        if keep {
            for (i, touched) in touched_win.into_iter().enumerate() {
                if touched {
                    accs[i].sessions = accs[i].sessions.saturating_add(1);
                }
            }
        }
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
            source: Source::Copilot,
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

fn read_cached(path: &Path) -> Vec<CallRecord> {
    let Some((size, mtime_ns)) = file_stat(path) else {
        return Vec::new();
    };
    let cache = FILE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut state = if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(path) {
            if hit.size == size && hit.mtime_ns == mtime_ns {
                return hit.records.clone();
            }
            hit.clone()
        } else {
            CachedJsonl::default()
        }
    } else {
        CachedJsonl::default()
    };
    read_incremental(path, &mut state);
    let out = state.records.clone();
    if let Ok(mut guard) = cache.lock() {
        guard.insert(path.to_path_buf(), state);
    }
    out
}

/// Reads only appended complete lines (ending in `\n`); re-reads from 0 if the file shrank.
/// Returns the number of bytes read in this call.
fn read_incremental(path: &Path, state: &mut CachedJsonl) -> u64 {
    let Some((size, mtime_ns)) = file_stat(path) else {
        return 0;
    };
    if size < state.offset {
        state.offset = 0;
        state.records.clear();
    }
    let Ok(mut file) = File::open(path) else {
        return 0;
    };
    if file.seek(SeekFrom::Start(state.offset)).is_err() {
        return 0;
    }
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut line = Vec::new();
    let mut bytes_read = 0u64;
    loop {
        line.clear();
        let Ok(n) = reader.read_until(b'\n', &mut line) else {
            break;
        };
        if n == 0 || !line.ends_with(b"\n") {
            break;
        }
        state.offset = state.offset.saturating_add(n as u64);
        bytes_read = bytes_read.saturating_add(n as u64);
        if !bytes_contains(&line, MARKER) {
            continue;
        }
        if let Some(rec) = parse_line(&line) {
            state.records.push(rec);
        }
    }
    state.size = size;
    state.mtime_ns = mtime_ns;
    bytes_read
}

fn parse_line(line: &[u8]) -> Option<CallRecord> {
    let ev: EventLine = serde_json::from_slice(line).ok()?;
    if ev.kind != "session.usage_record" {
        return None;
    }
    let time_ms = ev.timestamp.parse::<jiff::Timestamp>().ok()?.as_millisecond();
    let usage = ev.data.usage;
    let input = usage
        .input_tokens
        .saturating_sub(usage.cache_read_tokens)
        .saturating_sub(usage.cache_write_tokens);
    let tokens = Tokens {
        input,
        output: usage.output_tokens,
        reasoning: usage.reasoning_tokens,
        cache_read: usage.cache_read_tokens,
        cache_write: usage.cache_write_tokens,
    };
    if tokens.total() == 0 && tokens.cache_read == 0 && tokens.cache_write == 0 {
        return None;
    }
    Some(CallRecord {
        usage_id: usage.accounting.usage_id,
        time_ms,
        model: usage.model,
        tokens,
    })
}

#[derive(Deserialize)]
struct EventLine {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    timestamp: String,
    #[serde(default)]
    data: EventData,
}

#[derive(Deserialize, Default)]
struct EventData {
    #[serde(default)]
    usage: Usage,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Usage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_read_tokens: u64,
    #[serde(default)]
    cache_write_tokens: u64,
    #[serde(default)]
    reasoning_tokens: u64,
    #[serde(default)]
    model: String,
    #[serde(default)]
    accounting: Accounting,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Accounting {
    #[serde(default)]
    usage_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copilot_subtracts_cache_ignores_checkpoints_and_handles_append_truncate() {
        let dir = std::env::temp_dir().join(format!("ankar-copilot-test-{}", std::process::id()));
        let sess = dir.join("u1");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&sess).unwrap();
        let file = sess.join("events.jsonl");

        let l1 = r#"{"type":"session.usage_checkpoint","timestamp":"2026-11-01T10:00:00Z","data":{"usage":{"inputTokens":99999}}}"#;
        let l2 = r#"{"type":"session.shutdown","timestamp":"2026-11-01T10:00:01Z","data":{"usage":{"inputTokens":99999}}}"#;
        let l3 = r#"{"type":"session.usage_record","agentId":"sub","timestamp":"2026-11-01T10:01:00Z","data":{"usage":{"inputTokens":1500,"outputTokens":200,"cacheReadTokens":400,"cacheWriteTokens":100,"reasoningTokens":50,"model":"gpt-5","accounting":{"usageId":"id-1"}}}}"#;
        std::fs::write(&file, format!("{l1}\n{l2}\n{l3}\n")).unwrap();

        let mut state = CachedJsonl::default();
        let first_read = read_incremental(&file, &mut state);
        assert!(first_read > 0);
        assert_eq!(state.records.len(), 1);
        assert_eq!(state.records[0].tokens.input, 1000);

        // Append a second record (and duplicate id-1) — only new bytes are read.
        let l4 = r#"{"type":"session.usage_record","timestamp":"2026-11-01T10:02:00Z","data":{"usage":{"inputTokens":500,"outputTokens":50,"cacheReadTokens":0,"cacheWriteTokens":0,"reasoningTokens":0,"model":"gpt-5","accounting":{"usageId":"id-2"}}}}"#;
        let content = format!("{l1}\n{l2}\n{l3}\n{l3}\n{l4}\n");
        std::fs::write(&file, &content).unwrap();
        let second_read = read_incremental(&file, &mut state);
        assert!(second_read < content.len() as u64, "should read only appended bytes");

        let mut snaps = [StatsSnapshot::default()];
        load_root_into(&dir, &mut snaps, &jiff::tz::TimeZone::UTC, 0, 0, i64::MAX, None, false);
        assert_eq!(snaps[0].steps, 2);
        assert_eq!(snaps[0].tokens.input, 1500);
        assert_eq!(snaps[0].tokens.output, 250);

        // Truncation resets and re-reads from 0.
        std::fs::write(&file, format!("{l4}\n")).unwrap();
        let third_read = read_incremental(&file, &mut state);
        assert_eq!(third_read, (l4.len() + 1) as u64);
        assert_eq!(state.records.len(), 1);
        assert_eq!(state.records[0].usage_id, "id-2");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
