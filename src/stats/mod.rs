//! Local-only agent usage stats (OpenCode SQLite, cursor-agent meta, Junie summaries, Ankar busy time).
//! No network, no telemetry. Heavy IO runs on a background thread when the panel opens.

mod ankar;
mod antigravity;
mod charts;
mod claude;
pub(crate) mod copilot;
mod cursor_agent;
pub(crate) mod format;
pub(crate) mod junie;
pub(crate) mod loader;
pub(crate) mod opencode;
mod panel;
mod tables;

pub use ankar::AnkarStatsStore;
pub use loader::StatsRange;
pub use panel::StatsPanel;
pub(crate) use panel::STATS_PANE_MIN_W;

use serde::{Deserialize, Serialize};
use std::time::SystemTime;

/// Which snapshot a row at `time_ms` belongs to when one scan fills both windows:
/// 0 = current (`>= split_ms`), 1 = previous. A single window is always 0.
fn window_idx(split_ms: i64, time_ms: i64, windows: usize) -> usize {
    if windows > 1 && time_ms < split_ms {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod window_tests {
    use super::{fold_agent_rows, window_idx, AgentRow, Source, Tokens};

    #[test]
    fn rows_split_at_boundary() {
        assert_eq!(window_idx(100, 100, 2), 0);
        assert_eq!(window_idx(100, 99, 2), 1);
        assert_eq!(window_idx(100, 0, 1), 0);
    }

    #[test]
    fn fold_agent_rows_keeps_loader_tokens_in_either_order() {
        let loader_row = || AgentRow {
            source: Source::Copilot,
            name: "Copilot".into(),
            busy_secs: 0,
            waiting_secs: 0,
            tasks: 3,
            tokens: Some(Tokens {
                input: 100,
                output: 20,
                ..Tokens::default()
            }),
            modes: String::new(),
        };
        let ankar_row = || AgentRow {
            source: Source::Ankar,
            name: "copilot".into(),
            busy_secs: 60,
            waiting_secs: 5,
            tasks: 1,
            tokens: None,
            modes: String::new(),
        };

        let a = fold_agent_rows(vec![ankar_row(), loader_row()]);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].tokens.as_ref().map(|t| (t.input, t.output)), Some((100, 20)));
        assert_eq!((a[0].busy_secs, a[0].tasks), (60, 4));

        let b = fold_agent_rows(vec![loader_row(), ankar_row()]);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].tokens.as_ref().map(|t| (t.input, t.output)), Some((100, 20)));
        assert_eq!((b[0].busy_secs, b[0].tasks), (60, 4));
    }
}

#[derive(Clone, Debug, Default)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub reasoning: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.reasoning)
    }

    pub fn add_assign(&mut self, other: &Tokens) {
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
    }
}

#[derive(Clone, Debug, Default)]
pub struct ModelRow {
    pub provider: String,
    pub model: String,
    pub steps: u64,
    pub tokens: Tokens,
    pub cost: f64,
    /// Canonical agent name -> token share for this `(provider, model)` row.
    pub agents: Vec<(String, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    OpenCode,
    CursorAgent,
    Ankar,
    Antigravity,
    Copilot,
    Claude,
}

/// Page-wide filter: one AGENTS row. `source` is what the click stored; matching is the tool name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFilter {
    pub source: Source,
    pub name: String,
}

impl AgentFilter {
    /// True when no filter is set or it names this tool, whatever source recorded it.
    pub fn allows(filter: Option<&AgentFilter>, _source: Source, name: &str) -> bool {
        filter.is_none_or(|f| canonical_tool(&f.name).name == canonical_tool(name).name)
    }
}

/// One row per canonical tool name. Later rows add their time, tasks, and tokens.
fn fold_agent_rows(rows: Vec<AgentRow>) -> Vec<AgentRow> {
    let mut out: Vec<AgentRow> = Vec::new();
    for mut row in rows {
        let name = canonical_tool(&row.name).name;
        if let Some(dst) = out.iter_mut().find(|r| r.name == name) {
            dst.busy_secs = dst.busy_secs.saturating_add(row.busy_secs);
            dst.waiting_secs = dst.waiting_secs.saturating_add(row.waiting_secs);
            dst.tasks = dst.tasks.saturating_add(row.tasks);
            match (&mut dst.tokens, row.tokens.take()) {
                (Some(have), Some(extra)) => have.add_assign(&extra),
                (slot @ None, Some(extra)) => *slot = Some(extra),
                _ => {}
            }
            if !row.modes.is_empty() {
                for mode in row.modes.split(", ") {
                    remember_mode(&mut dst.modes, mode);
                }
            }
        } else {
            row.name = name.to_string();
            out.push(row);
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct AgentRow {
    pub source: Source,
    pub name: String,
    pub busy_secs: u64,
    pub waiting_secs: u64,
    pub tasks: u64,
    pub tokens: Option<Tokens>,
    /// OpenCode modes seen on this row (`build`, `plan`, …). Empty for other tools.
    pub modes: String,
}

/// Record token share for `name` (canonicalized) on a model row.
pub(super) fn add_model_agent(agents: &mut Vec<(String, u64)>, name: &str, tokens: u64) {
    let canon = canonical_tool(name).name;
    if let Some((_, have)) = agents.iter_mut().find(|(a, _)| a == canon) {
        *have = have.saturating_add(tokens);
    } else {
        agents.push((canon.to_string(), tokens));
    }
}

/// Add input/output tokens to a day bucket and attribute positive counts to `agent`.
pub(super) fn add_day_agent(d: &mut DayBucket, agent: &str, input: u64, output: u64) {
    d.input = d.input.saturating_add(input);
    d.output = d.output.saturating_add(output);
    if input == 0 && output == 0 {
        return;
    }
    let canon = canonical_tool(agent).name;
    if let Some((_, hi, ho)) = d.by_agent.iter_mut().find(|(a, _, _)| a == canon) {
        *hi = hi.saturating_add(input);
        *ho = ho.saturating_add(output);
    } else {
        d.by_agent.push((canon.to_string(), input, output));
    }
}

/// Merge model rows into `dst` by `(provider, model)`.
pub(super) fn merge_models(dst: &mut Vec<ModelRow>, src: impl IntoIterator<Item = ModelRow>) {
    for m in src {
        if let Some(ex) = dst
            .iter_mut()
            .find(|x| x.provider == m.provider && x.model == m.model)
        {
            ex.steps = ex.steps.saturating_add(m.steps);
            ex.tokens.add_assign(&m.tokens);
            ex.cost += m.cost;
            for (agent, share) in m.agents {
                add_model_agent(&mut ex.agents, &agent, share);
            }
        } else {
            dst.push(m);
        }
    }
}

/// Merge day buckets into `dst` by `day`.
pub(super) fn merge_days(dst: &mut Vec<DayBucket>, src: impl IntoIterator<Item = DayBucket>) {
    for d in src {
        if let Some(ex) = dst.iter_mut().find(|x| x.day == d.day) {
            ex.input = ex.input.saturating_add(d.input);
            ex.output = ex.output.saturating_add(d.output);
            ex.tasks = ex.tasks.saturating_add(d.tasks);
            ex.busy_secs = ex.busy_secs.saturating_add(d.busy_secs);
            for (agent, inp, out) in d.by_agent {
                let canon = canonical_tool(&agent).name;
                if let Some((_, hi, ho)) = ex.by_agent.iter_mut().find(|(a, _, _)| a == canon) {
                    *hi = hi.saturating_add(inp);
                    *ho = ho.saturating_add(out);
                } else {
                    ex.by_agent.push((canon.to_string(), inp, out));
                }
            }
        } else {
            dst.push(d);
        }
    }
}

/// Record that `agent`'s token loader succeeded for this scan (even if it found zero rows in range).
pub(super) fn mark_token_loader_ok(snaps: &mut [StatsSnapshot], agent: &str) {
    let canon = canonical_tool(agent).name;
    for snap in snaps {
        if !snap.known_token_agents.iter().any(|k| k == canon) {
            snap.known_token_agents.push(canon.to_string());
        }
    }
}

/// Replace `tokens: None` with zero tokens for agents whose token loader succeeded.
pub(super) fn fill_known_zero_tokens(snap: &mut StatsSnapshot) {
    for a in &mut snap.agents {
        if a.tokens.is_none()
            && snap
                .known_token_agents
                .iter()
                .any(|k| canonical_tool(k).name == canonical_tool(&a.name).name)
        {
            a.tokens = Some(Tokens::default());
        }
    }
}

/// Increment the heatmap cell for `time_ms` in `tz`.
pub(super) fn bump_activity(activity: &mut [[u32; 24]; 7], tz: &jiff::tz::TimeZone, time_ms: i64) {
    if time_ms <= 0 {
        return;
    }
    let Ok(ts) = jiff::Timestamp::from_millisecond(time_ms) else {
        return;
    };
    let z = ts.to_zoned_datetime(tz.clone());
    let wd = z.weekday().to_monday_zero_offset() as usize;
    let hour = z.hour() as usize;
    if let Some(row) = activity.get_mut(wd) {
        if let Some(h) = row.get_mut(hour) {
            *h = h.saturating_add(1);
        }
    }
}

/// Stat-only `(file_size_bytes, mtime_unix_nanos)`.
pub(super) fn file_stat(path: &std::path::Path) -> Option<(u64, u128)> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((meta.len(), mtime))
}

/// SQLite literal `-wal` sibling path (`foo.db` -> `foo.db-wal`).
pub(super) fn wal_path(db: &std::path::Path) -> std::path::PathBuf {
    let mut s = db.as_os_str().to_owned();
    s.push("-wal");
    std::path::PathBuf::from(s)
}

/// Fast byte-slice substring check used before JSON parsing.
pub(super) fn bytes_contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Busy seconds the AGENTS table is showing, every tool included.
pub(crate) fn summed_busy_secs(agents: &[AgentRow]) -> u64 {
    agents.iter().fold(0, |n, a| n.saturating_add(a.busy_secs))
}

fn agent_has_known_tokens(snap: &StatsSnapshot, agent: &AgentRow) -> bool {
    agent.tokens.is_some()
        || snap
            .known_token_agents
            .iter()
            .any(|k| canonical_tool(k).name == canonical_tool(&agent.name).name)
}

/// True when the current view (filtered or unfiltered) has token data from at least one loader.
pub(crate) fn tokens_known(snap: &StatsSnapshot) -> bool {
    if let Some(f) = &snap.filter {
        let want = canonical_tool(&f.name).name;
        return snap
            .agents
            .iter()
            .any(|a| canonical_tool(&a.name).name == want && agent_has_known_tokens(snap, a));
    }
    snap.agents.is_empty()
        || snap.agents.iter().any(|a| agent_has_known_tokens(snap, a))
        || snap.tokens.total() > 0
}

/// Agents present in the range that have no local token data.
pub(crate) fn agents_without_tokens(snap: &StatsSnapshot) -> Vec<String> {
    if snap.filter.is_some() {
        return Vec::new();
    }
    snap.agents
        .iter()
        .filter(|a| {
            !agent_has_known_tokens(snap, a)
                && (a.tasks > 0 || a.busy_secs > 0 || a.waiting_secs > 0)
        })
        .map(|a| a.name.clone())
        .collect()
}

/// Short muted note naming agents excluded from token totals, if any.
pub(crate) fn excluded_tokens_note(snap: &StatsSnapshot, lang: crate::i18n::Language) -> Option<String> {
    let missing = agents_without_tokens(snap);
    if missing.is_empty() {
        return None;
    }
    Some(crate::i18n::fill(
        lang,
        crate::i18n::Key::StatsExcludesTokens,
        "{agents}",
        &missing.join(", "),
    ))
}

#[cfg(test)]
mod honesty_tests {
    use super::*;
    use crate::i18n::Language;

    fn agent(name: &str, tasks: u64, tokens: Option<Tokens>) -> AgentRow {
        AgentRow {
            source: Source::Ankar,
            name: name.into(),
            busy_secs: 0,
            waiting_secs: 0,
            tasks,
            tokens,
            modes: String::new(),
        }
    }

    #[test]
    fn unknown_and_known_agent_token_state_and_notes() {
        let snap = StatsSnapshot {
            agents: vec![
                agent("Copilot", 4, Some(Tokens { input: 10, output: 5, ..Tokens::default() })),
                agent("cursor-agent", 2, None),
            ],
            tokens: Tokens { input: 10, output: 5, ..Tokens::default() },
            ..StatsSnapshot::default()
        };
        assert!(tokens_known(&snap));
        assert_eq!(
            excluded_tokens_note(&snap, Language::En).as_deref(),
            Some("Excludes cursor-agent: tokens not available")
        );
        assert_eq!(
            excluded_tokens_note(&snap, Language::Es).as_deref(),
            Some("Sin cursor-agent: tokens no disponibles")
        );

        let mut filtered_unknown = snap.clone();
        filtered_unknown.filter = Some(AgentFilter {
            source: Source::CursorAgent,
            name: "cursor-agent".into(),
        });
        assert!(!tokens_known(&filtered_unknown));
        assert_eq!(excluded_tokens_note(&filtered_unknown, Language::En), None);

        let mut filtered_known = snap;
        filtered_known.filter = Some(AgentFilter {
            source: Source::Copilot,
            name: "Copilot".into(),
        });
        assert!(tokens_known(&filtered_known));
    }

    #[test]
    fn merge_models_keeps_agent_shares_and_totals() {
        let mut dst = vec![ModelRow {
            provider: "anthropic".into(),
            model: "claude-sonnet-4-6".into(),
            steps: 2,
            tokens: Tokens { input: 100, output: 20, ..Tokens::default() },
            cost: 1.0,
            agents: vec![("Junie".into(), 120)],
        }];
        merge_models(
            &mut dst,
            vec![ModelRow {
                provider: "anthropic".into(),
                model: "claude-sonnet-4-6".into(),
                steps: 3,
                tokens: Tokens { input: 200, output: 50, ..Tokens::default() },
                cost: 2.5,
                agents: vec![("Claude".into(), 250)],
            }],
        );
        assert_eq!(dst.len(), 1);
        assert_eq!(dst[0].steps, 5);
        assert_eq!(dst[0].tokens.total(), 370);
        assert_eq!(dst[0].cost, 3.5);
        assert_eq!(
            dst[0].agents,
            vec![("Junie".into(), 120), ("Claude".into(), 250)]
        );
    }

    #[test]
    fn merge_days_combines_per_agent_shares_and_totals() {
        let mut dst = vec![DayBucket {
            day: "2026-12-24".into(),
            input: 10,
            output: 5,
            tasks: 1,
            busy_secs: 30,
            by_agent: vec![("Antigravity".into(), 10, 5)],
        }];
        merge_days(
            &mut dst,
            vec![DayBucket {
                day: "2026-12-24".into(),
                input: 20,
                output: 10,
                tasks: 2,
                busy_secs: 60,
                by_agent: vec![
                    ("Antigravity".into(), 5, 2),
                    ("Copilot".into(), 15, 8),
                ],
            }],
        );
        assert_eq!(dst.len(), 1);
        assert_eq!((dst[0].input, dst[0].output, dst[0].tasks, dst[0].busy_secs), (30, 15, 3, 90));
        assert_eq!(
            dst[0].by_agent,
            vec![("Antigravity".into(), 15, 7), ("Copilot".into(), 15, 8)]
        );
    }

    #[test]
    fn known_loader_with_zero_in_range_is_not_excluded() {
        let mut snap = StatsSnapshot {
            agents: vec![
                agent("OpenCode", 1, None),
                agent("cursor-agent", 2, None),
            ],
            known_token_agents: vec!["OpenCode".into()],
            ..StatsSnapshot::default()
        };
        assert_eq!(
            excluded_tokens_note(&snap, Language::En).as_deref(),
            Some("Excludes cursor-agent: tokens not available")
        );
        fill_known_zero_tokens(&mut snap);
        assert!(snap.agents[0].tokens.is_some());
        assert!(snap.agents[1].tokens.is_none());

        // When every present agent has tokens (or a healthy loader), no note appears.
        let clean = StatsSnapshot {
            agents: vec![agent("OpenCode", 1, None)],
            known_token_agents: vec!["OpenCode".into()],
            ..StatsSnapshot::default()
        };
        assert!(tokens_known(&clean));
        assert_eq!(excluded_tokens_note(&clean, Language::En), None);

        // Failed loader (not in known_token_agents) stays excluded.
        let failed = StatsSnapshot {
            agents: vec![agent("OpenCode", 1, None)],
            ..StatsSnapshot::default()
        };
        assert_eq!(
            excluded_tokens_note(&failed, Language::En).as_deref(),
            Some("Excludes OpenCode: tokens not available")
        );
    }
}

struct Tool {
    id: &'static str,
    name: &'static str,
    /// Exact keys only (not substrings): OpenCode's internal modes.
    aliases: &'static [&'static str],
}

/// Longest id first so a command line matches `cursor-agent` ahead of any shorter id inside it.
const TOOLS: &[Tool] = &[
    Tool { id: "cursor-agent", name: "cursor-agent", aliases: &[] },
    Tool { id: "antigravity", name: "Antigravity", aliases: &[] },
    Tool { id: "opencode", name: "OpenCode", aliases: &["build", "general", "plan", "explore"] },
    Tool { id: "copilot", name: "Copilot", aliases: &[] },
    Tool { id: "claude", name: "Claude", aliases: &[] },
    Tool { id: "codex", name: "Codex", aliases: &[] },
    Tool { id: "junie", name: "Junie", aliases: &[] },
    Tool { id: "grok", name: "Grok", aliases: &[] },
];

/// Display name and stable id for a raw stats key, tab command, or agent column.
fn canonical_tool(raw: &str) -> Tool {
    let key = raw.trim().to_ascii_lowercase();
    if let Some(t) = TOOLS.iter().find(|t| t.id == key || t.aliases.iter().any(|a| *a == key)) {
        return Tool { id: t.id, name: t.name, aliases: t.aliases };
    }
    if key.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "agy") {
        return canonical_tool("antigravity");
    }
    if let Some(t) = TOOLS.iter().find(|t| key.contains(t.id)) {
        return Tool { id: t.id, name: t.name, aliases: t.aliases };
    }
    Tool { id: "shell", name: "Shell", aliases: &[] }
}

/// Record an OpenCode mode on `modes` (comma-separated, first-seen order).
fn remember_mode(modes: &mut String, raw: &str) {
    let key = raw.trim().to_ascii_lowercase();
    let Some(mode) = TOOLS
        .iter()
        .find(|t| t.id == "opencode")
        .and_then(|t| t.aliases.iter().copied().find(|a| *a == key))
    else {
        return;
    };
    if modes.split(", ").any(|m| m == mode) {
        return;
    }
    if !modes.is_empty() {
        modes.push_str(", ");
    }
    modes.push_str(mode);
}

#[derive(Clone, Debug, Default)]
pub struct DayBucket {
    /// Local calendar day `YYYY-MM-DD`.
    pub day: String,
    pub input: u64,
    pub output: u64,
    pub tasks: u64,
    pub busy_secs: u64,
    /// Per-agent `(canonical_name, input, output)`.
    pub by_agent: Vec<(String, u64, u64)>,
}

#[derive(Clone, Debug)]
pub struct StatsSnapshot {
    pub range: StatsRange,
    pub tokens: Tokens,
    pub cost: f64,
    pub sessions: u64,
    pub subagents: u64,
    pub prompts: u64,
    pub steps: u64,
    /// Hours summed from every AGENTS row.
    pub agent_hours: f64,
    pub opencode_hours: f64,
    pub cursor_hours: f64,
    pub ankar_busy_secs: u64,
    pub ankar_waiting_secs: u64,
    pub ankar_starts: u64,
    /// Activity heatmap: `[weekday Mon=0 .. Sun=6][hour 0..23]`.
    pub activity: [[u32; 24]; 7],
    pub models: Vec<ModelRow>,
    pub agents: Vec<AgentRow>,
    pub days: Vec<DayBucket>,
    /// Percent deltas vs previous equal-length window (None if unavailable).
    pub delta_input_pct: Option<f64>,
    pub delta_output_pct: Option<f64>,
    pub delta_tasks_pct: Option<f64>,
    pub delta_hours_pct: Option<f64>,
    pub warnings: Vec<String>,
    pub computed_at: SystemTime,
    pub range_label: String,
    /// Agent every number except the AGENTS table was limited to.
    pub filter: Option<AgentFilter>,
    /// Canonical names of agents whose token loader ran cleanly in this scan.
    pub known_token_agents: Vec<String>,
}

impl Default for StatsSnapshot {
    fn default() -> Self {
        Self {
            range: StatsRange::Days30,
            tokens: Tokens::default(),
            cost: 0.0,
            sessions: 0,
            subagents: 0,
            prompts: 0,
            steps: 0,
            agent_hours: 0.0,
            opencode_hours: 0.0,
            cursor_hours: 0.0,
            ankar_busy_secs: 0,
            ankar_waiting_secs: 0,
            ankar_starts: 0,
            activity: [[0; 24]; 7],
            models: Vec::new(),
            agents: Vec::new(),
            days: Vec::new(),
            delta_input_pct: None,
            delta_output_pct: None,
            delta_tasks_pct: None,
            delta_hours_pct: None,
            warnings: Vec::new(),
            computed_at: SystemTime::UNIX_EPOCH,
            range_label: String::new(),
            filter: None,
            known_token_agents: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AnkarHourCell {
    #[serde(default)]
    pub busy: u64,
    #[serde(default)]
    pub waiting: u64,
    #[serde(default)]
    pub starts: u64,
}

/// Local calendar day `YYYY-MM-DD` for `time_ms` in `tz` (falls back to epoch day).
pub fn local_calendar_day(tz: &jiff::tz::TimeZone, time_ms: i64) -> String {
    let Ok(ts) = jiff::Timestamp::from_millisecond(time_ms) else {
        return "1970-01-01".into();
    };
    ts.to_zoned_datetime(tz.clone()).strftime("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod day_bucket_tests {
    use super::local_calendar_day;
    use crate::stats::loader::{local_midnight_ms, range_bounds, StatsRange};

    fn event_on_local_day(event_ms: i64, now_ms: i64, tz: &jiff::tz::TimeZone) -> bool {
        local_calendar_day(tz, event_ms) == local_calendar_day(tz, now_ms)
    }

    #[test]
    fn local_midnight_splits_today_from_yesterday() {
        let tz = jiff::tz::TimeZone::get("America/Chicago").expect("tz");
        let day = jiff::civil::date(2026, 3, 15);
        let yesterday_2359 = day
            .checked_sub(jiff::Span::new().days(1))
            .unwrap()
            .at(23, 59, 0, 0)
            .to_zoned_datetime(tz.clone())
            .unwrap()
            .timestamp()
            .as_millisecond();
        let today_0001 = day
            .at(0, 1, 0, 0)
            .to_zoned_datetime(tz.clone())
            .unwrap()
            .timestamp()
            .as_millisecond();
        let noon = day
            .at(12, 0, 0, 0)
            .to_zoned_datetime(tz.clone())
            .unwrap()
            .timestamp()
            .as_millisecond();
        assert_eq!(local_calendar_day(&tz, today_0001), "2026-03-15");
        assert_eq!(local_calendar_day(&tz, yesterday_2359), "2026-03-14");
        assert!(
            !event_on_local_day(yesterday_2359, noon, &tz),
            "23:59 yesterday must not count as today"
        );
        assert!(
            event_on_local_day(today_0001, noon, &tz),
            "00:01 today must count as today"
        );
    }

    #[test]
    fn today_range_only_counts_since_local_midnight() {
        let tz = jiff::tz::TimeZone::get("America/Chicago").expect("tz");
        let day = jiff::civil::date(2026, 3, 15);
        let noon = day
            .at(12, 0, 0, 0)
            .to_zoned_datetime(tz.clone())
            .unwrap();
        let yesterday_2359 = day
            .checked_sub(jiff::Span::new().days(1))
            .unwrap()
            .at(23, 59, 0, 0)
            .to_zoned_datetime(tz.clone())
            .unwrap()
            .timestamp()
            .as_millisecond();
        let today_0001 = day
            .at(0, 1, 0, 0)
            .to_zoned_datetime(tz.clone())
            .unwrap()
            .timestamp()
            .as_millisecond();
        let (since, prev_since, prev_until) = range_bounds(StatsRange::Today, &noon);
        assert_eq!(since, local_midnight_ms(&noon));
        assert_eq!(prev_until, since);
        assert!(prev_since < since);
        assert!(
            yesterday_2359 < since,
            "yesterday 23:59 is before Today since"
        );
        assert!(
            today_0001 >= since,
            "00:01 today is inside the Today range"
        );
        assert_eq!(
            StatsRange::all()[0],
            StatsRange::Today,
            "Today is the first range option"
        );
    }
}
