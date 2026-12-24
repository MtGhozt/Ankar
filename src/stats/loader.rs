//! Background loader + 60s cache keyed by range and OpenCode mtimes.

use super::ankar::AnkarStatsStore;
use crate::i18n::{t, Key, Language};
use super::format::pct_change;
use super::{antigravity, claude, copilot, cursor_agent, junie, opencode, AgentFilter, StatsSnapshot};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatsRange {
    Today,
    Days7,
    Days30,
    Days90,
    All,
}

impl StatsRange {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Today => match lang {
                Language::En => "Today",
                Language::Es => "Hoy",
            },
            Self::Days7 => t(lang, Key::Days7),
            Self::Days30 => t(lang, Key::Days30),
            Self::Days90 => t(lang, Key::Days90),
            Self::All => t(lang, Key::All),
        }
    }

    /// Calendar days in the chart axis; `None` = all time. Today is one local day.
    pub fn days(self) -> Option<i64> {
        match self {
            Self::Today => Some(1),
            Self::Days7 => Some(7),
            Self::Days30 => Some(30),
            Self::Days90 => Some(90),
            Self::All => None,
        }
    }

    pub fn all() -> [StatsRange; 5] {
        [Self::Today, Self::Days7, Self::Days30, Self::Days90, Self::All]
    }
}

/// Start of the local calendar day for `now`, in epoch ms.
pub fn local_midnight_ms(now: &jiff::ZonedDateTime) -> i64 {
    now.date()
        .at(0, 0, 0, 0)
        .to_zoned_datetime(now.time_zone().clone())
        .map(|z| z.timestamp().as_millisecond())
        .unwrap_or(0)
}

/// `(since, prev_since, prev_until)` for a range ending at `now`.
pub fn range_bounds(range: StatsRange, now: &jiff::ZonedDateTime) -> (i64, i64, i64) {
    match range {
        StatsRange::Today => {
            let since = local_midnight_ms(now);
            let prev_until = since;
            let prev_since = now
                .checked_sub(jiff::Span::new().days(1))
                .map(|z| local_midnight_ms(&z))
                .unwrap_or(0);
            (since, prev_since, prev_until)
        }
        StatsRange::All => (0, 0, 0),
        other => {
            let d = other.days().unwrap_or(0);
            let since = now
                .checked_sub(jiff::Span::new().days(d))
                .map(|z| z.timestamp().as_millisecond())
                .unwrap_or(0);
            let prev_until = since;
            let prev_since = now
                .checked_sub(jiff::Span::new().days(d * 2))
                .map(|z| z.timestamp().as_millisecond())
                .unwrap_or(0);
            (since, prev_since, prev_until)
        }
    }
}

/// What a snapshot answers: the range and the page-wide agent filter.
type Req = (StatsRange, Option<AgentFilter>);

struct CacheEntry {
    req: Req,
    snap: StatsSnapshot,
    loaded_at: Instant,
    sources_stamp: u64,
}

#[derive(Default)]
pub(crate) struct SourceRoots {
    pub opencode_db: Option<std::path::PathBuf>,
    pub antigravity_dirs: Vec<std::path::PathBuf>,
    pub copilot_root: Option<std::path::PathBuf>,
    pub claude_root: Option<std::path::PathBuf>,
    pub junie_root: Option<std::path::PathBuf>,
    pub cursor_root: Option<std::path::PathBuf>,
}

impl SourceRoots {
    fn live() -> Self {
        Self {
            opencode_db: opencode::db_path(),
            antigravity_dirs: antigravity::conversation_dirs(),
            copilot_root: copilot::sessions_root(),
            claude_root: claude::projects_root(),
            junie_root: dirs::home_dir().map(|h| h.join(".junie").join("sessions")),
            cursor_root: cursor_agent::chats_root(),
        }
    }
}

fn hash_file_stat(hasher: &mut std::collections::hash_map::DefaultHasher, path: &std::path::Path) {
    use std::hash::Hash;
    path.hash(hasher);
    super::file_stat(path).hash(hasher);
}

/// Cheap stat-only fingerprint across all local stats sources (never opens file contents).
pub(crate) fn compute_sources_stamp(roots: &SourceRoots, ankar_rev: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ankar_rev.hash(&mut h);
    if let Some(db) = &roots.opencode_db {
        hash_file_stat(&mut h, db);
        hash_file_stat(&mut h, &super::wal_path(db));
    }
    for dir in &roots.antigravity_dirs {
        if let Ok(entries) = std::fs::read_dir(dir) {
            let mut dbs: Vec<std::path::PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("db"))
                })
                .collect();
            dbs.sort();
            for db in dbs {
                hash_file_stat(&mut h, &db);
                hash_file_stat(&mut h, &super::wal_path(&db));
            }
        }
    }
    if let Some(root) = &roots.copilot_root {
        if let Ok(entries) = std::fs::read_dir(root) {
            let mut files: Vec<std::path::PathBuf> = entries
                .flatten()
                .map(|e| e.path().join("events.jsonl"))
                .filter(|p| p.is_file())
                .collect();
            files.sort();
            for f in files {
                hash_file_stat(&mut h, &f);
            }
        }
    }
    if let Some(root) = &roots.claude_root {
        if let Ok(projs) = std::fs::read_dir(root) {
            let mut files = Vec::new();
            for proj in projs.flatten() {
                if let Ok(entries) = std::fs::read_dir(proj.path()) {
                    for e in entries.flatten() {
                        let p = e.path();
                        if p.extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("jsonl"))
                        {
                            files.push(p);
                        }
                    }
                }
            }
            files.sort();
            for f in files {
                hash_file_stat(&mut h, &f);
            }
        }
    }
    if let Some(root) = &roots.junie_root {
        if let Ok(entries) = std::fs::read_dir(root) {
            let mut files: Vec<std::path::PathBuf> = entries
                .flatten()
                .take(500)
                .map(|e| e.path().join("summary.json"))
                .filter(|p| p.is_file())
                .collect();
            files.sort();
            for f in files {
                hash_file_stat(&mut h, &f);
            }
        }
    }
    if let Some(root) = &roots.cursor_root {
        if let Ok(l1) = std::fs::read_dir(root) {
            let mut count = 0usize;
            for e1 in l1.flatten() {
                if count >= 5000 {
                    break;
                }
                if let Ok(l2) = std::fs::read_dir(e1.path()) {
                    for e2 in l2.flatten() {
                        if count >= 5000 {
                            break;
                        }
                        let meta = e2.path().join("meta.json");
                        if meta.is_file() {
                            hash_file_stat(&mut h, &meta);
                            count += 1;
                        }
                    }
                }
            }
        }
    }
    h.finish()
}

/// Request scheduling: one worker at a time, newest request wins.
#[derive(Default)]
struct Sched {
    generation: u64,
    inflight: bool,
    pending: Option<Req>,
}

impl Sched {
    /// Some(generation) = launch now; None = queued behind the running load.
    fn submit(&mut self, req: Req) -> Option<u64> {
        if self.inflight {
            self.pending = Some(req);
            return None;
        }
        self.inflight = true;
        self.generation += 1;
        Some(self.generation)
    }

    /// A result arrived: (keep it?, next load to launch).
    fn finish(&mut self, generation: u64) -> (bool, Option<(u64, Req)>) {
        if generation != self.generation {
            return (false, None);
        }
        match self.pending.take() {
            Some(r) => {
                self.generation += 1;
                (false, Some((self.generation, r)))
            }
            None => {
                self.inflight = false;
                (true, None)
            }
        }
    }

    fn abort(&mut self) {
        self.inflight = false;
        self.pending = None;
    }
}

pub struct StatsLoader {
    tx: Option<mpsc::Sender<(u64, StatsSnapshot)>>,
    rx: Receiver<(u64, StatsSnapshot)>,
    sched: Sched,
    /// Warning snapshot when the worker thread could not start.
    failed: Option<StatsSnapshot>,
    cache: Option<CacheEntry>,
    /// Shared read of Ankar store for the worker (cloned snapshot of hours).
    ankar: Arc<Mutex<AnkarStatsStore>>,
}

impl StatsLoader {
    pub fn new(ankar: Arc<Mutex<AnkarStatsStore>>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx: Some(tx),
            rx,
            sched: Sched::default(),
            failed: None,
            cache: None,
            ankar,
        }
    }

    pub fn request(&mut self, range: StatsRange, filter: Option<AgentFilter>, force: bool) {
        let req = (range, filter);
        if !self.sched.inflight && !force {
            if let Some(c) = &self.cache {
                if c.req == req && c.loaded_at.elapsed() < Duration::from_secs(60) {
                    let rev = self.ankar.lock().map(|s| s.revision()).unwrap_or(0);
                    let stamp = compute_sources_stamp(&SourceRoots::live(), rev);
                    if stamp == c.sources_stamp {
                        return;
                    }
                }
            }
        }
        if let Some(generation) = self.sched.submit(req.clone()) {
            self.spawn(generation, req);
        }
    }

    fn spawn(&mut self, generation: u64, (range, filter): Req) {
        let Some(tx) = self.tx.clone() else {
            self.sched.abort();
            return;
        };
        let ankar = self.ankar.clone();
        let thread_filter = filter.clone();
        let spawned = thread::Builder::new()
            .name("ankar-stats".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    compute(range, thread_filter.as_ref(), &ankar)
                }));
                let snap = match result {
                    Ok(s) => s,
                    Err(_) => warning_snapshot(
                        range,
                        thread_filter,
                        "Stats loader panicked; showing empty snapshot",
                    ),
                };
                let _ = tx.send((generation, snap));
            });
        if spawned.is_err() {
            self.sched.abort();
            self.failed = Some(warning_snapshot(
                range,
                filter,
                "Stats loader could not start its thread",
            ));
        }
    }

    pub fn poll(&mut self) -> Option<StatsSnapshot> {
        if let Some(w) = self.failed.take() {
            return Some(w);
        }
        match self.rx.try_recv() {
            Ok((generation, snap)) => {
                let (keep, next) = self.sched.finish(generation);
                if let Some((g, r)) = next {
                    self.spawn(g, r);
                }
                if !keep {
                    return self.failed.take();
                }
                let rev = self.ankar.lock().map(|s| s.revision()).unwrap_or(0);
                let stamp = compute_sources_stamp(&SourceRoots::live(), rev);
                self.cache = Some(CacheEntry {
                    req: (snap.range, snap.filter.clone()),
                    snap: snap.clone(),
                    loaded_at: Instant::now(),
                    sources_stamp: stamp,
                });
                Some(snap)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.sched.abort();
                // Recreate channel.
                let (tx, rx) = mpsc::channel();
                self.tx = Some(tx);
                self.rx = rx;
                None
            }
        }
    }

    pub fn is_loading(&self) -> bool {
        self.sched.inflight
    }

    pub fn clear_cache(&mut self) {
        self.cache = None;
    }

    pub fn cached(&self) -> Option<&StatsSnapshot> {
        self.cache.as_ref().map(|c| &c.snap)
    }
}

fn warning_snapshot(range: StatsRange, filter: Option<AgentFilter>, msg: &str) -> StatsSnapshot {
    StatsSnapshot {
        range,
        filter,
        warnings: vec![msg.into()],
        computed_at: SystemTime::now(),
        ..StatsSnapshot::default()
    }
}

fn compute(
    range: StatsRange,
    filter: Option<&AgentFilter>,
    ankar: &Arc<Mutex<AnkarStatsStore>>,
) -> StatsSnapshot {
    let mut snap = StatsSnapshot {
        range,
        filter: filter.cloned(),
        computed_at: SystemTime::now(),
        ..StatsSnapshot::default()
    };

    let now = jiff::ZonedDateTime::now();
    let until_ms = now.timestamp().as_millisecond();
    let (since_ms, prev_since, prev_until) = range_bounds(range, &now);

    snap.range_label = range_label(range, since_ms, until_ms);

    // One scan from prev_since to until fills both windows; rows before `since_ms` go to `prev`.
    let with_prev = range != StatsRange::All && prev_until > prev_since;
    let scan_since = if with_prev { prev_since } else { since_ms };
    let mut windows = [snap, StatsSnapshot::default()];
    let n = if with_prev { 2 } else { 1 };
    let tz = jiff::tz::TimeZone::system();
    // Clone Ankar hours before reading Junie summaries so the UI lock is not held during disk IO.
    let hours = ankar.lock().ok().map(|store| store.hours_clone());
    opencode::load_into(&mut windows[..n], &tz, since_ms, scan_since, until_ms, filter);
    antigravity::load_into(&mut windows[..n], &tz, since_ms, scan_since, until_ms, filter);
    copilot::load_into(&mut windows[..n], &tz, since_ms, scan_since, until_ms, filter);
    claude::load_into(&mut windows[..n], &tz, since_ms, scan_since, until_ms, filter);
    cursor_agent::load_into(&mut windows[..n], &tz, since_ms, scan_since, until_ms, filter);
    junie::load_into(
        &mut windows[..n],
        &tz,
        since_ms,
        scan_since,
        until_ms,
        prev_since,
        hours.as_ref(),
        filter,
    );
    let [mut snap, mut prev] = windows;
    if let Some(hours) = &hours {
        let (busy, waiting, starts, agents, days, activity) =
            AnkarStatsStore::snapshot_hours(hours, &tz, since_ms, until_ms, filter);
        snap.ankar_busy_secs = busy;
        snap.ankar_waiting_secs = waiting;
        snap.ankar_starts = starts;
        for a in agents {
            snap.agents.push(a);
        }
        for d in days {
            if let Some(ex) = snap.days.iter_mut().find(|x| x.day == d.day) {
                ex.busy_secs = ex.busy_secs.saturating_add(d.busy_secs);
                ex.tasks = ex.tasks.saturating_add(d.tasks);
            } else {
                snap.days.push(d);
            }
        }
        for wd in 0..7 {
            for h in 0..24 {
                snap.activity[wd][h] = snap.activity[wd][h].saturating_add(activity[wd][h]);
            }
        }
    }

    // Tasks = OpenCode sessions + cursor chats + Ankar starts (sessions already includes both).
    // OpenCode sessions counted in snap.sessions; Ankar starts added for card.
    let tasks_total = snap.sessions.saturating_add(snap.ankar_starts);

    // One row per tool after OpenCode, cursor-agent, Junie, and Ankar have each appended theirs.
    snap.agents = super::fold_agent_rows(std::mem::take(&mut snap.agents));
    super::fill_known_zero_tokens(&mut snap);
    snap.agent_hours = super::summed_busy_secs(&snap.agents) as f64 / 3600.0;

    // Sort days, models & agents.
    snap.days.sort_by(|a, b| a.day.cmp(&b.day));
    snap.models.sort_by_key(|m| std::cmp::Reverse(m.tokens.total()));
    snap.agents.sort_by(|a, b| {
        let at = a.tokens.as_ref().map(|t| t.total()).unwrap_or(0);
        let bt = b.tokens.as_ref().map(|t| t.total()).unwrap_or(0);
        bt.cmp(&at)
            .then(b.busy_secs.cmp(&a.busy_secs))
            .then(b.tasks.cmp(&a.tasks))
    });

    // Previous window deltas (skip for All).
    if with_prev {
        if let Some(hours) = &hours {
            let (busy, _, starts, agents, _, _) =
                AnkarStatsStore::snapshot_hours(hours, &tz, prev_since, prev_until, filter);
            prev.ankar_busy_secs = busy;
            prev.ankar_starts = starts;
            prev.agents.extend(agents);
        }
        prev.agents = super::fold_agent_rows(std::mem::take(&mut prev.agents));
        super::fill_known_zero_tokens(&mut prev);
        let prev_tasks = prev.sessions.saturating_add(prev.ankar_starts);
        snap.delta_input_pct = pct_change(snap.tokens.input, prev.tokens.input);
        snap.delta_output_pct = pct_change(snap.tokens.output, prev.tokens.output);
        snap.delta_tasks_pct = pct_change(tasks_total, prev_tasks);
        snap.delta_hours_pct = pct_change(
            super::summed_busy_secs(&snap.agents),
            super::summed_busy_secs(&prev.agents),
        );
    }

    snap
}

fn range_label(range: StatsRange, since_ms: i64, _until_ms: i64) -> String {
    if range == StatsRange::All {
        return "all time".into();
    }
    if range == StatsRange::Today {
        return "today".into();
    }
    let Ok(ts) = jiff::Timestamp::from_millisecond(since_ms) else {
        return range.label(Language::En).into();
    };
    let z = ts.to_zoned_datetime(jiff::tz::TimeZone::system());
    let start = z.strftime("%b %d").to_string();
    format!("{start} — today")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_change_while_loading_is_queued_and_stale_dropped() {
        let mut s = Sched::default();
        let g1 = s.submit((StatsRange::Days30, None)).unwrap();
        assert!(s.submit((StatsRange::Days7, None)).is_none());
        assert!(s.submit((StatsRange::Days90, None)).is_none());
        let (keep, next) = s.finish(g1);
        assert!(!keep);
        let (g2, r) = next.unwrap();
        assert_eq!(r, (StatsRange::Days90, None));
        assert!(s.inflight);
        assert_eq!(s.finish(g1), (false, None));
        assert_eq!(s.finish(g2), (true, None));
        assert!(!s.inflight);
    }

    #[test]
    fn abort_clears_inflight_and_pending() {
        let mut s = Sched::default();
        s.submit((StatsRange::All, None));
        s.submit((StatsRange::Days7, None));
        s.abort();
        assert!(!s.inflight && s.pending.is_none());
        assert!(s.submit((StatsRange::All, None)).is_some());
    }

    #[test]
    fn a_filter_change_is_a_new_request_even_in_the_same_range() {
        let mut s = Sched::default();
        let f = AgentFilter { source: super::super::Source::Ankar, name: "claude".into() };
        let g1 = s.submit((StatsRange::Days30, None)).unwrap();
        assert!(s.submit((StatsRange::Days30, Some(f.clone()))).is_none());
        let (keep, next) = s.finish(g1);
        assert!(!keep);
        assert_eq!(next.unwrap().1, (StatsRange::Days30, Some(f)));
    }

    #[test]
    fn sources_stamp_changes_when_a_source_file_grows_or_ankar_updates() {
        let dir = std::env::temp_dir().join(format!("ankar-stamp-test-{}", std::process::id()));
        let sess = dir.join("u1");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&sess).unwrap();
        let events = sess.join("events.jsonl");
        std::fs::write(&events, b"a\n").unwrap();

        let roots = SourceRoots {
            copilot_root: Some(dir.clone()),
            ..SourceRoots::default()
        };
        let s1 = compute_sources_stamp(&roots, 0);
        let s2 = compute_sources_stamp(&roots, 0);
        assert_eq!(s1, s2);
        assert_ne!(s1, compute_sources_stamp(&roots, 1));

        std::fs::write(&events, b"a\nb\n").unwrap();
        let s3 = compute_sources_stamp(&roots, 0);
        assert_ne!(s1, s3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[ignore]
    #[test]
    fn real_data_antigravity_and_copilot_totals() {
        let tz = jiff::tz::TimeZone::system();
        let t0 = Instant::now();
        let mut agy = [StatsSnapshot::default()];
        antigravity::load_into(&mut agy, &tz, 0, 0, i64::MAX, None);
        let agy_ms = t0.elapsed().as_millis();
        println!(
            "antigravity: calls={} input={} output={} reasoning={} out+reas={} cache_read={} cache_write={} elapsed_ms={}",
            agy[0].steps,
            agy[0].tokens.input,
            agy[0].tokens.output,
            agy[0].tokens.reasoning,
            agy[0].tokens.output.saturating_add(agy[0].tokens.reasoning),
            agy[0].tokens.cache_read,
            agy[0].tokens.cache_write,
            agy_ms,
        );

        let t1 = Instant::now();
        let mut cop = [StatsSnapshot::default()];
        copilot::load_into(&mut cop, &tz, 0, 0, i64::MAX, None);
        let cop_ms = t1.elapsed().as_millis();
        println!(
            "copilot: calls={} input={} output={} reasoning={} cache_read={} cache_write={} elapsed_ms={}",
            cop[0].steps,
            cop[0].tokens.input,
            cop[0].tokens.output,
            cop[0].tokens.reasoning,
            cop[0].tokens.cache_read,
            cop[0].tokens.cache_write,
            cop_ms,
        );
    }
}
