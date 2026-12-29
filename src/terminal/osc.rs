//! OpenCode reports its state with `ESC ] 7501 ; state=working:id=ses_..:app=opencode:title=<b64> ST`.
//! alacritty_terminal only logs unknown OSCs, so a thin `Pty` wrapper scans the raw bytes first.

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{ChildEvent, EventedPty, EventedReadWrite};
use polling::{Event, PollMode, Poller};
use std::collections::VecDeque;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Longer OSC payloads (OSC 52 clipboard, images) are skipped, not buffered.
const MAX_OSC: usize = 4096;

/// Hard cap on tracked OSC 133 command marks per terminal pane.
pub const MAX_COMMAND_MARKS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Osc133 {
    PromptStart,
    CommandStart,
    CommandExecuted,
    CommandFinished(Option<i32>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandMark {
    pub prompt_line: i64,
    pub input_line: Option<i64>,
    pub output_line: Option<i64>,
    pub output_col: Option<usize>,
    pub end_line: Option<i64>,
    pub end_col: Option<usize>,
    pub exit_code: Option<i32>,
    pub finished: bool,
}

/// Parses the payload after `133;`. Ignores extra `;k=v` parameters cleanly.
pub fn parse_osc133(payload: &str) -> Option<Osc133> {
    let mut parts = payload.split(';');
    match parts.next()? {
        "A" => Some(Osc133::PromptStart),
        "B" => Some(Osc133::CommandStart),
        "C" => Some(Osc133::CommandExecuted),
        "D" => {
            let code = parts.next().and_then(|s| s.parse::<i32>().ok());
            Some(Osc133::CommandFinished(code))
        }
        _ => None,
    }
}

/// Bounded per-pane store of OSC 133 command marks using monotonic grid line indices.
#[derive(Clone, Debug, Default)]
pub struct CommandMarks {
    marks: VecDeque<CommandMark>,
    clear_epoch: u64,
}

impl CommandMarks {
    pub fn record(&mut self, ev: Osc133, abs_line: i64, col: usize) {
        match ev {
            Osc133::PromptStart => {
                if self.marks.back().is_some_and(|m| {
                    !m.finished && m.output_line.is_none() && m.prompt_line == abs_line
                }) {
                    return;
                }
                self.push(CommandMark {
                    prompt_line: abs_line,
                    input_line: None,
                    output_line: None,
                    output_col: None,
                    end_line: None,
                    end_col: None,
                    exit_code: None,
                    finished: false,
                });
            }
            Osc133::CommandStart => {
                if let Some(m) = self
                    .marks
                    .back_mut()
                    .filter(|m| !m.finished && m.output_line.is_none())
                {
                    m.input_line = Some(abs_line);
                } else {
                    self.push(CommandMark {
                        prompt_line: abs_line,
                        input_line: Some(abs_line),
                        output_line: None,
                        output_col: None,
                        end_line: None,
                        end_col: None,
                        exit_code: None,
                        finished: false,
                    });
                }
            }
            Osc133::CommandExecuted => {
                if let Some(m) = self
                    .marks
                    .back_mut()
                    .filter(|m| !m.finished && m.output_line.is_none())
                {
                    m.output_line = Some(abs_line);
                    m.output_col = Some(col);
                } else {
                    self.push(CommandMark {
                        prompt_line: abs_line,
                        input_line: None,
                        output_line: Some(abs_line),
                        output_col: Some(col),
                        end_line: None,
                        end_col: None,
                        exit_code: None,
                        finished: false,
                    });
                }
            }
            Osc133::CommandFinished(code) => {
                if let Some(m) = self.marks.back_mut().filter(|m| !m.finished) {
                    m.end_line = Some(abs_line);
                    m.end_col = Some(col);
                    m.exit_code = code;
                    m.finished = true;
                }
            }
        }
    }

    fn push(&mut self, mark: CommandMark) {
        self.marks.push_back(mark);
        while self.marks.len() > MAX_COMMAND_MARKS {
            self.marks.pop_front();
        }
    }

    pub fn evict_before(&mut self, min_abs_line: i64) {
        while self
            .marks
            .front()
            .is_some_and(|m| m.prompt_line < min_abs_line)
        {
            self.marks.pop_front();
        }
    }

    pub fn sync_clear_epoch(&mut self, epoch: u64) {
        if epoch != self.clear_epoch {
            self.clear_epoch = epoch;
            self.marks.clear();
        }
    }

    pub fn marks(&self) -> &VecDeque<CommandMark> {
        &self.marks
    }

    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.marks.len()
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.marks.clear();
    }
}

/// Target `display_offset` to jump to the previous or next command mark, clamped cleanly to
/// the oldest/newest mark and `0..=history_size`.
pub fn target_command_jump(
    marks: &[CommandMark],
    viewport_top_abs: i64,
    total_scrolled: i64,
    history_size: usize,
    prev: bool,
) -> Option<usize> {
    if marks.is_empty() {
        return None;
    }
    let mark = if prev {
        marks
            .iter()
            .rev()
            .find(|m| m.prompt_line < viewport_top_abs)
            .or_else(|| marks.first())?
    } else {
        marks
            .iter()
            .find(|m| m.prompt_line > viewport_top_abs)
            .or_else(|| marks.last())?
    };
    Some((total_scrolled - mark.prompt_line).clamp(0, history_size as i64) as usize)
}

/// Stateful OSC 133 scanner paired with `Processor::advance` so each mark records the exact
/// cursor line where the sequence ended.
#[derive(Default)]
pub struct Osc133StreamScanner {
    mode: Osc133Mode,
    buf: Vec<u8>,
    overflow: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Osc133Mode {
    #[default]
    Ground,
    Esc,
    Osc,
    OscEsc,
}

impl Osc133StreamScanner {
    pub fn new() -> Self {
        Self::default()
    }

    fn feed_byte(&mut self, b: u8) -> Option<Osc133> {
        let mut finished = false;
        self.mode = match (self.mode, b) {
            (Osc133Mode::Ground | Osc133Mode::Esc | Osc133Mode::OscEsc, 0x1b) => Osc133Mode::Esc,
            (Osc133Mode::Esc, b']') | (Osc133Mode::OscEsc, b']') => {
                self.buf.clear();
                self.overflow = false;
                Osc133Mode::Osc
            }
            (Osc133Mode::OscEsc, b'\\') | (Osc133Mode::Osc, 0x07) => {
                finished = true;
                Osc133Mode::Ground
            }
            (Osc133Mode::Osc, 0x1b) => Osc133Mode::OscEsc,
            (Osc133Mode::Osc, 0x18 | 0x1a) => {
                self.buf.clear();
                self.overflow = false;
                Osc133Mode::Ground
            }
            (Osc133Mode::Osc, _) => {
                if self.buf.len() < MAX_OSC {
                    self.buf.push(b);
                } else {
                    self.overflow = true;
                }
                Osc133Mode::Osc
            }
            _ => Osc133Mode::Ground,
        };
        if finished && !self.overflow {
            let rest = self.buf.strip_prefix(b"133;")?;
            let payload = std::str::from_utf8(rest).ok()?;
            return parse_osc133(payload);
        }
        None
    }
}

/// Advances the terminal parser while recording OSC 133 marks at exact grid coordinates.
pub fn advance_term_with_osc133<T: alacritty_terminal::event::EventListener>(
    scanner: &mut Osc133StreamScanner,
    processor: &mut alacritty_terminal::vte::ansi::Processor,
    term: &mut alacritty_terminal::term::Term<T>,
    marks: &Mutex<CommandMarks>,
    bytes: &[u8],
) {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::term::TermMode;

    if scanner.mode == Osc133Mode::Ground && !bytes.contains(&0x1b) {
        processor.advance(term, bytes);
        if let Ok(mut store) = marks.lock() {
            store.sync_clear_epoch(term.mark_clear_epoch());
            if !term.mode().contains(TermMode::ALT_SCREEN) {
                let grid = term.grid();
                let min_abs = grid.total_scrolled() - grid.history_size() as i64;
                store.evict_before(min_abs);
            }
        }
        return;
    }

    let mut cursor = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if let Some(ev) = scanner.feed_byte(b) {
            processor.advance(term, &bytes[cursor..=i]);
            cursor = i + 1;
            if let Ok(mut store) = marks.lock() {
                store.sync_clear_epoch(term.mark_clear_epoch());
                if !term.mode().contains(TermMode::ALT_SCREEN) {
                    let grid = term.grid();
                    let total = grid.total_scrolled();
                    let abs_line = total + grid.cursor.point.line.0 as i64;
                    let col = grid.cursor.point.column.0;
                    let min_abs = total - grid.history_size() as i64;
                    store.record(ev, abs_line, col);
                    store.evict_before(min_abs);
                }
            }
        }
    }
    if cursor < bytes.len() {
        processor.advance(term, &bytes[cursor..]);
    }
    if let Ok(mut store) = marks.lock() {
        store.sync_clear_epoch(term.mark_clear_epoch());
        if !term.mode().contains(TermMode::ALT_SCREEN) {
            let grid = term.grid();
            let min_abs = grid.total_scrolled() - grid.history_size() as i64;
            store.evict_before(min_abs);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentState {
    Idle,
    Working,
    Blocked,
    Clear,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlockedKind {
    Permission,
    Question,
    Auth,
    #[default]
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Busy,
    Stopped,
    Paused,
}

/// Answer to `OSC 7501 ; ? ST` capability probe (sent before DA1 on a following `CSI c`).
const OSC_7501_PROBE_REPLY: &str =
    "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";

/// Latest 7501 report. `state` stays `None` for PTYs that never send one.
#[derive(Clone, Debug, Default)]
pub struct AgentInfo {
    pub state: Option<AgentState>,
    pub blocked: Option<BlockedKind>,
    pub session_id: Option<String>,
    /// Confirmed session id from history/PID lock/resume (OSC 7501 `session_id` wins).
    pub resolved_session_id: Option<String>,
    pub title: Option<String>,
    /// When the last report arrived; a `Working` that stays silent for too long is stale.
    pub updated: Option<Instant>,
    /// True once this pane has received a 7501 `state=working` report (preserved across `clear`).
    pub saw_working: bool,
    /// PID of the Windows agent process associated with the current report state.
    pub agent_pid: Option<u32>,
    /// Detected agent launcher name for this pane.
    pub agent_name: Option<String>,
    /// Start time (Unix epoch ms) of `agent_pid`, when known.
    pub agent_started_ms: Option<i64>,
    /// Live descendant PIDs under this pane's shell (excluding console hosts).
    pub subtree_pids: Vec<u32>,
    /// OSC 9 / 777 text, already sanitized. Taken once by the status tick.
    pub notice: Option<String>,
    /// OSC `9;4` progress (Copilot CLI). Any program may send it, so status trusts it only in
    /// agent tabs.
    pub progress: Option<Progress>,
}

impl AgentInfo {
    /// Current session id for this pane: agent-reported OSC 7501 wins over resolved id.
    pub fn current_session_id(&self) -> Option<&str> {
        self.session_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.resolved_session_id.as_deref().filter(|s| !s.is_empty()))
    }

    /// Reset agent report fields while keeping any pending `notice`.
    pub fn clear_agent_state(&mut self) {
        self.state = None;
        self.blocked = None;
        self.session_id = None;
        self.resolved_session_id = None;
        self.title = None;
        self.updated = None;
        self.saw_working = false;
        self.agent_name = None;
        self.agent_started_ms = None;
        self.progress = None;
    }
}

/// Reset report state when a tracked agent exits or is replaced by another PID.
/// When an agent appears after `None`, keep whatever it already reported.
pub fn sync_agent_pid(info: &mut AgentInfo, current_pid: Option<u32>) {
    match (info.agent_pid, current_pid) {
        (Some(prev), next) if next != Some(prev) => {
            info.clear_agent_state();
            info.agent_pid = next;
        }
        (None, Some(next)) => {
            info.agent_pid = Some(next);
        }
        _ => {}
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Ground,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

/// Sends bytes back to the program on the PTY.
pub type Reply = Box<dyn Fn(String) + Send>;

/// `CSI > q` (XTVERSION). TUIs ask who the terminal is and fall back to a bare-bones mode
/// when nothing answers; alacritty_terminal does not handle it.
fn xtversion_reply() -> String {
    format!("\x1bP>|Ankar {}\x1b\\", env!("CARGO_PKG_VERSION"))
}

/// CSI requests the terminal must answer: DA1/DA2, DSR, window reports, XTVERSION,
/// kitty keyboard query, DECRQM.
fn csi_is_query(params: &[u8], fin: u8) -> bool {
    match fin {
        b'c' | b'n' | b't' => true,
        b'q' => params.starts_with(b">"),
        b'u' => params == b"?",
        b'p' => params.ends_with(b"$"),
        _ => false,
    }
}

/// OSC with a `?` field: colour queries (4/10/11/12), 52 clipboard reads, 7501 state queries.
fn osc_is_query(buf: &[u8]) -> bool {
    buf.split(|&b| b == b';').skip(1).any(|field| field == b"?")
}

/// Byte-at-a-time OSC scanner; keeps its state between `feed` calls, so a sequence
/// split across two reads still parses.
pub struct OscScanner {
    mode: Mode,
    buf: Vec<u8>,
    overflow: bool,
    win32_input_mode: bool,
    info: Arc<Mutex<AgentInfo>>,
    /// Same slot the OSC title parser writes: OSC 7 updates it mid-command.
    cwd: Arc<Mutex<Option<PathBuf>>>,
    /// Parameter and intermediate bytes of the CSI being read.
    csi: Vec<u8>,
    reply: Option<Reply>,
}

impl OscScanner {
    pub fn new(info: Arc<Mutex<AgentInfo>>, cwd: Arc<Mutex<Option<PathBuf>>>) -> Self {
        Self {
            mode: Mode::Ground,
            buf: Vec::new(),
            overflow: false,
            win32_input_mode: false,
            info,
            cwd,
            csi: Vec::new(),
            reply: None,
        }
    }

    pub fn with_reply(mut self, reply: Reply) -> Self {
        self.reply = Some(reply);
        self
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.mode = match (self.mode, b) {
                (Mode::Ground | Mode::Esc | Mode::Csi | Mode::OscEsc, 0x1b) => Mode::Esc,
                (Mode::Esc, b'[') => {
                    self.csi.clear();
                    Mode::Csi
                }
                (Mode::Esc, b'c') => {
                    self.win32_input_mode = false;
                    Mode::Ground
                }
                (Mode::Csi, 0x20..=0x3f) => {
                    if self.csi.len() < 16 {
                        self.csi.push(b);
                    }
                    Mode::Csi
                }
                (Mode::Csi, 0x40..=0x7e) => {
                    if self.csi == b"?9001" {
                        match b {
                            b'h' => self.win32_input_mode = true,
                            b'l' => self.win32_input_mode = false,
                            _ => {}
                        }
                    } else if self.csi == b"!" && b == b'p' {
                        self.win32_input_mode = false;
                    }
                    if csi_is_query(&self.csi, b) {
                        log::debug!("pty query: CSI {}{}", String::from_utf8_lossy(&self.csi), b as char);
                    }
                    if b == b'q' && (self.csi == b">" || self.csi == b">0") {
                        if let Some(reply) = &self.reply {
                            reply(xtversion_reply());
                        }
                    }
                    Mode::Ground
                }
                (Mode::Esc, b']') | (Mode::OscEsc, b']') => {
                    self.buf.clear();
                    self.overflow = false;
                    Mode::Osc
                }
                (Mode::OscEsc, b'\\') => self.finish(),
                (Mode::Osc, 0x07) => self.finish(),
                (Mode::Osc, 0x1b) => Mode::OscEsc,
                (Mode::Osc, 0x18 | 0x1a) => Mode::Ground,
                (Mode::Osc, _) => {
                    if self.buf.len() < MAX_OSC {
                        self.buf.push(b);
                    } else {
                        self.overflow = true;
                    }
                    Mode::Osc
                }
                _ => Mode::Ground,
            };
        }
    }

    pub fn win32_input_mode(&self) -> bool {
        self.win32_input_mode
    }

    fn finish(&mut self) -> Mode {
        if !self.overflow && osc_is_query(&self.buf) {
            log::debug!("pty query: OSC {}", String::from_utf8_lossy(&self.buf));
        }
        if !self.overflow {
            if let Ok(payload) = std::str::from_utf8(&self.buf) {
                if let Some(text) = super::safe::osc_notification(payload) {
                    if let Ok(mut info) = self.info.lock() {
                        info.notice = Some(text);
                    }
                }
            }
            if self.buf == b"7501;?" {
                if let Some(reply) = &self.reply {
                    reply(OSC_7501_PROBE_REPLY.to_owned());
                }
            } else if let Some(rest) = self.buf.strip_prefix(b"7501;") {
                if let Ok(report) = std::str::from_utf8(rest) {
                    if let Ok(mut info) = self.info.lock() {
                        apply_report(&mut info, report);
                    }
                }
            } else if let Some(rest) = self.buf.strip_prefix(b"12;") {
                // Only logged: alacritty_terminal applies it; this shows what the app really sends.
                log::info!("OSC 12 cursor colour: {:?}", String::from_utf8_lossy(rest));
            } else if self.buf == b"112" || self.buf.starts_with(b"112;") {
                log::info!("OSC 112 cursor colour reset");
            } else if let Some(rest) = self.buf.strip_prefix(b"7;") {
                // Keep everything after `7;`: a path may itself contain `;`.
                if let Ok(payload) = std::str::from_utf8(rest) {
                    if let Some(path) = parse_osc7(payload) {
                        if let Ok(mut guard) = self.cwd.lock() {
                            *guard = Some(path);
                        }
                    }
                }
            } else if let Some(rest) = self.buf.strip_prefix(b"9;4;") {
                if let Some(progress) = parse_progress(rest) {
                    if let Ok(mut info) = self.info.lock() {
                        info.progress = Some(progress);
                    }
                }
            } else if let Some(rest) = self.buf.strip_prefix(b"9;9;") {
                // Windows Terminal cwd. Same rule: the path may contain `;`.
                if let Ok(payload) = std::str::from_utf8(rest) {
                    if let Some(path) = parse_osc99(payload) {
                        if let Ok(mut guard) = self.cwd.lock() {
                            *guard = Some(path);
                        }
                    }
                }
            }
        }
        Mode::Ground
    }
}

/// ConEmu progress `9;4;<state>;<pct>`: 1 normal and 3 indeterminate are busy; 0 cleared,
/// 2 error is stopped; 4 paused (Junie waits for approval or an answer).
fn parse_progress(rest: &[u8]) -> Option<Progress> {
    match rest.split(|&b| b == b';').next()? {
        b"0" | b"2" => Some(Progress::Stopped),
        b"1" | b"3" => Some(Progress::Busy),
        b"4" => Some(Progress::Paused),
        _ => None,
    }
}

/// `file://<host>/<percent-encoded-path>` → local path. Remote hosts are ignored.
pub(crate) fn parse_osc7(payload: &str) -> Option<PathBuf> {
    let rest = payload.strip_prefix("file://")?;
    let slash = rest.find('/')?;
    let (host, path) = (&rest[..slash], &rest[slash..]);
    if !is_local_host(host) || path.is_empty() || path == "/" {
        return None;
    }
    let decoded = percent_decode(path);
    // `file:///C:/foo` → `C:/foo` on Windows.
    let path = if decoded.len() >= 3 && decoded.as_bytes()[0] == b'/' && decoded.as_bytes()[2] == b':'
    {
        decoded[1..].to_string()
    } else {
        decoded
    };
    Some(PathBuf::from(path))
}

/// OSC `9;9;<path>` (Windows Terminal). Quotes around the path are optional.
fn parse_osc99(payload: &str) -> Option<PathBuf> {
    let trimmed = payload.trim().trim_matches('"').trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let abs = trimmed.starts_with(['/', '\\'])
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/'));
    if !abs {
        return None;
    }
    Some(PathBuf::from(trimmed))
}

fn is_local_host(host: &str) -> bool {
    let matches = |var: &str| {
        std::env::var(var)
            .map(|name| name.eq_ignore_ascii_case(host))
            .unwrap_or(false)
    };
    host.is_empty()
        || host.eq_ignore_ascii_case("localhost")
        || matches("COMPUTERNAME")
        || matches("HOSTNAME")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(hi << 4 | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// `key=value` pairs; OpenCode separates them with `:` (`;` is accepted too).
/// Reports without a known `state` (the `7501;?` query) are ignored.
fn apply_report(info: &mut AgentInfo, report: &str) {
    let mut state = None;
    let mut blocked = BlockedKind::Other;
    let mut id = None;
    let mut title = None;
    for pair in report.split([':', ';']) {
        match pair.split_once('=') {
            Some(("state", "idle" | "done" | "error")) => state = Some(AgentState::Idle),
            Some(("state", "blocked")) => state = Some(AgentState::Blocked),
            Some(("state", "working")) => state = Some(AgentState::Working),
            Some(("state", "clear")) => state = Some(AgentState::Clear),
            Some(("kind", "permission")) => blocked = BlockedKind::Permission,
            Some(("kind", "question")) => blocked = BlockedKind::Question,
            Some(("kind", "auth")) => blocked = BlockedKind::Auth,
            Some(("id", v)) => id = Some(v.to_owned()),
            Some(("title", v)) => {
                title = decode_base64(v)
                    .map(|t| super::safe::sanitize_osc_text(&t, super::safe::TITLE_MAX))
                    .filter(|t| !t.is_empty())
            }
            _ => {}
        }
    }
    match state {
        Some(AgentState::Clear) => {
            let notice = info.notice.take();
            let saw_working = info.saw_working;
            let agent_pid = info.agent_pid;
            let agent_name = info.agent_name.take();
            let agent_started_ms = info.agent_started_ms;
            let subtree_pids = std::mem::take(&mut info.subtree_pids);
            let resolved_session_id = info.resolved_session_id.take();
            *info = AgentInfo {
                state,
                updated: Some(Instant::now()),
                saw_working,
                agent_pid,
                agent_name,
                agent_started_ms,
                subtree_pids,
                resolved_session_id,
                notice,
                ..AgentInfo::default()
            };
        }
        Some(st) => {
            info.updated = Some(Instant::now());
            info.state = state;
            if st == AgentState::Working {
                info.saw_working = true;
            }
            info.blocked = if st == AgentState::Blocked {
                Some(blocked)
            } else {
                None
            };
            let switched_id = id
                .as_deref()
                .is_some_and(|new_id| info.session_id.as_deref() != Some(new_id));
            info.session_id = id.or(info.session_id.take());
            info.title = if switched_id {
                title
            } else {
                title.or(info.title.take())
            };
        }
        None => {}
    }
}

/// Standard or URL-safe base64, padding optional; `None` if it is not UTF-8 text.
fn decode_base64(s: &str) -> Option<String> {
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
    for c in s.bytes().take_while(|&c| c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    String::from_utf8(out).ok().filter(|t| !t.trim().is_empty())
}

/// Wraps a `Pty` so every chunk the event loop reads also goes through the scanner.
pub struct OscTap<P: EventedPty + OnResize> {
    // Raw pointer so the reader wrapper and the pty can both be reached from `&mut self`.
    // It comes from `Box::into_raw` and is freed in `Drop`; it is only used from the
    // event-loop thread, through `&mut OscTap`, so accesses never overlap.
    pty: *mut P,
    reader: TapReader<P>,
}

// SAFETY: `OscTap` owns the pointee exclusively, so it is as `Send` as `P` itself.
unsafe impl<P: EventedPty + OnResize + Send> Send for OscTap<P> {}

impl<P: EventedPty + OnResize> OscTap<P> {
    pub fn new(
        pty: P,
        info: Arc<Mutex<AgentInfo>>,
        cwd: Arc<Mutex<Option<PathBuf>>>,
        reply: Reply,
        win32_input_mode: Arc<AtomicBool>,
    ) -> Self {
        let pty = Box::into_raw(Box::new(pty));
        let scanner = OscScanner::new(info, cwd).with_reply(reply);
        Self { pty, reader: TapReader { pty, scanner, win32_input_mode } }
    }

    fn pty(&mut self) -> &mut P {
        // SAFETY: see the field comment.
        unsafe { &mut *self.pty }
    }
}

impl<P: EventedPty + OnResize> Drop for OscTap<P> {
    fn drop(&mut self) {
        // SAFETY: allocated in `new`, never freed elsewhere.
        drop(unsafe { Box::from_raw(self.pty) });
    }
}

pub struct TapReader<P: EventedReadWrite> {
    pty: *mut P,
    scanner: OscScanner,
    win32_input_mode: Arc<AtomicBool>,
}

impl<P: EventedReadWrite> Read for TapReader<P> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: only called through `OscTap::reader(&mut self)`; see `OscTap::pty`.
        let n = unsafe { &mut *self.pty }.reader().read(buf)?;
        self.scanner.feed(&buf[..n]);
        self.win32_input_mode
            .store(self.scanner.win32_input_mode(), Ordering::Relaxed);
        Ok(n)
    }
}

impl<P: EventedPty + OnResize> EventedReadWrite for OscTap<P> {
    type Reader = TapReader<P>;
    type Writer = P::Writer;

    unsafe fn register(&mut self, poll: &Arc<Poller>, event: Event, mode: PollMode) -> io::Result<()> {
        self.pty().register(poll, event, mode)
    }

    fn reregister(&mut self, poll: &Arc<Poller>, event: Event, mode: PollMode) -> io::Result<()> {
        self.pty().reregister(poll, event, mode)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.pty().deregister(poll)
    }

    fn reader(&mut self) -> &mut Self::Reader {
        &mut self.reader
    }

    fn writer(&mut self) -> &mut Self::Writer {
        self.pty().writer()
    }
}

impl<P: EventedPty + OnResize> EventedPty for OscTap<P> {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.pty().next_child_event()
    }
}

impl<P: EventedPty + OnResize> OnResize for OscTap<P> {
    fn on_resize(&mut self, window_size: WindowSize) {
        self.pty().on_resize(window_size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(chunks: &[&[u8]]) -> AgentInfo {
        let info = Arc::new(Mutex::new(AgentInfo::default()));
        let mut scanner = OscScanner::new(info.clone(), Arc::new(Mutex::new(None)));
        for c in chunks {
            scanner.feed(c);
        }
        let out = info.lock().unwrap().clone();
        out
    }

    fn scan_cwd(chunks: &[&[u8]]) -> Option<PathBuf> {
        let cwd = Arc::new(Mutex::new(None));
        let mut scanner = OscScanner::new(Arc::new(Mutex::new(AgentInfo::default())), cwd.clone());
        for c in chunks {
            scanner.feed(c);
        }
        let out = cwd.lock().unwrap().clone();
        out
    }

    #[test]
    fn win32_input_mode_tracks_decset_decrst_and_terminal_reset() {
        let mut scanner =
            OscScanner::new(Arc::new(Mutex::new(AgentInfo::default())), Arc::new(Mutex::new(None)));
        scanner.feed(b"\x1b[?9001");
        scanner.feed(b"h");
        assert!(scanner.win32_input_mode());
        scanner.feed(b"\x1b[?9001l");
        assert!(!scanner.win32_input_mode());
        scanner.feed(b"\x1b[?9001h\x1bc");
        assert!(!scanner.win32_input_mode());
    }

    #[test]
    fn osc7_sets_the_same_cwd_slot_across_reads() {
        assert_eq!(
            scan_cwd(&[b"\x1b]7;file://localhost/C:/foo/bar\x07"]),
            Some(PathBuf::from("C:/foo/bar"))
        );
        assert_eq!(
            scan_cwd(&[b"\x1b]7;file://localhost/tmp/fo", b"o%20bar\x1b\\"]),
            Some(PathBuf::from("/tmp/foo bar"))
        );
        assert_eq!(scan_cwd(&[b"\x1b]7;file://remote/C:/foo\x07"]), None);
        // Empty host is local, and the leading slash before the drive is dropped.
        assert_eq!(
            scan_cwd(&[b"\x1b]7;file:///C:/trunc\x07"]),
            Some(PathBuf::from("C:/trunc"))
        );
        assert_eq!(scan_cwd(&[b"\x1b]2;C:\\not-osc7\x07"]), None);
        assert_eq!(
            scan_cwd(&[b"\x1b]7;file://localhost/C:/Users/Mat%C3%ADas/a%20b%26c\x07"]),
            Some(PathBuf::from("C:/Users/Matías/a b&c"))
        );
    }

    #[test]
    fn osc99_windows_paths_set_cwd_and_are_not_notices() {
        let path = "C:\\Program Files\\A & B\\Matías";
        let info = Arc::new(Mutex::new(AgentInfo::default()));
        let cwd = Arc::new(Mutex::new(None));
        let mut scanner = OscScanner::new(info.clone(), cwd.clone());
        let mut bytes = b"\x1b]9;9;".to_vec();
        bytes.extend(path.as_bytes());
        bytes.push(0x07);
        scanner.feed(&bytes);
        assert_eq!(cwd.lock().unwrap().as_deref(), Some(std::path::Path::new(path)));
        assert!(info.lock().unwrap().notice.is_none());
        assert_eq!(
            scan_cwd(&[b"\x1b]9;9;\"C:\\Users\\Mat\xc3\xadas\"\x07"]),
            Some(PathBuf::from("C:\\Users\\Matías"))
        );
        assert_eq!(scan_cwd(&[b"\x1b]9;9;not-absolute\x07"]), None);
        assert_eq!(scan_cwd(&[b"\x1b]9;9;", b"C:\\a;b\x07"]), Some(PathBuf::from("C:\\a;b")));
    }

    #[test]
    fn parses_bel_and_st_split_across_reads() {
        let a = scan(&[b"junk\x1b]7501;state=working:id=ses_1:app=opencode:title=TmV3IHNlc3Npb24=\x07"]);
        assert_eq!(a.state, Some(AgentState::Working));
        assert_eq!(a.session_id.as_deref(), Some("ses_1"));
        assert_eq!(a.title.as_deref(), Some("New session"));

        let b = scan(&[b"\x1b]75", b"01;state=id", b"le:app=opencode\x1b", b"\\"]);
        assert_eq!(b.state, Some(AgentState::Idle));
    }

    #[test]
    fn progress_osc_tracks_copilot_busy_and_done() {
        assert_eq!(scan(&[b"\x1b]9;4;3;0\x07"]).progress, Some(Progress::Busy));
        let done = scan(&[b"\x1b]9;4;3;0\x07", b"\x1b]9;4;0;0\x07"]);
        assert_eq!((done.progress, done.notice), (Some(Progress::Stopped), None), "no OSC 9 notice either");
        assert_eq!(scan(&[b"\x1b]9;4;2;50\x07"]).progress, Some(Progress::Stopped));
        assert_eq!(scan(&[b"\x1b]9;4;x\x07"]).progress, None);
        // Junie: ST terminator; 3 while working, 4;100 while blocked on the user.
        assert_eq!(scan(&[b"\x1b]9;4;3;0\x1b\\"]).progress, Some(Progress::Busy));
        assert_eq!(scan(&[b"\x1b]9;4;3;0\x1b\\", b"\x1b]9;4;4;100\x1b\\"]).progress, Some(Progress::Paused));
        assert_eq!(scan(&[b"\x1b]9;4;1;40\x1b\\"]).progress, Some(Progress::Busy));
        assert_eq!(scan(&[b"\x1b]9;4;4;100\x1b\\"]).progress, Some(Progress::Paused));
        assert_eq!(scan(&[b"\x1b]7501;state=idle\x07"]).progress, None);
    }

    #[test]
    fn junie_program_status_ends_work_on_blocked_done_and_error() {
        let blocked = scan(&[
            b"\x1b]7501;state=working;app=junie\x1b\\",
            b"\x1b]7501;state=blocked;kind=input;app=junie\x1b\\",
        ]);
        assert_eq!(blocked.state, Some(AgentState::Blocked));
        assert_eq!(blocked.blocked, Some(BlockedKind::Other), "Junie's kind=input is generic input");
        for end in ["done", "error"] {
            let seq = format!("\x1b]7501;state=working;app=junie\x1b\\\x1b]7501;state={end};app=junie\x1b\\");
            assert_eq!(scan(&[seq.as_bytes()]).state, Some(AgentState::Idle), "{end}");
        }
    }

    #[test]
    fn blocked_reports_keep_copilot_needs_you_states() {
        for kind in ["permission", "question", "auth"] {
            let seq = format!("\x1b]7501;state=blocked:app=copilot:kind={kind}\x1b\\");
            let info = scan(&[seq.as_bytes()]);
            assert_eq!(info.state, Some(AgentState::Blocked), "{kind}");
            let expected = match kind {
                "permission" => BlockedKind::Permission,
                "question" => BlockedKind::Question,
                "auth" => BlockedKind::Auth,
                _ => unreachable!(),
            };
            assert_eq!(info.blocked, Some(expected), "{kind}");
        }
        let without_kind = scan(&[b"\x1b]7501;state=blocked:app=copilot\x1b\\"]);
        assert_eq!(without_kind.blocked, Some(BlockedKind::Other));

        let cleared = scan(&[
            b"\x1b]7501;state=blocked:kind=question\x1b\\",
            b"\x1b]7501;state=working\x1b\\",
        ]);
        assert_eq!(cleared.state, Some(AgentState::Working));
        assert_eq!(cleared.blocked, None);
        let cleared = scan(&[
            b"\x1b]7501;state=blocked:kind=question\x1b\\",
            b"\x1b]7501;state=clear\x1b\\",
        ]);
        assert_eq!(cleared.state, Some(AgentState::Clear));
        assert_eq!(cleared.blocked, None);
    }

    #[test]
    fn clear_wipes_and_queries_are_ignored() {
        let a = scan(&[
            b"\x1b]7501;state=working:id=ses_1:title=SGk=\x07",
            b"\x1b]7501;?\x07",
            b"\x1b]99;i=x:p=?;\x07",
            b"\x1b]52;c;aGVsbG8=\x07",
        ]);
        assert_eq!((a.state, a.title.as_deref()), (Some(AgentState::Working), Some("Hi")));
        assert!(a.saw_working);
        let b = scan(&[b"\x1b]7501;state=working:title=SGk=\x07\x1b]7501;state=clear:id=ses_1\x07"]);
        assert_eq!(b.state, Some(AgentState::Clear));
        assert!(b.saw_working, "saw_working survives clear");
        assert!(b.title.is_none() && b.session_id.is_none());
        let c = scan(&[b"\x1b]7501;state=blocked:app=copilot\x07\x1b]7501;state=clear\x07"]);
        assert_eq!(c.state, Some(AgentState::Clear));
        assert!(!c.saw_working, "copilot blocked->clear never saw working");
    }

    #[test]
    fn osc_7501_probe_gets_capability_reply() {
        let want = OSC_7501_PROBE_REPLY.to_owned();
        assert_eq!(replies(&[b"\x1b]7501;?\x07"]), std::slice::from_ref(&want));
        assert_eq!(replies(&[b"\x1b]7501", b";?\x1b\\"]), [want]);
        // Non-probe 7501 payloads do not trigger a reply.
        assert!(replies(&[b"\x1b]7501;state=working\x07"]).is_empty());
        assert!(replies(&[b"\x1b]7501;?;extra\x07"]).is_empty());
    }

    fn replies(chunks: &[&[u8]]) -> Vec<String> {
        let out = Arc::new(Mutex::new(Vec::new()));
        let sink = out.clone();
        let mut scanner = OscScanner::new(Arc::new(Mutex::new(AgentInfo::default())), Arc::new(Mutex::new(None)))
            .with_reply(Box::new(move |s| sink.lock().unwrap().push(s)));
        for c in chunks {
            scanner.feed(c);
        }
        let out = out.lock().unwrap().clone();
        out
    }

    #[test]
    fn xtversion_is_answered_with_a_dcs_naming_ankar() {
        let want = format!("\x1bP>|Ankar {}\x1b\\", env!("CARGO_PKG_VERSION"));
        assert_eq!(replies(&[b"\x1b[>q"]), std::slice::from_ref(&want));
        assert_eq!(replies(&[b"abc\x1b[>0", b"q"]), [want], "split across reads, explicit 0");
        // DECSCUSR, DA2 and other CSI finals are not XTVERSION.
        assert!(replies(&[b"\x1b[2 q\x1b[>c\x1b[?25h\x1b[31;1m"]).is_empty());
    }

    #[test]
    fn queries_are_told_apart_from_plain_sequences() {
        for (params, fin) in [(&b""[..], b'c'), (b">", b'c'), (b"6", b'n'), (b"14", b't'), (b">", b'q'), (b"?", b'u'), (b"?2026$", b'p')] {
            assert!(csi_is_query(params, fin), "{:?}{}", params, fin as char);
        }
        for (params, fin) in [(&b"31;1"[..], b'm'), (b"2 ", b'q'), (b"?25", b'h'), (b"1;24", b'r')] {
            assert!(!csi_is_query(params, fin), "{:?}{}", params, fin as char);
        }
        for buf in [&b"11;?"[..], b"10;?", b"4;1;?", b"7501;?"] {
            assert!(osc_is_query(buf), "{}", String::from_utf8_lossy(buf));
        }
        for buf in [&b"0;title?"[..], b"7;file:///C:/x", b"11;rgb:0000/0000/0000"] {
            assert!(!osc_is_query(buf), "{}", String::from_utf8_lossy(buf));
        }
    }

    /// Inbox Windows ConPTY swallows OSC 10/11 and DA queries, so TUIs (Junie) never learn the
    /// background and fall back to a light theme. Passes only when a current conpty.dll +
    /// OpenConsole.exe sit beside the test binary or on PATH.
    #[cfg(windows)]
    #[test]
    #[ignore = "spawns a real ConPTY; cargo test -- --ignored"]
    fn conpty_passes_the_osc_11_background_query_through() {
        use alacritty_terminal::tty::{self, EventedReadWrite};
        let script = "[Console]::Out.Write('QSTART' + [char]27 + ']11;?' + [char]7 + 'QEND'); Start-Sleep 2";
        let opts = tty::Options {
            shell: Some(tty::Shell::new(
                "powershell.exe".to_owned(),
                vec!["-NoProfile".to_owned(), "-Command".to_owned(), script.to_owned()],
            )),
            ..tty::Options::default()
        };
        let size = WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 16 };
        let mut pty = tty::new(&opts, size, 0).expect("conpty");
        let (mut out, mut buf) = (Vec::new(), [0u8; 4096]);
        let deadline = Instant::now() + std::time::Duration::from_secs(15);
        while Instant::now() < deadline && !out.windows(4).any(|w| w == b"QEND") {
            match pty.reader().read(&mut buf) {
                Ok(n) if n > 0 => out.extend_from_slice(&buf[..n]),
                _ => std::thread::sleep(std::time::Duration::from_millis(20)),
            }
        }
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("QEND"), "no output: {text:?}");
        assert!(text.contains("\x1b]11;?"), "OSC 11 query swallowed by ConPTY: {text:?}");
        // A live client makes ClosePseudoConsole wait. This is the shell we spawned; Pty::drop
        // then closes the pseudoconsole.
        let handle = pty.child_watcher().raw_handle();
        unsafe {
            use windows_sys::Win32::System::Threading::{TerminateProcess, WaitForSingleObject};
            if !handle.is_null() {
                TerminateProcess(handle, 1);
                WaitForSingleObject(handle, 2000);
            }
        }
    }

    #[test]
    fn plain_ptys_stay_none() {
        assert!(scan(&[b"hello\x1b[31mworld\x1b[0m\x1b]0;title\x07"]).state.is_none());
    }

    #[test]
    fn osc_7501_session_switch_without_title_clears_stale_title() {
        // "Old" in base64 is "T2xk".
        let a = scan(&[b"\x1b]7501;state=idle:id=ses_1:title=T2xk\x07\x1b]7501;state=working:id=ses_1\x07"]);
        assert_eq!(a.session_id.as_deref(), Some("ses_1"));
        assert_eq!(a.title.as_deref(), Some("Old"), "same session keeps title");

        let b = scan(&[b"\x1b]7501;state=idle:id=ses_1:title=T2xk\x07\x1b]7501;state=idle:id=ses_2\x07"]);
        assert_eq!(b.session_id.as_deref(), Some("ses_2"));
        assert_eq!(b.title, None, "switching to a new session id must drop stale title");
    }

    #[test]
    fn sync_agent_pid_clears_on_exit_or_swap_and_keeps_notice() {
        let mut info = AgentInfo {
            state: Some(AgentState::Idle),
            session_id: Some("ses_1".into()),
            title: Some("t".into()),
            saw_working: true,
            progress: Some(Progress::Busy),
            notice: Some("done".into()),
            ..AgentInfo::default()
        };
        // First time seeing an agent: keep what it already reported.
        sync_agent_pid(&mut info, Some(100));
        assert_eq!(info.agent_pid, Some(100));
        assert_eq!(info.state, Some(AgentState::Idle));
        assert_eq!(info.session_id.as_deref(), Some("ses_1"));

        // Same PID: unchanged.
        sync_agent_pid(&mut info, Some(100));
        assert_eq!(info.state, Some(AgentState::Idle));

        // Replaced by another PID: clears state, keeps notice.
        sync_agent_pid(&mut info, Some(200));
        assert_eq!(info.agent_pid, Some(200));
        assert_eq!(info.state, None);
        assert_eq!(info.session_id, None);
        assert_eq!(info.title, None);
        assert!(!info.saw_working);
        assert_eq!(info.progress, None);
        assert_eq!(info.notice.as_deref(), Some("done"));

        // Disappeared: clears again and keeps notice.
        info.state = Some(AgentState::Working);
        sync_agent_pid(&mut info, None);
        assert_eq!(info.agent_pid, None);
        assert_eq!(info.state, None);
        assert_eq!(info.notice.as_deref(), Some("done"));
    }

    fn make_term(cols: usize, lines: usize, history: usize) -> alacritty_terminal::term::Term<alacritty_terminal::event::VoidListener> {
        let cfg = alacritty_terminal::term::Config {
            scrolling_history: history,
            ..alacritty_terminal::term::Config::default()
        };
        let size = alacritty_terminal::term::test::TermSize::new(cols, lines);
        alacritty_terminal::term::Term::new(cfg, &size, alacritty_terminal::event::VoidListener)
    }

    #[test]
    fn osc133_parse_variants_and_extra_params() {
        assert_eq!(parse_osc133("A"), Some(Osc133::PromptStart));
        assert_eq!(parse_osc133("A;cl=m;aid=7"), Some(Osc133::PromptStart));
        assert_eq!(parse_osc133("B"), Some(Osc133::CommandStart));
        assert_eq!(parse_osc133("C"), Some(Osc133::CommandExecuted));
        assert_eq!(parse_osc133("D"), Some(Osc133::CommandFinished(None)));
        assert_eq!(parse_osc133("D;0"), Some(Osc133::CommandFinished(Some(0))));
        assert_eq!(parse_osc133("D;1"), Some(Osc133::CommandFinished(Some(1))));
        assert_eq!(parse_osc133("D;0;aid=123"), Some(Osc133::CommandFinished(Some(0))));
        assert_eq!(parse_osc133("D;aid=123"), Some(Osc133::CommandFinished(None)));
        assert_eq!(parse_osc133("Z;unknown"), None);
    }

    #[test]
    fn osc133_tracks_full_and_partial_sequences_and_split_chunks() {
        let mut term = make_term(80, 10, 50);
        let mut proc = alacritty_terminal::vte::ansi::Processor::new();
        let mut scanner = Osc133StreamScanner::new();
        let marks = Mutex::new(CommandMarks::default());

        // Split OSC 133;A (ST), B (BEL), C, output, D;0 across chunk boundaries.
        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\x1b]13");
        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"3;A\x1b\\PS> \x1b]133;B\x07echo hi\x1b]133;C\x07\r\nhi\r\n\x1b]133;D;0\x1b\\");
        // Non-zero exit code.
        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\x1b]133;A\x07PS> \x1b]133;B\x07fail\x1b]133;C\x07\r\nerr\r\n\x1b]133;D;1\x07");
        // Missing B segment: A -> C -> D (no exit code).
        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\x1b]133;A\x07PS> \x1b]133;C\x07\r\nout\r\n\x1b]133;D\x07");
        // Extra k=v params on D.
        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\x1b]133;A\x07PS> \x1b]133;C\x07\r\nok\r\n\x1b]133;D;0;aid=123\x07");
        // Stray D is ignored.
        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\x1b]133;D;99\x07");

        let store = marks.lock().unwrap();
        assert_eq!(store.len(), 4);
        assert_eq!(store.marks()[0].exit_code, Some(0));
        assert!(store.marks()[0].input_line.is_some());
        assert_eq!(store.marks()[0].prompt_line, 0);
        assert_eq!(store.marks()[1].exit_code, Some(1));
        assert_eq!(store.marks()[2].input_line, None);
        assert_eq!(store.marks()[2].exit_code, None);
        assert!(store.marks()[2].finished);
        assert_eq!(store.marks()[3].exit_code, Some(0));
    }

    #[test]
    fn osc133_scrollback_eviction_and_line_alignment() {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line};

        let mut term = make_term(40, 5, 10);
        let mut proc = alacritty_terminal::vte::ansi::Processor::new();
        let mut scanner = Osc133StreamScanner::new();
        let marks = Mutex::new(CommandMarks::default());

        for i in 0..20 {
            let s = format!("\x1b]133;A\x07P{i}\x1b]133;B\x07\x1b]133;C\x07\r\n\x1b]133;D;0\x07");
            advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, s.as_bytes());
        }

        let grid = term.grid();
        let total = grid.total_scrolled();
        let min_abs = total - grid.history_size() as i64;
        let store = marks.lock().unwrap();
        assert!(!store.is_empty());
        assert!(store.len() < 20);
        for m in store.marks() {
            assert!(m.prompt_line >= min_abs);
            let rel = Line((m.prompt_line - total) as i32);
            assert_eq!(grid[rel][Column(0)].c, 'P');
        }
    }

    #[test]
    fn osc133_clears_on_ed3_and_ris() {
        let mut term = make_term(40, 5, 20);
        let mut proc = alacritty_terminal::vte::ansi::Processor::new();
        let mut scanner = Osc133StreamScanner::new();
        let marks = Mutex::new(CommandMarks::default());

        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\x1b]133;A\x07P\x1b]133;D;0\x07");
        assert_eq!(marks.lock().unwrap().len(), 1);
        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\x1b[3J");
        assert_eq!(marks.lock().unwrap().len(), 0);

        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\x1b]133;A\x07P\x1b]133;D;0\x07");
        assert_eq!(marks.lock().unwrap().len(), 1);
        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\x1bc");
        assert_eq!(marks.lock().unwrap().len(), 0);
        advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\x1b]133;A\x07P\x1b]133;D;0\x07");
        assert_eq!(marks.lock().unwrap().len(), 1);
    }

    #[test]
    fn osc133_enforces_200_mark_cap() {
        let mut store = CommandMarks::default();
        for i in 0..250i64 {
            store.record(Osc133::PromptStart, i * 2, 0);
            store.record(Osc133::CommandFinished(Some((i % 2) as i32)), i * 2 + 1, 0);
        }
        assert_eq!(store.len(), MAX_COMMAND_MARKS);
        assert_eq!(store.marks().front().unwrap().prompt_line, 100);
        assert_eq!(store.marks().back().unwrap().prompt_line, 498);
    }

    #[test]
    fn target_command_jump_steps_and_clamps() {
        let mk = |line: i64| CommandMark {
            prompt_line: line,
            input_line: None,
            output_line: None,
            output_col: None,
            end_line: None,
            end_col: None,
            exit_code: Some(0),
            finished: true,
        };
        assert_eq!(target_command_jump(&[], 10, 20, 20, true), None);
        let marks = [mk(4), mk(10), mk(18)];
        // From viewport top 20 (bottom): prev -> 18 (offset 2), next -> clamps to 18 (offset 2).
        assert_eq!(target_command_jump(&marks, 20, 20, 20, true), Some(2));
        assert_eq!(target_command_jump(&marks, 20, 20, 20, false), Some(2));
        // From 18: prev -> 10 (offset 10), next -> clamps to 18 (offset 2).
        assert_eq!(target_command_jump(&marks, 18, 20, 20, true), Some(10));
        assert_eq!(target_command_jump(&marks, 18, 20, 20, false), Some(2));
        // From 4 (oldest): prev -> clamps to 4 (offset 16), next -> 10 (offset 10).
        assert_eq!(target_command_jump(&marks, 4, 20, 20, true), Some(16));
        assert_eq!(target_command_jump(&marks, 4, 20, 20, false), Some(10));
        // Clamped to history_size when mark is older than available scrollback.
        assert_eq!(target_command_jump(&marks, 4, 20, 12, true), Some(12));
    }
}
