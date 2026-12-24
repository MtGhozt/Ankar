//! Read-only Claude Code usage (`~/.claude/projects/<project>/<uuid>.jsonl`).
//! Skips `<synthetic>` and zero-token entries; never decodes message text.

use super::{
    bump_activity, bytes_contains, file_stat, local_calendar_day, merge_days, merge_models,
    window_idx, AgentFilter, AgentRow, DayBucket, ModelRow, Source, StatsSnapshot, Tokens,
};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const AGENT_NAME: &str = "Claude";
const PROVIDER: &str = "anthropic";

#[derive(Clone, Debug)]
struct CallRecord {
    message_id: String,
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

pub(super) fn projects_root() -> Option<PathBuf> {
    let p = dirs::home_dir()?.join(".claude").join("projects");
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
    let Some(root) = projects_root() else {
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
    let Ok(projects) = std::fs::read_dir(root) else {
        return;
    };
    super::mark_token_loader_ok(snaps, AGENT_NAME);
    let keep = AgentFilter::allows(filter, Source::Claude, AGENT_NAME);
    let mut accs: Vec<Acc> = snaps.iter().map(|_| Acc::default()).collect();

    // Deduplicate message ids across all files; keep the record with the largest output_tokens.
    let mut dedup: HashMap<String, (usize, CallRecord)> = HashMap::new();
    let mut anon: Vec<(usize, CallRecord)> = Vec::new();
    let mut file_id = 0usize;

    for proj in projects.flatten() {
        let p = proj.path();
        if !p.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&p) else {
            continue;
        };
        for f in files.flatten() {
            let path = f.path();
            if !path.is_file()
                || !path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("jsonl"))
            {
                continue;
            }
            let records = if use_cache {
                read_cached(&path)
            } else {
                let mut state = CachedJsonl::default();
                read_incremental(&path, &mut state);
                state.records
            };
            let fid = file_id;
            file_id += 1;
            for rec in records {
                if rec.message_id.is_empty() {
                    anon.push((fid, rec));
                } else {
                    match dedup.get_mut(&rec.message_id) {
                        Some((_, existing)) => {
                            if rec.tokens.output > existing.tokens.output {
                                *existing = rec;
                            }
                        }
                        None => {
                            dedup.insert(rec.message_id.clone(), (fid, rec));
                        }
                    }
                }
            }
        }
    }

    let mut sessions_by_win: Vec<std::collections::HashSet<usize>> =
        snaps.iter().map(|_| std::collections::HashSet::new()).collect();
    for (fid, call) in dedup.into_values().chain(anon) {
        if call.time_ms <= 0 || call.time_ms < scan_since || call.time_ms >= until_ms {
            continue;
        }
        let i = window_idx(split_ms, call.time_ms, snaps.len());
        let acc = &mut accs[i];
        acc.tasks = acc.tasks.saturating_add(1);
        acc.tokens.add_assign(&call.tokens);
        if !keep {
            continue;
        }
        sessions_by_win[i].insert(fid);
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

    for (i, (snap, mut acc)) in snaps.iter_mut().zip(accs).enumerate() {
        acc.sessions = sessions_by_win[i].len() as u64;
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
            source: Source::Claude,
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
        if !bytes_contains(&line, b"assistant") || !bytes_contains(&line, b"usage") {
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
    let ev: ClaudeLine = serde_json::from_slice(line).ok()?;
    let is_assistant = ev.kind == "assistant" || ev.message.role == "assistant";
    if !is_assistant {
        return None;
    }
    if ev.message.model == "<synthetic>" {
        return None;
    }
    let u = ev.message.usage?;
    let tokens = Tokens {
        input: u.input_tokens,
        output: u.output_tokens,
        reasoning: 0,
        cache_read: u.cache_read_input_tokens,
        cache_write: u.cache_creation_input_tokens,
    };
    if tokens.total() == 0 && tokens.cache_read == 0 && tokens.cache_write == 0 {
        return None;
    }
    let time_ms = ev.timestamp.parse::<jiff::Timestamp>().ok()?.as_millisecond();
    Some(CallRecord {
        message_id: ev.message.id,
        time_ms,
        model: ev.message.model,
        tokens,
    })
}

#[derive(Deserialize)]
struct ClaudeLine {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    timestamp: String,
    #[serde(default)]
    message: ClaudeMessage,
}

#[derive(Deserialize, Default)]
struct ClaudeMessage {
    #[serde(default)]
    id: String,
    #[serde(default)]
    role: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    usage: Option<ClaudeUsage>,
}

#[derive(Deserialize, Default)]
struct ClaudeUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_skips_synthetic_and_deduplicates_message_id() {
        let dir = std::env::temp_dir().join(format!("ankar-claude-test-{}", std::process::id()));
        let proj = dir.join("proj1");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&proj).unwrap();
        let file = proj.join("sess.jsonl");

        let syn = r#"{"type":"assistant","timestamp":"2026-11-01T10:00:00Z","message":{"id":"m0","model":"<synthetic>","usage":{"input_tokens":0,"output_tokens":0}}}"#;
        let m1a = r#"{"type":"assistant","timestamp":"2026-11-01T10:01:00Z","message":{"id":"m1","model":"claude-sonnet-4-6","usage":{"input_tokens":100,"output_tokens":20,"cache_read_input_tokens":300,"cache_creation_input_tokens":50}}}"#;
        let m1b = r#"{"type":"assistant","timestamp":"2026-11-01T10:01:02Z","message":{"id":"m1","model":"claude-sonnet-4-6","usage":{"input_tokens":100,"output_tokens":60,"cache_read_input_tokens":300,"cache_creation_input_tokens":50}}}"#;
        std::fs::write(&file, format!("{syn}\n{m1a}\n{m1b}\n")).unwrap();

        let mut snaps = [StatsSnapshot::default()];
        load_root_into(&dir, &mut snaps, &jiff::tz::TimeZone::UTC, 0, 0, i64::MAX, None, false);
        assert_eq!(snaps[0].steps, 1);
        assert_eq!(snaps[0].tokens.input, 100);
        assert_eq!(snaps[0].tokens.output, 60);
        assert_eq!(snaps[0].tokens.cache_read, 300);
        assert_eq!(snaps[0].tokens.cache_write, 50);
        assert_eq!(snaps[0].agents[0].name, "Claude");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
