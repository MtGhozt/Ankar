use super::osc::{
    advance_term_with_osc133, target_command_jump, AgentInfo, CommandMark, CommandMarks,
    Osc133StreamScanner, OscTap,
};
use super::search::{find_matches, GridHit, SearchScan, REGEX_MATCH_CAP};
use super::resize::{grid_size, hold_frame, ResizeDebouncer};
use super::theme::{indexed_256, TermColors};
use super::links::Osc8Span;
use alacritty_terminal::event::{Event, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::{Flags, Hyperlink};
use alacritty_terminal::term::search::RegexSearch;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{self, viewport_to_point, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color, CursorShape, CursorStyle, NamedColor, Rgb};
use egui::Context;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const MAX_SCROLLBACK: usize = 50_000;
// shortcut: viewport rows + 200, raise the tail if a hidden tab should keep a longer history
const HIDDEN_SCROLLBACK_TAIL: usize = 200;

fn term_config(
    scrollback_lines: usize,
    shape: CursorShape,
    blinking: bool,
    word_separators: &str,
) -> term::Config {
    term::Config {
        scrolling_history: scrollback_lines,
        default_cursor_style: CursorStyle { shape, blinking },
        semantic_escape_chars: word_separators.to_owned(),
        kitty_keyboard: true,
        ..term::Config::default()
    }
}

pub fn cursor_shape_from_config(pref: crate::config::CursorShapePref) -> CursorShape {
    match pref {
        crate::config::CursorShapePref::Block => CursorShape::Block,
        crate::config::CursorShapePref::Bar => CursorShape::Beam,
        crate::config::CursorShapePref::Underline => CursorShape::Underline,
    }
}

/// History lines kept above the viewport while a tab is off screen, never above the configured cap.
/// Raising the limit later does not bring back lines this cap already dropped.
pub(crate) fn hidden_history_limit(screen_lines: usize, configured: usize) -> usize {
    screen_lines
        .saturating_add(HIDDEN_SCROLLBACK_TAIL)
        .min(configured)
}

/// Plain-text lines from the grid tail (viewport + scrollback), at most `max` lines, each trimmed.
pub(crate) fn term_last_text_lines<T: EventListener>(term: &Term<T>, max: usize) -> Vec<String> {
    let grid = term.grid();
    let history = grid.total_lines().saturating_sub(grid.screen_lines());
    let top = -(history as i32);
    let bottom = grid.screen_lines() as i32;
    let mut lines = Vec::new();
    for line in top..bottom {
        let row = &grid[Line(line)];
        let mut text = String::new();
        for col in 0..grid.columns() {
            text.push(row[Column(col)].c);
        }
        lines.push(text.trim().to_string());
    }
    if lines.len() > max {
        lines.drain(0..lines.len().saturating_sub(max));
    }
    lines
}

fn scrollback_text_from_term<T: EventListener>(term: &Term<T>) -> String {
    let grid = term.grid();
    let columns = grid.columns();
    if columns == 0 {
        return String::new();
    }
    let alt_screen = term.mode().contains(TermMode::ALT_SCREEN);
    let top = if alt_screen {
        0
    } else {
        -(grid.total_lines().saturating_sub(grid.screen_lines()) as i32)
    };
    let mut text = String::new();
    let mut logical = String::new();
    let mut has_line = false;
    let mut last_nonempty_end = 0;
    for row_idx in top..grid.screen_lines() as i32 {
        let row = &grid[Line(row_idx)];
        for col in 0..columns {
            let cell = &row[Column(col)];
            if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                logical.push(cell.c);
            }
        }
        if !row[Column(columns - 1)].flags.contains(Flags::WRAPLINE) {
            append_scrollback_line(&mut text, &mut logical, &mut has_line, &mut last_nonempty_end);
        }
    }
    if !logical.is_empty() {
        append_scrollback_line(&mut text, &mut logical, &mut has_line, &mut last_nonempty_end);
    }
    text.truncate(last_nonempty_end);
    text
}

fn append_scrollback_line(
    text: &mut String,
    line: &mut String,
    has_line: &mut bool,
    last_nonempty_end: &mut usize,
) {
    line.truncate(line.trim_end_matches(' ').len());
    if *has_line {
        text.push('\n');
    }
    text.push_str(line);
    *has_line = true;
    if !line.is_empty() {
        *last_nonempty_end = text.len();
    }
    line.clear();
}

/// Extracts output text between a completed command's `C` and `D` marks, joining wrapped lines
/// and trimming trailing empty lines. Returns `None` if scrolled off or empty.
pub(crate) fn extract_command_output<T: EventListener>(
    term: &Term<T>,
    mark: &CommandMark,
) -> Option<String> {
    if !mark.finished {
        return None;
    }
    let raw_start = mark.output_line?;
    let raw_end = mark.end_line?;
    let grid = term.grid();
    let cols = grid.columns();
    if cols == 0 || raw_end < raw_start {
        return None;
    }
    let total = grid.total_scrolled();
    let min_abs = total + grid.topmost_line().0 as i64;
    let max_abs = total + grid.bottommost_line().0 as i64;
    if raw_end < min_abs || raw_start > max_abs {
        return None;
    }
    let start_abs = raw_start.max(min_abs);
    let end_abs = raw_end.min(max_abs);
    let start_col = if start_abs == raw_start {
        mark.output_col.unwrap_or(0).min(cols)
    } else {
        0
    };
    let end_col = if end_abs == raw_end {
        mark.end_col.unwrap_or(0).min(cols)
    } else {
        cols
    };

    let mut text = String::new();
    let mut logical = String::new();
    let mut has_line = false;
    let mut last_nonempty_end = 0;

    if start_abs == end_abs {
        let row = &grid[Line((start_abs - total) as i32)];
        for col in start_col..end_col {
            let cell = &row[Column(col)];
            if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                logical.push(cell.c);
            }
        }
        append_scrollback_line(&mut text, &mut logical, &mut has_line, &mut last_nonempty_end);
    } else {
        for abs_line in start_abs..end_abs {
            let row = &grid[Line((abs_line - total) as i32)];
            let c0 = if abs_line == start_abs { start_col } else { 0 };
            for col in c0..cols {
                let cell = &row[Column(col)];
                if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    logical.push(cell.c);
                }
            }
            if !row[Column(cols - 1)].flags.contains(Flags::WRAPLINE) {
                append_scrollback_line(&mut text, &mut logical, &mut has_line, &mut last_nonempty_end);
            }
        }
        if end_col > 0 {
            let row = &grid[Line((end_abs - total) as i32)];
            for col in 0..end_col {
                let cell = &row[Column(col)];
                if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    logical.push(cell.c);
                }
            }
            append_scrollback_line(&mut text, &mut logical, &mut has_line, &mut last_nonempty_end);
        } else if !logical.is_empty() {
            append_scrollback_line(&mut text, &mut logical, &mut has_line, &mut last_nonempty_end);
        }
    }

    text.truncate(last_nonempty_end);
    (!text.is_empty()).then_some(text)
}

pub(crate) fn child_exit_log_message(
    id: u64,
    title: &str,
    visible: bool,
    code: Option<i32>,
    uptime: Duration,
    tail: &[String],
) -> String {
    let tab = if visible { "visible" } else { "hidden" };
    let code_s = code.map(|c| c.to_string()).unwrap_or_else(|| "?".to_string());
    let secs = uptime.as_secs_f32();
    format!(
        "session exit id={id} title={title:?} tab={tab} code={code_s} uptime={secs:.1}s tail={tail:?}"
    )
}

fn log_session_child_exit(
    id: u64,
    started_at: Instant,
    visible: &Arc<AtomicBool>,
    activity: &Arc<Mutex<Option<String>>>,
    term: &Arc<FairMutex<Term<EventProxy>>>,
    code: Option<i32>,
) {
    let visible = visible.load(Ordering::Relaxed);
    let title = activity
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_default();
    let tail = term_last_text_lines(&*term.lock(), 20);
    let msg = child_exit_log_message(id, &title, visible, code, started_at.elapsed(), &tail);
    log::info!("{msg}");
}

fn apply_history_limit<T: EventListener>(
    term: &mut Term<T>,
    limit: usize,
    shape: CursorShape,
    blinking: bool,
    word_separators: &str,
) {
    // Caps primary scrollback (inactive on the alt screen) and the visible grid.
    // Dropped lines stay dropped; a higher limit only admits new output.
    term.set_options(term_config(limit, shape, blinking, word_separators));
    term.grid_mut().update_history(limit);
}

/// What `TerminalSession::resize` did this frame.
pub enum ResizeState {
    Idle,
    /// A new size is waiting for the debounce: repaint after it elapses.
    Pending,
    /// Grid and PTY were just resized together: repaint so the TUI's redraw shows up.
    Applied,
}

impl ResizeState {
    fn from_pending(pending: bool) -> Self {
        if pending {
            Self::Pending
        } else {
            Self::Idle
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CellMetrics {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct TerminalSize {
    /// Glyph cell size in pixels (float — used for cols/selection math).
    pub cell_width: f32,
    pub cell_height: f32,
    pub num_cols: u16,
    pub num_lines: u16,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self {
            cell_width: 8.0,
            cell_height: 16.0,
            num_cols: 80,
            num_lines: 24,
        }
    }
}

impl Dimensions for TerminalSize {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        self.num_lines as usize
    }

    fn columns(&self) -> usize {
        self.num_cols as usize
    }

    fn last_column(&self) -> Column {
        Column(self.num_cols as usize - 1)
    }

    fn bottommost_line(&self) -> Line {
        Line(self.num_lines as i32 - 1)
    }
}

impl From<TerminalSize> for WindowSize {
    fn from(size: TerminalSize) -> Self {
        Self {
            num_lines: size.num_lines,
            num_cols: size.num_cols,
            cell_width: size.cell_width.round().max(1.0) as u16,
            cell_height: size.cell_height.round().max(1.0) as u16,
        }
    }
}

/// One painted cell from the visible viewport (not full scrollback).
#[derive(Clone, Debug)]
pub struct VisibleCell {
    pub line: i32,
    pub col: u16,
    pub c: char,
    pub fg: Color,
    pub bg: Color,
    pub flags: Flags,
}

/// Visible OSC 133 command mark projected into the current viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleCommandMark {
    pub row: u16,
    pub exit_code: Option<i32>,
}

/// Reusable viewport snapshot — capacity ≈ cols×lines, cleared each sync.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub cells: Vec<VisibleCell>,
    pub osc8_links: Vec<Osc8Span>,
    pub command_marks: Vec<VisibleCommandMark>,
    pub cursor: Point,
    /// DECSCUSR shape; `Hidden` when DECTCEM is off.
    pub cursor_shape: CursorShape,
    /// DECSET / DECSCUSR blinking preference (steady when false).
    pub cursor_blinking: bool,
    /// OSC 12 override, if the app set one.
    pub cursor_color: Option<Rgb>,
    pub display_offset: usize,
    pub selection: Option<SelectionRange>,
    pub mode: TermMode,
    pub win32_input_mode: bool,
    pub size: TerminalSize,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            cells: Vec::new(),
            osc8_links: Vec::new(),
            command_marks: Vec::new(),
            cursor: Point::new(Line(0), Column(0)),
            cursor_shape: CursorShape::Hidden,
            cursor_blinking: true,
            cursor_color: None,
            display_offset: 0,
            selection: None,
            mode: TermMode::empty(),
            win32_input_mode: false,
            size: TerminalSize::default(),
        }
    }
}

fn collect_osc8_spans<T: EventListener>(term: &Term<T>, out: &mut Vec<Osc8Span>) {
    let grid = term.grid();
    let offset = grid.display_offset();
    if grid.columns() == 0 {
        return;
    }
    let mut next_group = 0u32;
    let mut previous_link: Option<(String, String, u32)> = None;
    let mut previous_wrapped = false;
    for row in 0..grid.screen_lines() {
        let point = viewport_to_point(offset, Point::new(row, Column(0)));
        let line = &grid[point.line];
        let continuation = if previous_wrapped {
            previous_link.as_ref().and_then(|(id, uri, group)| {
                line[Column(0)]
                    .hyperlink()
                    .filter(|link| link.id() == id && link.uri() == uri)
                    .map(|_| *group)
            })
        } else {
            None
        };
        let mut start = None;
        let mut active: Option<Hyperlink> = None;
        let mut active_group = None;
        for col in 0..grid.columns() {
            let next = line[Column(col)].hyperlink();
            let same = active
                .as_ref()
                .zip(next.as_ref())
                .is_some_and(|(a, b)| a.id() == b.id() && a.uri() == b.uri());
            if active.is_some() && !same {
                let link = active.take().unwrap();
                out.push(Osc8Span {
                    row: row as u16,
                    start_col: start.take().unwrap() as u16,
                    end_col: col as u16,
                    group: active_group.take().unwrap(),
                    id: link.id().to_owned(),
                    uri: link.uri().to_owned(),
                });
            }
            if active.is_none() {
                if let Some(link) = next {
                    start = Some(col);
                    active_group = Some(if col == 0 {
                        continuation.unwrap_or_else(|| {
                            let group = next_group;
                            next_group = next_group.wrapping_add(1);
                            group
                        })
                    } else {
                        let group = next_group;
                        next_group = next_group.wrapping_add(1);
                        group
                    });
                    active = Some(link);
                }
            }
        }
        if let Some(link) = active {
            out.push(Osc8Span {
                row: row as u16,
                start_col: start.unwrap() as u16,
                end_col: grid.columns() as u16,
                group: active_group.unwrap(),
                id: link.id().to_owned(),
                uri: link.uri().to_owned(),
            });
        }
        let last = &line[Column(grid.columns() - 1)];
        previous_wrapped = last.flags.contains(Flags::WRAPLINE);
        previous_link = last.hyperlink().and_then(|link| {
            out.last()
                .filter(|span| span.row == row as u16 && span.end_col == grid.columns() as u16)
                .map(|span| (link.id().to_owned(), link.uri().to_owned(), span.group))
        });
    }
}

/// Visible grid only (viewport rows, not scrollback). One text line, one background-run
/// line, and a `blocks:` note when the row uses block, powerline, or box-drawing chars.
pub fn format_visible_grid(snap: &Snapshot, colors: &TermColors) -> String {
    let cols = snap.size.num_cols as usize;
    let lines = snap.size.num_lines as usize;
    let offset = snap.display_offset as i32;
    let mut placed: Vec<Vec<Option<&VisibleCell>>> = vec![vec![None; cols]; lines];
    for cell in &snap.cells {
        let row = cell.line + offset;
        if row < 0 || row as usize >= lines {
            continue;
        }
        let col = cell.col as usize;
        if col < cols {
            placed[row as usize][col] = Some(cell);
        }
    }
    let default_bg = colors.resolve(Color::Named(NamedColor::Background));
    let mut out = String::new();
    for (r, row) in placed.iter().enumerate() {
        let mut text = String::new();
        let mut notes = Vec::new();
        let mut bgs = Vec::with_capacity(cols);
        let mut c = 0;
        while c < cols {
            let (ch, bg, span) = match row[c] {
                Some(cell) => {
                    let span = if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
                    (cell.c, colors.resolve(cell.bg), span)
                }
                None => (' ', default_bg, 1),
            };
            text.push(ch);
            if dump_note(ch) && !notes.contains(&ch) {
                notes.push(ch);
            }
            let rgb = (bg.r(), bg.g(), bg.b());
            bgs.push(rgb);
            for extra in 1..span {
                if c + extra < cols {
                    text.push(' ');
                    bgs.push(rgb);
                }
            }
            c += span.max(1);
        }
        let shown = text.trim_end();
        out.push_str(&format!("row {r}: {shown}\nbg"));
        let mut start = 0;
        for i in 1..=bgs.len() {
            if i == bgs.len() || bgs[i] != bgs[start] {
                let (rr, gg, bb) = bgs[start];
                out.push_str(&format!(" {start}-{} #{rr:02x}{gg:02x}{bb:02x}", i - 1));
                start = i;
            }
        }
        out.push('\n');
        if !notes.is_empty() {
            out.push_str("blocks:");
            for ch in notes {
                out.push_str(&format!(" U+{:04X}", ch as u32));
            }
            out.push('\n');
        }
    }
    out
}

fn dump_note(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{257F}' | '\u{2580}'..='\u{259F}' | '\u{E0B0}'..='\u{E0B7}')
}

/// `ANKAR_CELLDUMP=1` only. Returns the visible-grid text to write; `None` otherwise.
pub fn visible_grid_dump(session: &mut TerminalSession) -> Option<String> {
    if std::env::var("ANKAR_CELLDUMP").ok().as_deref() != Some("1") {
        return None;
    }
    let colors = session.colors.clone();
    Some(format_visible_grid(session.sync(), &colors))
}

type PtyThread = std::thread::JoinHandle<(
    EventLoop<OscTap<tty::Pty>, EventProxy>,
    alacritty_terminal::event_loop::State,
)>;

pub struct TerminalSession {
    term: Arc<FairMutex<Term<EventProxy>>>,
    size: TerminalSize,
    /// Debounces layout size changes; `size` above is the one applied to grid AND PTY.
    debounce: ResizeDebouncer,
    /// Next `resize` applies immediately (drag released, panel toggled).
    apply_now: bool,
    /// When `apply_size` last ran while a frame was on screen; `sync` keeps that frame until
    /// the app has redrawn (`resize::hold_frame`).
    applied_at: Option<Instant>,
    notifier: Notifier,
    // Keep subsequent typing (especially Enter) behind the PNG it belongs to.
    pending_pastes: VecDeque<(mpsc::Receiver<Vec<u8>>, Vec<u8>)>,
    snapshot: Snapshot,
    exited: Arc<AtomicBool>,
    last_output: Arc<Mutex<Instant>>,
    bell: Arc<AtomicBool>,
    bell_ui: Arc<AtomicBool>,
    visible: Arc<AtomicBool>,
    /// Latest absolute directory from OSC title (shell integration).
    cwd: Arc<Mutex<Option<PathBuf>>>,
    /// Working directory this pane was spawned in (footer fallback when OSC 7 goes quiet).
    launch_cwd: PathBuf,
    /// Latest non-cwd window title (agent activity).
    activity: Arc<Mutex<Option<String>>>,
    /// Latest OSC 7501 agent report (state / session id / title).
    agent: Arc<Mutex<AgentInfo>>,
    /// Bounded OSC 133 command marks indexed by monotonic grid line.
    command_marks: Arc<Mutex<CommandMarks>>,
    exit_code: Arc<Mutex<Option<i32>>>,
    /// Shared with the event thread so it can answer size queries (CSI 14/18 t).
    window_size: Arc<Mutex<WindowSize>>,
    /// OSC 52 copy waiting for the UI thread (the clipboard only works inside a frame).
    clipboard: Arc<Mutex<Option<String>>>,
    win32_input_mode: Arc<AtomicBool>,
    /// Win32 key presses sent to this pane, so stray releases stay out of the PTY.
    pressed_keys: std::collections::HashSet<egui::Key>,
    /// Numpad keys currently held, keyed by egui Key so releases retain numpad identity.
    pressed_numpad: std::collections::HashMap<egui::Key, super::bindings::NumpadKey>,
    /// Last cell/button reported for motion, so pixels inside one cell stay quiet.
    last_motion: Option<(u16, u16, u8)>,
    /// Process id of the shell (ConPTY child), root of the tree `procs` walks.
    shell_pid: Option<u32>,
    id: u64,
    pty_thread: Option<PtyThread>,
    /// When the user last sent Enter: work starts with a submitted command or prompt.
    last_submit: Option<Instant>,
    /// Unix epoch ms when the user last sent Enter (used for multi-tab `/new` disambiguation).
    last_submit_ms: Option<i64>,
    pending_session_reset: bool,
    session_reset_ms: Option<i64>,
    last_input: Instant,
    pub colors: TermColors,
    spawn_cursor_shape: crate::config::CursorShapePref,
    spawn_cursor_blink: bool,
    word_separators: String,
    scrollback_lines: usize,
    history_capped: bool,
    /// Program and args from `spawn`, so Enter can start the same process again.
    program: String,
    args: Vec<String>,
    /// Set when the user presses Enter on an exited pane; drained by `Workspace::restart_requested_panes`.
    restart_requested: bool,
    /// Set on the first PTY wakeup (the child printed something).
    pty_byte: Arc<AtomicBool>,
    spawned_at: Instant,
    /// Unix epoch ms when this pane spawned (fallback for `agent_started_ms`).
    spawned_ms: i64,
    /// Agent name while the launch loader should run. Cleared on first output or after 10 s.
    launch_label: Option<String>,
    /// Active IME composition text shown inline near the terminal cursor.
    ime_preedit: Option<ImePreedit>,
    quick_peek: crate::quick_peek::QuickPeekState,
    #[cfg(test)]
    sent_log: Option<Arc<Mutex<Vec<u8>>>>,
}

/// Active IME preedit state for one terminal pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImePreedit {
    pub text: String,
    pub active_range: Option<std::ops::Range<usize>>,
}

fn is_kitty_plain_enter(bytes: &[u8]) -> bool {
    let mut i = 0;
    while i + 4 <= bytes.len() {
        if bytes[i] == 0x1b && bytes[i + 1] == b'[' {
            let start = i + 2;
            if let Some(rel_end) = bytes[start..].iter().position(|&b| b == b'u') {
                let body = &bytes[start..start + rel_end];
                if let Ok(s) = std::str::from_utf8(body) {
                    let mut parts = s.split(';');
                    let key = parts.next().unwrap_or("");
                    let mods = parts.next();
                    let _text = parts.next();
                    let extra = parts.next();
                    let is_enter = key == "13" || key == "57414";
                    let plain_press = matches!(mods, None | Some("") | Some("1") | Some("1:1"));
                    if is_enter && plain_press && extra.is_none() {
                        return true;
                    }
                }
                i = start + rel_end + 1;
                continue;
            }
        }
        i += 1;
    }
    false
}

pub(crate) fn is_session_reset_prompt(line: &str) -> bool {
    let trimmed = line
        .trim()
        .trim_start_matches(|c: char| matches!(c, '>' | '❯' | '›' | '$' | '»' | ' ') || c.is_whitespace())
        .trim();
    trimmed.eq_ignore_ascii_case("/new") || trimmed.eq_ignore_ascii_case("/clear")
}

fn cursor_row_text(term: &Term<EventProxy>) -> String {
    let grid = term.grid();
    let line = grid.cursor.point.line;
    let row = &grid[line];
    let mut s = String::with_capacity(row.len());
    for cell in row.into_iter() {
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        s.push(cell.c);
    }
    s.trim_end().to_string()
}

pub(crate) fn is_submit_bytes(bytes: &[u8]) -> bool {
    const WIN32_ENTER_PRESS: &[u8] = b"\x1b[13;28;13;1;0;1_";
    const WIN32_NUMPAD_ENTER_PRESS: &[u8] = b"\x1b[13;28;13;1;256;1_";
    const DECKPAM_NUMPAD_ENTER: &[u8] = b"\x1bOM";
    bytes.contains(&b'\r')
        || bytes
            .windows(WIN32_ENTER_PRESS.len())
            .any(|w| w == WIN32_ENTER_PRESS)
        || bytes
            .windows(WIN32_NUMPAD_ENTER_PRESS.len())
            .any(|w| w == WIN32_NUMPAD_ENTER_PRESS)
        || bytes
            .windows(DECKPAM_NUMPAD_ENTER.len())
            .any(|w| w == DECKPAM_NUMPAD_ENTER)
        || is_kitty_plain_enter(bytes)
}

impl TerminalSession {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        id: u64,
        ctx: Context,
        program: &str,
        args: &[String],
        cwd: Option<PathBuf>,
        scrollback_lines: usize,
        cursor_shape: crate::config::CursorShapePref,
        cursor_blink: bool,
        accent: &str,
        shell_integration: bool,
    ) -> anyhow::Result<Self> {
        let mut env = crate::shell::child_environment();
        env.extend([
            ("TERM".to_owned(), "xterm-256color".to_owned()),
            ("COLORTERM".to_owned(), "truecolor".to_owned()),
            // Dark-background hint (foreground 15, background 0) for apps that cannot query it.
            ("COLORFGBG".to_owned(), "15;0".to_owned()),
            ("TERM_PROGRAM".to_owned(), "Ankar".to_owned()),
            ("TERM_PROGRAM_VERSION".to_owned(), env!("CARGO_PKG_VERSION").to_owned()),
            // Junie sends OSC 7501 state reports only with this set (or to terminals it knows).
            ("JUNIE_PROGRAM_STATUS".to_owned(), "on".to_owned()),
        ]);
        if crate::shell::environment_value(&env, "AGY_CLI_OSC7501").is_none() {
            env.insert("AGY_CLI_OSC7501".to_owned(), "on".to_owned());
        }
        // cmd has no prompt function. PROMPT is expanded by cmd.exe itself; ConPTY just
        // hosts the process, so `$E]9;9;$P` reaches the OSC scanner (and OSC 0 the title).
        if crate::shell::is_cmd_program(program) {
            let existing = crate::shell::environment_value(&env, "PROMPT").map(str::to_owned);
            env.insert(
                "PROMPT".to_owned(),
                crate::shell::cmd_prompt(existing.as_deref()),
            );
        } else if crate::shell::is_wsl_program(program) {
            let existing = crate::shell::environment_value(&env, "PROMPT_COMMAND").map(str::to_owned);
            env.insert(
                "PROMPT_COMMAND".to_owned(),
                crate::shell::wsl_prompt_command(existing.as_deref()),
            );
            let wslenv = crate::shell::environment_value(&env, "WSLENV").map(str::to_owned);
            env.insert(
                "WSLENV".to_owned(),
                crate::shell::wslenv_with_prompt(wslenv.as_deref()),
            );
        } else if crate::shell::is_git_bash_program(program) {
            let existing = crate::shell::environment_value(&env, "PROMPT_COMMAND").map(str::to_owned);
            env.insert(
                "PROMPT_COMMAND".to_owned(),
                crate::shell::wsl_prompt_command(existing.as_deref()),
            );
        }
        let effective_args = crate::shell::resolve_spawn_args(program, args, shell_integration);
        if shell_integration && crate::shell::is_interactive_powershell(program, args) {
            env.insert("ANKAR_SHELL_INTEGRATION".to_owned(), "1".to_owned());
        }
        let pty_config = tty::Options {
            shell: Some(tty::Shell::new(program.to_string(), effective_args)),
            working_directory: cwd.clone(),
            env,
            #[cfg(windows)]
            env_clear: true,
            ..tty::Options::default()
        };

        let history = scrollback_lines.min(MAX_SCROLLBACK);
        let shape = cursor_shape_from_config(cursor_shape);
        let word_separators = alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS.to_owned();
        let config = term_config(history, shape, cursor_blink, &word_separators);
        let terminal_size = TerminalSize::default();
        let pty = tty::new(&pty_config, terminal_size.into(), id)
            .map_err(|e| anyhow::anyhow!("failed to open PTY for {program}: {e}"))?;

        let agent = Arc::new(Mutex::new(AgentInfo::default()));
        let command_marks = Arc::new(Mutex::new(CommandMarks::default()));
        let launch_cwd = cwd
            .clone()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from(r"C:\"));
        let cwd_state = Arc::new(Mutex::new(cwd.clone()));
        let cwd_flag = cwd_state.clone();
        #[cfg(windows)]
        let shell_pid = pty.child_watcher().pid().map(|p| p.get());
        #[cfg(not(windows))]
        let shell_pid = None;
        let (event_sender, event_receiver) = mpsc::channel();
        // Queries alacritty_terminal ignores are answered from the raw-byte scanner, through
        // the same PtyWrite path as its own replies.
        let reply_sender = event_sender.clone();
        let win32_input_mode = Arc::new(AtomicBool::new(false));
        let pty = OscTap::new(
            pty,
            agent.clone(),
            cwd_state.clone(),
            Box::new(move |text| {
                let _ = reply_sender.send(Event::PtyWrite(text));
            }),
            win32_input_mode.clone(),
        );
        let event_proxy = EventProxy(event_sender);
        let term = Term::new(config, &terminal_size, event_proxy.clone());

        let term = Arc::new(FairMutex::new(term));
        let term_events = term.clone();
        let mut event_loop = EventLoop::new(term.clone(), event_proxy, pty, false, false)
            .map_err(|e| anyhow::anyhow!("failed to create PTY event loop: {e}"))?;
        let marks_hook = command_marks.clone();
        let mut osc133_scanner = Osc133StreamScanner::new();
        event_loop.set_advance_hook(Box::new(move |parser, term, bytes| {
            advance_term_with_osc133(&mut osc133_scanner, parser, term, &marks_hook, bytes);
        }));
        let notifier = Notifier(event_loop.channel());
        let pty_notifier = Notifier(event_loop.channel());
        let pty_thread = event_loop.spawn();

        let exited = Arc::new(AtomicBool::new(false));
        let exited_flag = exited.clone();
        let bell = Arc::new(AtomicBool::new(false));
        let bell_flag = bell.clone();
        let bell_ui = Arc::new(AtomicBool::new(false));
        let bell_ui_flag = bell_ui.clone();
        let last_output = Arc::new(Mutex::new(Instant::now()));
        let last_output_flag = last_output.clone();
        let pty_byte = Arc::new(AtomicBool::new(false));
        let pty_byte_flag = pty_byte.clone();
        let started_at = Instant::now();
        let visible = Arc::new(AtomicBool::new(true));
        let visible_flag = visible.clone();
        let activity_state = Arc::new(Mutex::new(None::<String>));
        let activity_flag = activity_state.clone();
        let exit_code_state = Arc::new(Mutex::new(None::<i32>));
        let exit_code_flag = exit_code_state.clone();
        let window_size = Arc::new(Mutex::new(WindowSize::from(terminal_size)));
        let window_size_flag = window_size.clone();
        let clipboard = Arc::new(Mutex::new(None::<String>));
        let clipboard_flag = clipboard.clone();
        let colors = TermColors::with_accent(accent);
        let query_colors = colors.clone();
        let reader = std::thread::Builder::new()
            .name(format!("ankar-pty-{id}"))
            .spawn(move || {
                while let Ok(event) = event_receiver.recv() {
                    match &event {
                        Event::Exit => {
                            let code = exit_code_flag.lock().ok().and_then(|g| *g);
                            log_session_child_exit(
                                id,
                                started_at,
                                &visible_flag,
                                &activity_flag,
                                &term_events,
                                code,
                            );
                            exited_flag.store(true, Ordering::SeqCst);
                            crate::window_watch::wake(&ctx);
                            break;
                        }
                        Event::ChildExit(status) => {
                            let code = status.code();
                            if let Some(c) = code {
                                if let Ok(mut g) = exit_code_flag.lock() {
                                    *g = Some(c);
                                }
                            }
                            log_session_child_exit(
                                id,
                                started_at,
                                &visible_flag,
                                &activity_flag,
                                &term_events,
                                code,
                            );
                            exited_flag.store(true, Ordering::SeqCst);
                            crate::window_watch::wake(&ctx);
                            break;
                        }
                        Event::PtyWrite(data) => {
                            log::debug!("pty reply: {data:?}");
                            pty_notifier.notify(data.as_bytes().to_vec());
                        }
                        Event::Bell => {
                            bell_flag.store(true, Ordering::SeqCst);
                            bell_ui_flag.store(true, Ordering::SeqCst);
                            if visible_flag.load(Ordering::Relaxed) {
                                crate::window_watch::wake(&ctx);
                            }
                        }
                        Event::Wakeup => {
                            pty_byte_flag.store(true, Ordering::Relaxed);
                            if let Ok(mut t) = last_output_flag.lock() {
                                *t = Instant::now();
                            }
                            if visible_flag.load(Ordering::Relaxed) {
                                crate::window_watch::wake_after(&ctx, Duration::from_millis(8));
                            }
                        }
                        Event::Title(t) => {
                            let t = super::safe::sanitize_osc_text(t, super::safe::TITLE_MAX);
                            if let Some(path) = parse_cwd_title(&t) {
                                if let Ok(mut guard) = cwd_flag.lock() {
                                    *guard = Some(path);
                                }
                            } else {
                                let trimmed = t.trim();
                                if !trimmed.is_empty() {
                                    if let Ok(mut guard) = activity_flag.lock() {
                                        *guard = Some(trimmed.to_string());
                                    }
                                }
                            }
                            crate::window_watch::wake(&ctx);
                        }
                        Event::ColorRequest(index, format) => {
                            // An OSC 12 query must answer with the colour the app set, not the default.
                            let set_cursor = (*index == NamedColor::Cursor as usize)
                                .then(|| term_events.lock().colors()[NamedColor::Cursor])
                                .flatten();
                            let reply =
                                query_color(&query_colors, *index, set_cursor).map(|rgb| format(rgb));
                            log::debug!("pty reply: color index={index} {reply:?}");
                            if let Some(reply) = reply {
                                pty_notifier.notify(reply.into_bytes());
                            }
                        }
                        Event::TextAreaSizeRequest(format) => {
                            let size = window_size_flag.lock().ok().map(|g| *g);
                            if let Some(size) = size {
                                let reply = format(size);
                                log::debug!("pty reply: text area {reply:?}");
                                pty_notifier.notify(reply.into_bytes());
                            }
                        }
                        Event::ClipboardStore(_, text) => {
                            if text.len() <= super::safe::OSC52_MAX {
                                if let Ok(mut g) = clipboard_flag.lock() {
                                    *g = Some(text.clone());
                                }
                            } else {
                                log::debug!("osc52 store dropped ({} bytes)", text.len());
                            }
                            crate::window_watch::wake(&ctx);
                        }
                        // OSC 52 paste is ignored on purpose: no program may read the clipboard.
                        Event::ClipboardLoad(..) => {
                            log::debug!("osc52 load denied");
                        }
                        _ => {
                            if visible_flag.load(Ordering::Relaxed) {
                                crate::window_watch::wake_after(&ctx, Duration::from_millis(8));
                            }
                        }
                    }
                }
            });
        if let Err(e) = reader {
            handoff_conpty_teardown(
                id,
                shell_pid,
                notifier.0.clone(),
                pty_thread,
                false,
            );
            return Err(e.into());
        }

        let live = LIVE_CONPTY.fetch_add(1, Ordering::Relaxed) + 1;
        log::debug!("conpty spawn id={id} live={live}");
        #[cfg(debug_assertions)]
        {
            static FIRST: AtomicBool = AtomicBool::new(false);
            if !FIRST.swap(true, Ordering::Relaxed) {
                crate::procs::memlog("first pty");
            }
        }
        Ok(Self {
            term,
            size: terminal_size,
            debounce: ResizeDebouncer::default(),
            apply_now: false,
            applied_at: None,
            notifier,
            pending_pastes: VecDeque::new(),
            snapshot: Snapshot::default(),
            exited,
            last_output,
            bell,
            bell_ui,
            visible,
            cwd: cwd_state,
            launch_cwd,
            activity: activity_state,
            agent,
            command_marks,
            exit_code: exit_code_state,
            window_size,
            clipboard,
            win32_input_mode,
            pressed_keys: Default::default(),
            pressed_numpad: Default::default(),
            last_motion: None,
            shell_pid,
            id,
            pty_thread: Some(pty_thread),
            last_submit: None,
            last_submit_ms: None,
            pending_session_reset: false,
            session_reset_ms: None,
            last_input: Instant::now(),
            colors,
            spawn_cursor_shape: cursor_shape,
            spawn_cursor_blink: cursor_blink,
            word_separators,
            scrollback_lines: history,
            history_capped: false,
            program: program.to_string(),
            args: args.to_vec(),
            restart_requested: false,
            pty_byte,
            spawned_at: started_at,
            spawned_ms: jiff::Timestamp::now().as_millisecond(),
            launch_label: None,
            ime_preedit: None,
            quick_peek: crate::quick_peek::QuickPeekState::default(),
            #[cfg(test)]
            sent_log: None,
        })
    }

    /// This pane is an agent launch: show the loader until the PTY prints.
    pub fn mark_launch(&mut self, name: &str) {
        self.launch_label = Some(name.to_string());
    }

    /// Name to show in the launch loader, if it should still be on screen.
    pub fn launch_loader(&mut self) -> Option<String> {
        let name = self.launch_label.clone()?;
        let age = self.spawned_at.elapsed().as_secs_f32();
        let saw = self.pty_byte.load(Ordering::Relaxed);
        if crate::ui_theme::motion::loader_visible(saw, age) {
            Some(name)
        } else {
            self.launch_label = None;
            None
        }
    }

    /// Flag this exited pane to be respawned asynchronously on the next frame with live config.
    pub fn request_restart(&mut self) {
        self.restart_requested = true;
    }

    pub fn take_restart_request(&mut self) -> bool {
        std::mem::take(&mut self.restart_requested)
    }

    pub fn args(&self) -> &[String] {
        &self.args
    }

    #[cfg(test)]
    pub(crate) fn spawn_cursor_shape(&self) -> crate::config::CursorShapePref {
        self.spawn_cursor_shape
    }

    pub fn last_submit(&self) -> Option<Instant> {
        self.last_submit
    }

    pub fn last_submit_ms(&self) -> Option<i64> {
        self.last_submit_ms
    }

    pub fn spawned_ms(&self) -> i64 {
        self.spawned_ms
    }

    pub fn shell_pid(&self) -> Option<u32> {
        self.shell_pid
    }

    /// Text an app copied via OSC 52 since the last call.
    pub fn take_clipboard(&self) -> Option<String> {
        self.clipboard.lock().ok().and_then(|mut g| g.take())
    }

    pub fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::SeqCst);
    }

    /// Drop viewport cells for background tabs and cap scrollback to the last screen plus a short tail.
    pub fn release_snapshot(&mut self) {
        self.snapshot.cells.clear();
        self.snapshot.cells.shrink_to(0);
        self.snapshot.osc8_links.clear();
        self.snapshot.osc8_links.shrink_to(0);
        self.snapshot.command_marks.clear();
        self.snapshot.command_marks.shrink_to(0);
        self.cap_hidden_scrollback();
    }

    fn cap_hidden_scrollback(&mut self) {
        if self.history_capped {
            return;
        }
        let cap = hidden_history_limit(self.size.num_lines as usize, self.scrollback_lines);
        if cap >= self.scrollback_lines {
            return;
        }
        let mut term = self.term.lock();
        let history = term.grid().total_lines().saturating_sub(term.grid().screen_lines());
        self.history_capped = true;
        if history > cap {
            log::info!(
                "session {} hidden scrollback trimmed: limit {} -> {}",
                self.id,
                self.scrollback_lines,
                cap
            );
        }
        apply_history_limit(
            &mut term,
            cap,
            cursor_shape_from_config(self.spawn_cursor_shape),
            self.spawn_cursor_blink,
            &self.word_separators,
        );
        let min_abs = term.grid().total_scrolled() - term.grid().history_size() as i64;
        if let Ok(mut marks) = self.command_marks.lock() {
            marks.evict_before(min_abs);
        }
    }

    /// Configured scrollback for new output. Lines the hidden cap already dropped stay dropped.
    pub fn restore_scrollback(&mut self) {
        if !self.history_capped {
            return;
        }
        self.history_capped = false;
        apply_history_limit(
            &mut self.term.lock(),
            self.scrollback_lines,
            cursor_shape_from_config(self.spawn_cursor_shape),
            self.spawn_cursor_blink,
            &self.word_separators,
        );
    }

    pub fn sync_word_separators(&mut self, separators: &str) {
        if self.word_separators == separators {
            return;
        }
        self.word_separators = separators.to_owned();
        let limit = if self.history_capped {
            hidden_history_limit(self.size.num_lines as usize, self.scrollback_lines)
        } else {
            self.scrollback_lines
        };
        let shape = cursor_shape_from_config(self.spawn_cursor_shape);
        self.term.lock().set_options(term_config(
            limit,
            shape,
            self.spawn_cursor_blink,
            &self.word_separators,
        ));
    }

    pub fn sync_cursor_style(&mut self, shape: crate::config::CursorShapePref, blink: bool) {
        if self.spawn_cursor_shape == shape && self.spawn_cursor_blink == blink {
            return;
        }
        self.spawn_cursor_shape = shape;
        self.spawn_cursor_blink = blink;
        let limit = if self.history_capped {
            hidden_history_limit(self.size.num_lines as usize, self.scrollback_lines)
        } else {
            self.scrollback_lines
        };
        self.term.lock().set_options(term_config(
            limit,
            cursor_shape_from_config(shape),
            blink,
            &self.word_separators,
        ));
    }

    pub fn is_exited(&self) -> bool {
        self.exited.load(Ordering::SeqCst)
    }

    /// Returns true once if a BEL was received since the last call.
    pub fn saw_bell(&self) -> bool {
        self.bell.swap(false, Ordering::SeqCst)
    }

    /// Separate UI bell flag so status tracking never steals visual/sound bells from the view.
    pub fn take_bell_for_ui(&self) -> bool {
        self.bell_ui.swap(false, Ordering::SeqCst)
    }

    pub fn cwd(&self) -> Option<PathBuf> {
        self.cwd.lock().ok().and_then(|g| g.clone())
    }

    pub fn launch_cwd(&self) -> &Path {
        &self.launch_cwd
    }

    pub fn program(&self) -> &str {
        &self.program
    }

    pub fn activity(&self) -> Option<String> {
        self.activity.lock().ok().and_then(|g| g.clone())
    }

    pub fn agent(&self) -> AgentInfo {
        self.agent.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Forget OSC `9;4` progress, so a missed "cleared" cannot keep the tab Working.
    pub fn clear_progress(&self) {
        if let Ok(mut g) = self.agent.lock() {
            g.progress = None;
        }
    }

    /// Track the live Windows agent PID for this pane, clearing stale state on exit/change.
    /// Returns `true` when a previously tracked agent exited or swapped to another PID.
    pub fn sync_agent_process(
        &self,
        agent: Option<(&str, u32)>,
        started_ms: impl FnOnce(u32) -> Option<i64>,
        subtree_pids: Vec<u32>,
    ) -> bool {
        let Ok(mut g) = self.agent.lock() else {
            return false;
        };
        let prev = g.agent_pid;
        let next = agent.map(|(_, pid)| pid);
        let changed = prev.is_some() && next != prev;
        super::osc::sync_agent_pid(&mut g, next);
        if let Some((name, pid)) = agent {
            if g.agent_name.as_deref() != Some(name) {
                g.agent_name = Some(name.to_string());
            }
            if prev != Some(pid) || g.agent_started_ms.is_none() {
                g.agent_started_ms = started_ms(pid);
            }
        }
        g.subtree_pids = subtree_pids;
        changed
    }

    pub fn set_resolved_session_id(&self, id: Option<String>) {
        if let Ok(mut g) = self.agent.lock() {
            g.resolved_session_id = id;
        }
    }

    pub fn clear_agent_session_report(&self) {
        if let Ok(mut g) = self.agent.lock() {
            g.session_id = None;
            g.title = None;
            g.resolved_session_id = None;
        }
    }

    pub fn take_session_reset(&mut self) -> bool {
        std::mem::take(&mut self.pending_session_reset)
    }

    pub fn session_reset_ms(&self) -> Option<i64> {
        self.session_reset_ms
    }

    /// OSC 9 / 777 body, once. Already stripped of control characters.
    pub fn take_notice(&self) -> Option<String> {
        self.agent.lock().ok().and_then(|mut g| g.notice.take())
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code.lock().ok().and_then(|g| *g)
    }

    pub(super) fn queue_image_paste(
        &mut self,
        ctx: Context,
        encode: impl FnOnce(&str) -> Vec<u8> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let program = self.program.clone();
        self.pending_pastes.push_back((rx, Vec::new()));
        std::thread::spawn(move || {
            let _ = tx.send(encode(&program));
            ctx.request_repaint();
        });
    }

    pub(super) fn flush_image_pastes(&mut self) {
        while let Some((rx, _)) = self.pending_pastes.front() {
            let mut paste = match rx.try_recv() {
                Ok(bytes) => bytes,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => Vec::new(),
            };
            let (_, typed) = self.pending_pastes.pop_front().unwrap();
            paste.extend(typed);
            self.write_now(paste);
        }
    }

    pub fn write(&mut self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        if let Some((_, typed)) = self.pending_pastes.back_mut() {
            typed.extend(bytes);
        } else {
            self.write_now(bytes);
        }
    }

    /// Sends bytes to the PTY without clearing selection or scrolling (releases, modifier keys).
    pub fn write_keep_selection(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if let Some((_, typed)) = self.pending_pastes.back_mut() {
            typed.extend(bytes);
        } else {
            #[cfg(test)]
            if let Some(log) = &self.sent_log {
                if let Ok(mut g) = log.lock() {
                    g.extend_from_slice(&bytes);
                }
            }
            self.notifier.notify(bytes);
        }
    }

    /// A win32 key record. Releases keep the selection, scroll position and idle time.
    pub fn write_key(&mut self, key: egui::Key, pressed: bool, bytes: Vec<u8>) {
        if !super::bindings::admit_win32_key(&mut self.pressed_keys, key, pressed, &bytes) {
            return;
        }
        if pressed {
            self.write(bytes);
        } else if let Some((_, typed)) = self.pending_pastes.back_mut() {
            typed.extend(bytes);
        } else {
            #[cfg(test)]
            if let Some(log) = &self.sent_log {
                if let Ok(mut g) = log.lock() {
                    g.extend_from_slice(&bytes);
                }
            }
            self.notifier.notify(bytes);
        }
    }

    pub fn clear_pressed_keys(&mut self) {
        self.pressed_keys.clear();
        self.pressed_numpad.clear();
    }

    pub fn remember_numpad_press(&mut self, key: egui::Key, np: super::bindings::NumpadKey) {
        self.pressed_numpad.insert(key, np);
    }

    pub fn take_numpad_release(&mut self, key: egui::Key) -> Option<super::bindings::NumpadKey> {
        self.pressed_numpad.remove(&key)
    }

    pub fn ime_preedit(&self) -> Option<&ImePreedit> {
        self.ime_preedit.as_ref()
    }

    pub fn set_ime_preedit(&mut self, preedit: Option<ImePreedit>) {
        self.ime_preedit = preedit;
    }

    pub fn clear_ime_preedit(&mut self) {
        self.ime_preedit = None;
    }

    pub fn quick_peek(&self) -> &crate::quick_peek::QuickPeekState {
        &self.quick_peek
    }

    pub fn quick_peek_mut(&mut self) -> &mut crate::quick_peek::QuickPeekState {
        &mut self.quick_peek
    }

    fn write_now(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.last_input = Instant::now();
        if is_submit_bytes(&bytes) {
            let now_ms = jiff::Timestamp::now().as_millisecond();
            self.last_submit = Some(Instant::now());
            self.last_submit_ms = Some(now_ms);
            let line = {
                let term = self.term.lock();
                cursor_row_text(&term)
            };
            if is_session_reset_prompt(&line) {
                self.pending_session_reset = true;
                self.session_reset_ms = Some(now_ms);
            }
        }
        #[cfg(test)]
        if let Some(log) = &self.sent_log {
            if let Ok(mut g) = log.lock() {
                g.extend_from_slice(&bytes);
            }
        }
        self.notifier.notify(bytes);
        let mut term = self.term.lock();
        term.selection = None;
        term.scroll_display(Scroll::Bottom);
    }

    pub fn scroll(&mut self, lines: i32) {
        let mut term = self.term.lock();
        if lines == 0 {
            return;
        }
        term.scroll_display(Scroll::Delta(lines));
    }

    /// Follows the layout size. While it is still changing the old grid keeps being painted
    /// (clipped / background-padded by the view); `apply_size` runs once it is stable.
    /// alacritty_terminal only reflows the primary grid (`grid.resize(!ALT_SCREEN, ..)`), so on
    /// the alternate screen a resize just changes the dimensions — no rewrapped rows, no old
    /// frames pushed into scrollback.
    pub fn grid(&self) -> (u16, u16) {
        (self.size.num_cols, self.size.num_lines)
    }

    pub fn resize(&mut self, pixel_w: f32, pixel_h: f32, metrics: CellMetrics) -> ResizeState {
        if super::resize::layout_held() {
            return ResizeState::from_pending(self.debounce.is_pending());
        }
        let Some((cols, lines)) =
            grid_size(pixel_w, pixel_h, metrics.width, metrics.height)
        else {
            return ResizeState::from_pending(self.debounce.is_pending());
        };
        let cell_w = metrics.width.max(1.0);
        let cell_h = metrics.height.max(1.0);
        let grows = self
            .debounce
            .applied()
            .is_some_and(|(c, l)| cols > c || lines > l);
        let immediate = std::mem::take(&mut self.apply_now) || grows;
        if let Some((cols, lines)) = self.debounce.update((cols, lines), Instant::now(), immediate) {
            self.apply_size(cols, lines, cell_w, cell_h);
            return ResizeState::Applied;
        }
        ResizeState::from_pending(self.debounce.is_pending())
    }

    /// Skip the debounce on the next `resize` (drag released, panel shown/hidden).
    pub fn apply_next_resize_now(&mut self) {
        self.apply_now = true;
    }

    /// The only place that changes the size: grid first, then the PTY, so they never differ.
    fn apply_size(&mut self, cols: u16, lines: u16, cell_w: f32, cell_h: f32) {
        self.size = TerminalSize {
            cell_width: cell_w,
            cell_height: cell_h,
            num_cols: cols,
            num_lines: lines,
        };
        if let Ok(mut g) = self.window_size.lock() {
            *g = self.size.into();
        }
        self.term.lock().resize(TermSize::new(cols as usize, lines as usize));
        self.notifier.on_resize(self.size.into());
        if !self.snapshot.cells.is_empty() {
            self.applied_at = Some(Instant::now());
        }
    }

    /// True while `sync` is still returning the pre-resize frame; repaint soon.
    pub fn holding_frame(&self) -> bool {
        self.applied_at.is_some()
    }

    pub fn sync(&mut self) -> &Snapshot {
        if !self.visible.load(Ordering::Relaxed) {
            self.applied_at = None;
            self.release_snapshot();
            return &self.snapshot;
        }
        if let Some(applied_at) = self.applied_at {
            let last_output = self.last_output.lock().map(|t| *t).unwrap_or(applied_at);
            if hold_frame(Instant::now(), applied_at, last_output) {
                self.snapshot.size = self.size;
                return &self.snapshot;
            }
            self.applied_at = None;
        }

        let term = self.term.lock();
        let content = term.renderable_content();
        let capacity = (self.size.num_cols as usize).saturating_mul(self.size.num_lines as usize);
        self.snapshot.cells.clear();
        self.snapshot.osc8_links.clear();
        if self.snapshot.cells.capacity() < capacity {
            self.snapshot
                .cells
                .reserve(capacity - self.snapshot.cells.capacity());
        }

        let selection = content.selection;
        collect_osc8_spans(&term, &mut self.snapshot.osc8_links);
        self.snapshot.command_marks.clear();
        if !content.mode.contains(TermMode::ALT_SCREEN) {
            let grid = term.grid();
            let total = grid.total_scrolled();
            let min_abs = total - grid.history_size() as i64;
            let screen_lines = grid.screen_lines() as i64;
            let offset = content.display_offset as i64;
            if let Ok(mut marks) = self.command_marks.lock() {
                marks.sync_clear_epoch(term.mark_clear_epoch());
                marks.evict_before(min_abs);
                for m in marks.marks() {
                    let row = (m.prompt_line - total) + offset;
                    if (0..screen_lines).contains(&row) {
                        self.snapshot.command_marks.push(VisibleCommandMark {
                            row: row as u16,
                            exit_code: m.exit_code,
                        });
                    }
                }
            }
        }
        for indexed in content.display_iter {
            let flags = indexed.flags;
            if flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let selected = selection.is_some_and(|r| r.contains(indexed.point));
            if is_default_skip(indexed.c, indexed.fg, indexed.bg, flags, selected) {
                continue;
            }
            self.snapshot.cells.push(VisibleCell {
                line: indexed.point.line.0,
                col: indexed.point.column.0 as u16,
                c: indexed.c,
                fg: indexed.fg,
                bg: indexed.bg,
                flags,
            });
        }

        self.snapshot.cursor = content.cursor.point;
        self.snapshot.cursor_shape = content.cursor.shape;
        self.snapshot.cursor_blinking = term.cursor_style().blinking;
        self.snapshot.cursor_color = content.colors[NamedColor::Cursor];
        self.snapshot.display_offset = content.display_offset;
        self.snapshot.selection = selection;
        self.snapshot.mode = content.mode;
        self.snapshot.win32_input_mode = self.win32_input_mode.load(Ordering::Relaxed);
        self.snapshot.size = self.size;
        &self.snapshot
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn start_selection(&mut self, x: f32, y: f32, ty: SelectionType) {
        let mut term = self.term.lock();
        let point = selection_point(x, y, &self.size, term.grid().display_offset());
        term.selection = Some(Selection::new(ty, point, side_for(x, &self.size)));
    }

    pub fn update_selection(&mut self, x: f32, y: f32) {
        let mut term = self.term.lock();
        let display_offset = term.grid().display_offset();
        if let Some(ref mut selection) = term.selection {
            let point = selection_point(x, y, &self.size, display_offset);
            selection.update(point, side_for(x, &self.size));
        }
    }

    pub fn clear_selection(&mut self) {
        let mut term = self.term.lock();
        term.selection = None;
    }

    pub fn has_selection(&self) -> bool {
        let term = self.term.lock();
        term.selection
            .as_ref()
            .and_then(|s| s.to_range(&term))
            .is_some()
    }

    pub fn selected_text(&self) -> String {
        let term = self.term.lock();
        term.selection_to_string().unwrap_or_default()
    }

    pub fn scrollback_text(&self) -> String {
        scrollback_text_from_term(&self.term.lock())
    }

    /// One viewport row, one char per column. Wide-char spacers are spaces so a column is a char index.
    pub(crate) fn viewport_row(&self, row: u16) -> String {
        if self.size.num_lines == 0 || row >= self.size.num_lines {
            return String::new();
        }
        let term = self.term.lock();
        let grid = term.grid();
        let point = viewport_to_point(
            grid.display_offset(),
            Point::new(row as usize, Column(0)),
        );
        let line = &grid[point.line];
        let mut out = String::with_capacity(grid.columns());
        for col in 0..grid.columns() {
            let cell = &line[Column(col)];
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                out.push(' ');
            } else {
                out.push(cell.c);
            }
        }
        out
    }

    /// Visible viewport rows as `(text, wrapped)`, never scrollback.
    /// `text` has one char per column (wide-char spacers as spaces).
    pub(crate) fn viewport_rows(&self) -> Vec<(String, bool)> {
        let term = self.term.lock();
        let grid = term.grid();
        let lines = grid.screen_lines();
        let cols = grid.columns();
        if lines == 0 || cols == 0 {
            return Vec::new();
        }
        let offset = grid.display_offset();
        let mut rows = Vec::with_capacity(lines);
        for row in 0..lines {
            let point = viewport_to_point(offset, Point::new(row, Column(0)));
            let line = &grid[point.line];
            let mut text = String::with_capacity(cols);
            for col in 0..cols {
                let cell = &line[Column(col)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    text.push(' ');
                } else {
                    text.push(cell.c);
                }
            }
            let wrapped = line[Column(cols - 1)].flags.contains(Flags::WRAPLINE);
            rows.push((text, wrapped));
        }
        rows
    }

    pub(crate) fn display_offset(&self) -> usize {
        self.term.lock().grid().display_offset()
    }

    /// Cell under local pixel coords (0-based). Used for mouse reporting.
    pub fn cell_at(&self, x: f32, y: f32) -> (u16, u16) {
        let col = ((x / self.size.cell_width).floor() as i32)
            .clamp(0, self.size.num_cols as i32 - 1) as u16;
        let row = ((y / self.size.cell_height).floor() as i32)
            .clamp(0, self.size.num_lines as i32 - 1) as u16;
        (col, row)
    }

    pub fn report_mouse(
        &mut self,
        button: u8,
        col: u16,
        row: u16,
        pressed: bool,
        motion: bool,
        modifiers: u8,
    ) {
        let key = (col, row, button | modifiers | if motion { 32 } else { 0 });
        if motion {
            // Motion is only useful when the cell changes; pixel jitter inside one
            // cell would otherwise flood the PTY.
            if self.last_motion == Some(key) {
                return;
            }
            self.last_motion = Some(key);
        } else {
            self.last_motion = None;
        }
        if let Some(bytes) = mouse_sequence(
            self.snapshot.mode,
            button,
            col,
            row,
            pressed,
            motion,
            modifiers,
        ) {
            #[cfg(test)]
            if let Some(log) = &self.sent_log {
                if let Ok(mut g) = log.lock() {
                    g.extend_from_slice(&bytes);
                }
            }
            self.notifier.notify(bytes);
        }
    }

    /// Forget the last motion cell (pointer left the pane).
    pub fn clear_mouse_motion(&mut self) {
        self.last_motion = None;
    }

    pub fn idle_for(&self) -> Duration {
        self.last_output
            .lock()
            .map(|t| t.elapsed())
            .unwrap_or(Duration::ZERO)
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn last_output_at(&self) -> Instant {
        self.last_output
            .lock()
            .map(|t| *t)
            .unwrap_or_else(|_| Instant::now())
    }

    pub fn cursor_activity_at(&self) -> Instant {
        self.last_input.max(self.last_output_at())
    }

    /// Move the viewport so `grid_line` sits on the centre row, or as close as the
    /// scrollback allows. Display offset only — this does not resize the PTY.
    pub fn scroll_line_centered(&mut self, grid_line: i32) {
        let screen = self.size.num_lines as i32;
        let mut term = self.term.lock();
        let history = term.grid().history_size() as i32;
        let target = (screen / 2 - grid_line).clamp(0, history.max(0));
        let delta = target - term.grid().display_offset() as i32;
        if delta != 0 {
            term.scroll_display(Scroll::Delta(delta));
        }
    }

    pub fn has_command_marks(&self) -> bool {
        let term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return false;
        }
        let grid = term.grid();
        let min_abs = grid.total_scrolled() - grid.history_size() as i64;
        self.command_marks
            .lock()
            .is_ok_and(|mut marks| {
                marks.sync_clear_epoch(term.mark_clear_epoch());
                marks.evict_before(min_abs);
                !marks.is_empty()
            })
    }

    pub fn has_copyable_command_output(&self) -> bool {
        let term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return false;
        }
        let grid = term.grid();
        let total = grid.total_scrolled();
        let min_abs = total + grid.topmost_line().0 as i64;
        let max_abs = total + grid.bottommost_line().0 as i64;
        self.command_marks.lock().is_ok_and(|mut marks| {
            marks.sync_clear_epoch(term.mark_clear_epoch());
            marks.evict_before(min_abs);
            marks.marks().iter().rev().any(|m| {
                m.finished
                    && m.output_line
                        .zip(m.end_line)
                        .is_some_and(|(s, e)| e >= s && e >= min_abs && s <= max_abs)
            })
        })
    }

    /// Jumps the viewport to the previous (`prev = true`) or next OSC 133 command prompt.
    pub fn jump_command(&mut self, prev: bool) -> bool {
        let mut term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return false;
        }
        let total = term.grid().total_scrolled();
        let history = term.grid().history_size();
        let min_abs = total - history as i64;
        let viewport_top_abs = total - term.grid().display_offset() as i64;
        let target = {
            let Ok(mut marks) = self.command_marks.lock() else {
                return false;
            };
            marks.sync_clear_epoch(term.mark_clear_epoch());
            marks.evict_before(min_abs);
            let slice: Vec<CommandMark> = marks.marks().iter().copied().collect();
            target_command_jump(&slice, viewport_top_abs, total, history, prev)
        };
        let Some(target_offset) = target else {
            return false;
        };
        let delta = target_offset as i32 - term.grid().display_offset() as i32;
        if delta != 0 {
            term.scroll_display(Scroll::Delta(delta));
        }
        true
    }

    /// Returns the trimmed output text between the most recent completed command's C and D marks.
    pub fn last_command_output(&self) -> Option<String> {
        let term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let min_abs = term.grid().total_scrolled() - term.grid().history_size() as i64;
        let mark = {
            let mut marks = self.command_marks.lock().ok()?;
            marks.sync_clear_epoch(term.mark_clear_epoch());
            marks.evict_before(min_abs);
            marks
                .marks()
                .iter()
                .rev()
                .copied()
                .find(|m| m.finished && m.output_line.is_some() && m.end_line.is_some())?
        };
        extract_command_output(&term, &mark)
    }

    /// Match positions in the grid already held by this session. The line strings
    /// exist only for literal scans and are dropped before returning.
    pub(crate) fn search_scan(
        &self,
        query: &str,
        case_sensitive: bool,
        use_regex: bool,
    ) -> SearchScan {
        if query.is_empty() {
            return SearchScan::default();
        }
        let term = self.term.lock();
        scan_term(&term, query, case_sensitive, use_regex)
    }
}

fn scan_term<T>(
    term: &Term<T>,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
) -> SearchScan {
    if query.is_empty() {
        return SearchScan::default();
    }
    if use_regex {
        return scan_term_regex(term, query, case_sensitive);
    }
    let grid = term.grid();
    let top = grid.topmost_line().0;
    let bottom = grid.bottommost_line().0;
    let mut owned = Vec::with_capacity((bottom - top + 1).max(0) as usize);
    for line in top..=bottom {
        owned.push(row_text(grid, line));
    }
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let matches = find_matches(&refs, query, case_sensitive)
        .into_iter()
        .map(|spans| {
            spans
                .into_iter()
                .map(|span| {
                    let line = top + span.line as i32;
                    GridHit {
                        line,
                        start_col: col_of_char(grid, line, span.start),
                        end_col: col_of_char(grid, line, span.end),
                    }
                })
                .collect()
        })
        .collect();
    SearchScan {
        matches,
        invalid: false,
        capped: false,
    }
}

fn scan_term_regex<T>(term: &Term<T>, query: &str, case_sensitive: bool) -> SearchScan {
    // `m` keeps the unanchored prefix DFA alive on `^...` across lines; `i`/`-i` overrides smart-case.
    let pattern = if case_sensitive {
        format!("(?m-i){query}")
    } else {
        format!("(?mi){query}")
    };
    let Ok(mut regex) = RegexSearch::new(&pattern) else {
        return SearchScan {
            matches: Vec::new(),
            invalid: true,
            capped: false,
        };
    };
    let grid = term.grid();
    let cols = grid.columns();
    let top = grid.topmost_line();
    let bottom = grid.bottommost_line();
    if cols == 0 || top > bottom {
        return SearchScan::default();
    }

    let mut origin = Point::new(top, Column(0));
    let mut prev_end: Option<Point> = None;
    let mut matches = Vec::new();
    let mut capped = false;

    while let Some(m) = term.search_next(&mut regex, origin, Direction::Right, Side::Left, None) {
        let start = *m.start();
        let end = *m.end();
        if end < start || start.line < top {
            break;
        }
        if let Some(prev) = prev_end {
            if start <= prev {
                break;
            }
        }

        let mut end_col_inc = end.column.0;
        if end_col_inc + 1 < cols && grid[end].flags.contains(Flags::WIDE_CHAR) {
            end_col_inc += 1;
        }
        let effective_end = Point::new(end.line, Column(end_col_inc));

        let spans = match_to_grid_hits(grid, start, effective_end);
        if !spans.is_empty() {
            matches.push(spans);
            if matches.len() >= REGEX_MATCH_CAP {
                capped = true;
                break;
            }
        }

        prev_end = Some(effective_end);
        if end_col_inc + 1 < cols {
            origin = Point::new(effective_end.line, Column(end_col_inc + 1));
        } else if effective_end.line < bottom {
            origin = Point::new(effective_end.line + 1, Column(0));
        } else {
            break;
        }
    }

    SearchScan {
        matches,
        invalid: false,
        capped,
    }
}

fn match_to_grid_hits(
    grid: &alacritty_terminal::grid::Grid<alacritty_terminal::term::cell::Cell>,
    start: Point,
    end: Point,
) -> Vec<GridHit> {
    let cols = grid.columns() as u16;
    if cols == 0 || end < start {
        return Vec::new();
    }
    if start.line == end.line {
        let start_col = start.column.0 as u16;
        let end_col = (end.column.0 as u16).saturating_add(1).min(cols);
        return if end_col > start_col {
            vec![GridHit {
                line: start.line.0,
                start_col,
                end_col,
            }]
        } else {
            Vec::new()
        };
    }
    let mut out = Vec::with_capacity((end.line.0 - start.line.0 + 1) as usize);
    for line in start.line.0..=end.line.0 {
        let start_col = if line == start.line.0 {
            start.column.0 as u16
        } else {
            0
        };
        let end_col = if line == end.line.0 {
            (end.column.0 as u16).saturating_add(1).min(cols)
        } else if grid[Line(line)][Column(cols as usize - 1)]
            .flags
            .contains(Flags::LEADING_WIDE_CHAR_SPACER)
        {
            cols.saturating_sub(1)
        } else {
            cols
        };
        if end_col > start_col {
            out.push(GridHit {
                line,
                start_col,
                end_col,
            });
        }
    }
    out
}

fn row_text(grid: &alacritty_terminal::grid::Grid<alacritty_terminal::term::cell::Cell>, line: i32) -> String {
    let row = &grid[Line(line)];
    let mut text = String::new();
    for col in 0..grid.columns() {
        let cell = &row[Column(col)];
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        text.push(cell.c);
    }
    while text.ends_with(' ') {
        text.pop();
    }
    text
}

/// Column of the `char_idx`th non-spacer cell. `columns` when `char_idx` is past the end.
fn col_of_char(
    grid: &alacritty_terminal::grid::Grid<alacritty_terminal::term::cell::Cell>,
    line: i32,
    char_idx: usize,
) -> u16 {
    let row = &grid[Line(line)];
    let mut seen = 0usize;
    for col in 0..grid.columns() {
        let cell = &row[Column(col)];
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        if seen == char_idx {
            return col as u16;
        }
        seen += 1;
    }
    grid.columns() as u16
}

#[cfg(test)]
impl TerminalSession {
    pub(crate) fn spawn_test_harness() -> Self {
        let mut s = Self::spawn(
            9000,
            Context::default(),
            "cmd.exe",
            &["/c".into(), "exit".into()],
            None,
            1000,
            crate::config::CursorShapePref::Block,
            false,
            "#EDEDED",
            false,
        )
        .expect("spawn test harness");
        let deadline = Instant::now() + Duration::from_secs(3);
        while !s.is_exited() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        s.exited.store(false, Ordering::SeqCst);
        s.win32_input_mode.store(false, Ordering::SeqCst);
        s.sent_log = Some(Arc::new(Mutex::new(Vec::new())));
        s.test_feed_bytes(b"\x1bc");
        s
    }

    pub(crate) fn test_feed_bytes(&mut self, bytes: &[u8]) {
        {
            let mut term = self.term.lock();
            let mut parser: alacritty_terminal::vte::ansi::Processor =
                alacritty_terminal::vte::ansi::Processor::new();
            let mut scanner = Osc133StreamScanner::new();
            advance_term_with_osc133(&mut scanner, &mut parser, &mut term, &self.command_marks, bytes);
        }
        self.sync();
    }

    pub(crate) fn test_drain_sent(&self) -> Vec<u8> {
        let Some(log) = &self.sent_log else {
            return Vec::new();
        };
        log.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default()
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        // ClosePseudoConsole deadlocks if the conout reader is dropped first. The PTY thread
        // drops its Pty (that calls ClosePseudoConsole) after Msg::Shutdown. The join is capped
        // so a stuck close cannot hang teardown.
        let id = self.id;
        let shell_pid = self.shell_pid.take();
        let shutdown = self.notifier.0.clone();
        if let Some(pty_thread) = self.pty_thread.take() {
            handoff_conpty_teardown(
                id,
                shell_pid,
                shutdown,
                pty_thread,
                true,
            );
        }
    }
}

static LIVE_CONPTY: AtomicUsize = AtomicUsize::new(0);

fn teardown_workers() -> &'static Mutex<Vec<JoinHandle<()>>> {
    static WORKERS: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());
    &WORKERS
}

/// Join ConPTY teardown workers after the window is gone (`main` after `run_native`).
pub fn join_conpty_teardown_workers() {
    let handles = std::mem::take(&mut *teardown_workers().lock().unwrap_or_else(|e| e.into_inner()));
    for handle in handles {
        let _ = handle.join();
    }
}

fn handoff_conpty_teardown(
    id: u64,
    shell_pid: Option<u32>,
    shutdown: EventLoopSender,
    pty_thread: PtyThread,
    decrement_live: bool,
) {
    let worker = std::thread::spawn(move || {
        conpty_teardown_worker(
            id,
            shell_pid,
            shutdown,
            pty_thread,
            decrement_live,
        );
    });
    teardown_workers()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(worker);
}

fn conpty_teardown_worker(
    id: u64,
    shell_pid: Option<u32>,
    shutdown: EventLoopSender,
    pty_thread: PtyThread,
    decrement_live: bool,
) {
    // A live client makes ClosePseudoConsole wait forever. This pid is the shell we spawned,
    // not a guessed OpenConsole. The host exits when the PTY thread drops its Pty.
    let kill_ok = shell_pid.is_none_or(terminate_tree);
    join_after_kill(
        kill_ok,
        || {
            let _ = shutdown.send(Msg::Shutdown);
        },
        pty_thread,
    );
    if decrement_live {
        let live = LIVE_CONPTY.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
        log::debug!("conpty drop id={id} live={live}");
    }
}

/// A failed or timed-out kill still shuts the PTY thread down.
fn join_after_kill<T: Send + 'static>(
    kill_ok: bool,
    shutdown: impl FnOnce(),
    pty_thread: JoinHandle<T>,
) {
    if !kill_ok {
        log::warn!("conpty kill failed or timed out; still closing the pty thread");
    }
    shutdown();
    let (done, wait) = mpsc::channel();
    // shortcut: 2s join then this helper is left running, upgrade if stuck ClosePseudoConsole threads accumulate
    std::thread::spawn(move || {
        let _ = pty_thread.join();
        let _ = done.send(());
    });
    if wait.recv_timeout(Duration::from_secs(2)).is_err() {
        log::warn!("conpty pty thread join timed out");
    }
}

fn kill_order(root: u32, edges: &[(u32, u32)]) -> Vec<u32> {
    let mut order = Vec::new();
    let mut stack = vec![root];
    let mut seen = vec![root];
    while let Some(pid) = stack.pop() {
        order.push(pid);
        for &(child, parent) in edges {
            if parent == pid && !seen.contains(&child) {
                seen.push(child);
                stack.push(child);
            }
        }
    }
    order.reverse();
    order
}

fn terminate_tree(root: u32) -> bool {
    if root == 0 {
        return true;
    }
    let edges: Vec<(u32, u32)> = crate::procs::snapshot()
        .into_iter()
        .map(|p| (p.pid, p.ppid))
        .collect();
    kill_order(root, &edges).into_iter().all(terminate_pid)
}

// shortcut: 2s wait and the pid is not rechecked, if TerminateProcess is ignored or a pid was reused use a job object.
fn terminate_pid(pid: u32) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        };
        const WAIT_OBJECT_0: u32 = 0x0000_0000;
        let handle = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return true;
        }
        TerminateProcess(handle, 1);
        let waited = WaitForSingleObject(handle, 2000);
        CloseHandle(handle);
        waited == WAIT_OBJECT_0
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        true
    }
}

/// Encode a mouse report. `button` is 0/1/2, 3 for no button, 64/65 for wheel;
/// `modifiers` uses the protocol bits (4 shift, 8 alt, 16 ctrl).
fn mouse_sequence(
    mode: TermMode,
    button: u8,
    col: u16,
    row: u16,
    pressed: bool,
    motion: bool,
    modifiers: u8,
) -> Option<Vec<u8>> {
    // 1-based coordinates for the protocol.
    let x = col.saturating_add(1);
    let y = row.saturating_add(1);
    let mut b = button | modifiers;
    if motion {
        b |= 32;
    }
    if mode.contains(TermMode::SGR_MOUSE) {
        let ch = if pressed || motion { 'M' } else { 'm' };
        Some(format!("\x1b[<{b};{x};{y}{ch}").into_bytes())
    } else {
        // X10 classic — coords must fit in a byte after +32 (≤ 223).
        if x > 223 || y > 223 {
            return None;
        }
        let code = if pressed || motion {
            b
        } else {
            3 | modifiers
        };
        Some(vec![
            0x1b,
            b'[',
            b'M',
            code.saturating_add(32),
            (x as u8).saturating_add(32),
            (y as u8).saturating_add(32),
        ])
    }
}

fn parse_cwd_title(title: &str) -> Option<PathBuf> {
    let trimmed = title.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip common PowerShell / oh-my-posh suffixes.
    let trimmed = trimmed
        .split(['\n', '|', '—', '–'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    let path = PathBuf::from(trimmed);
    // Absolute Windows / Unix paths count as cwd even if the dir check races.
    let looks_abs = path.is_absolute()
        || (trimmed.len() >= 3
            && trimmed.as_bytes()[1] == b':'
            && (trimmed.as_bytes()[2] == b'\\' || trimmed.as_bytes()[2] == b'/'))
        || trimmed.starts_with("\\\\");
    if !looks_abs {
        return None;
    }
    // Reject executables mistakenly set as window title / cwd (was saving powershell.exe).
    if path.is_file() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(".exe")
        || lower.ends_with(".cmd")
        || lower.ends_with(".bat")
        || lower.ends_with(".com")
    {
        return None;
    }
    Some(path)
}

/// Palette entry reported for OSC 4 / 10 / 11 / 12 queries.
/// cursor is the colour the app set with OSC 12, if any.
fn query_color(colors: &TermColors, index: usize, cursor: Option<Rgb>) -> Option<Rgb> {
    if index == NamedColor::Cursor as usize && cursor.is_some() {
        return cursor;
    }
    let c = match index {
        0..=15 => colors.ansi[index],
        16..=255 => indexed_256(index as u8),
        i if i == NamedColor::Foreground as usize => colors.foreground,
        i if i == NamedColor::Background as usize => colors.background,
        i if i == NamedColor::Cursor as usize => colors.cursor,
        _ => return None,
    };
    Some(Rgb {
        r: c.r(),
        g: c.g(),
        b: c.b(),
    })
}

fn is_default_skip(c: char, _fg: Color, bg: Color, flags: Flags, selected: bool) -> bool {
    if selected {
        return false;
    }
    c == ' '
        && flags.is_empty()
        && bg == Color::Named(NamedColor::Background)
}

fn selection_point(x: f32, y: f32, size: &TerminalSize, display_offset: usize) -> Point {
    let cols = size.num_cols.max(1) as usize;
    let lines = size.num_lines.max(1) as usize;
    let col = ((x / size.cell_width).floor() as isize)
        .clamp(0, cols as isize - 1) as usize;
    let line = ((y / size.cell_height).floor() as isize)
        .clamp(0, lines as isize - 1) as usize;
    viewport_to_point(display_offset, Point::new(line, Column(col)))
}

fn side_for(x: f32, size: &TerminalSize) -> Side {
    let cell_x = x.rem_euclid(size.cell_width);
    if cell_x > size.cell_width * 0.5 {
        Side::Right
    } else {
        Side::Left
    }
}

#[derive(Clone)]
struct EventProxy(mpsc::Sender<Event>);

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(r: u8, g: u8, b: u8) -> Color {
        Color::Spec(Rgb { r, g, b })
    }

    fn vis(line: i32, col: u16, c: char, bg: Color) -> VisibleCell {
        VisibleCell {
            line,
            col,
            c,
            fg: spec(200, 200, 200),
            bg,
            flags: Flags::empty(),
        }
    }

    #[test]
    fn osc8_spans_continue_across_wrapped_rows_and_split_by_link_identity() {
        use alacritty_terminal::vte::ansi::Processor;

        let (tx, _rx) = mpsc::channel();
        let mut term = Term::new(
            term_config(10, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS),
            &TermSize::new(5, 3),
            EventProxy(tx),
        );
        let mut parser: Processor = Processor::new();
        parser.advance(
            &mut term,
            b"\x1b]8;id=one;https://a\x07abcdef\x1b]8;;\x07\
              \x1b]8;id=two;https://a\x07g\x1b]8;;\x07\
              \x1b]8;id=one;https://b\x07h\x1b]8;;\x07",
        );

        let mut spans = Vec::new();
        collect_osc8_spans(&term, &mut spans);
        assert_eq!(
            spans,
            vec![
                Osc8Span { row: 0, start_col: 0, end_col: 5, group: 0, id: "one".into(), uri: "https://a".into() },
                Osc8Span { row: 1, start_col: 0, end_col: 1, group: 0, id: "one".into(), uri: "https://a".into() },
                Osc8Span { row: 1, start_col: 1, end_col: 2, group: 1, id: "two".into(), uri: "https://a".into() },
                Osc8Span { row: 1, start_col: 2, end_col: 3, group: 2, id: "one".into(), uri: "https://b".into() },
            ]
        );
    }

    #[test]
    fn scrollback_export_joins_wrapped_rows_and_preserves_leading_indentation() {
        use alacritty_terminal::vte::ansi::Processor;

        let (tx, _rx) = mpsc::channel();
        let mut term = Term::new(
            term_config(20, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS),
            &TermSize::new(8, 5),
            EventProxy(tx),
        );
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, b"   lead  \r\n\r\nabcdefghij\r\n  tail   \r\n");
        assert_eq!(
            scrollback_text_from_term(&term),
            "   lead\n\nabcdefghij\n  tail"
        );
    }

    #[test]
    fn scrollback_export_and_resizes_keep_the_viewport_at_the_bottom() {
        use alacritty_terminal::vte::ansi::Processor;

        const SCREEN: usize = 8;
        let (tx, _rx) = mpsc::channel();
        let mut term = Term::new(
            term_config(2_000, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS),
            &TermSize::new(20, SCREEN),
            EventProxy(tx),
        );
        let mut parser: Processor = Processor::new();
        for n in 0..500u32 {
            parser.advance(&mut term, format!("line-{n:04}\r\n").as_bytes());
        }
        assert!(scrollback_text_from_term(&term).ends_with("line-0499"));
        assert_eq!(term.grid().display_offset(), 0);

        term.resize(TermSize::new(10, SCREEN));
        assert_eq!(term.grid().display_offset(), 0);
        term.resize(TermSize::new(80, SCREEN));
        assert_eq!(term.grid().display_offset(), 0);
    }

    #[test]
    fn scrollback_export_uses_only_visible_alt_screen_rows() {
        use alacritty_terminal::vte::ansi::Processor;

        let (tx, _rx) = mpsc::channel();
        let mut term = Term::new(
            term_config(20, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS),
            &TermSize::new(8, 3),
            EventProxy(tx),
        );
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, b"primary-1\r\nprimary-2\r\nprimary-3\r\n\x1b[?1049h\x1b[HALT");
        assert!(term.mode().contains(TermMode::ALT_SCREEN));
        assert_eq!(scrollback_text_from_term(&term), "ALT");
    }

    #[test]
    fn visible_grid_dump_lists_runs_and_skips_scrollback() {
        let colors = TermColors::default();
        let bg = colors.resolve(Color::Named(NamedColor::Background));
        let plain = format!("#{:02x}{:02x}{:02x}", bg.r(), bg.g(), bg.b());
        let mut snap = Snapshot::default();
        snap.size.num_cols = 5;
        snap.size.num_lines = 2;
        snap.cells = vec![
            vis(-4, 0, 'Z', spec(9, 9, 9)),
            vis(0, 0, 'a', spec(1, 2, 3)),
            vis(0, 1, 'b', spec(1, 2, 3)),
            vis(0, 3, '▀', spec(4, 5, 6)),
            vis(0, 4, '\u{E0B0}', spec(4, 5, 6)),
        ];
        let text = format_visible_grid(&snap, &colors);
        assert!(
            !text.contains('Z'),
            "scrollback cell must stay out of the dump: {text}"
        );
        assert_eq!(
            text,
            format!(
                "row 0: ab ▀\u{E0B0}\nbg 0-1 #010203 2-2 {plain} 3-4 #040506\nblocks: U+2580 U+E0B0\nrow 1: \nbg 0-4 {plain}\n"
            )
        );
    }

    #[test]
    fn failed_kill_still_joins_the_pty_thread() {
        let (go, wait) = mpsc::channel();
        let finished = Arc::new(AtomicBool::new(false));
        let flag = finished.clone();
        let pty = std::thread::spawn(move || {
            let _ = wait.recv();
            flag.store(true, Ordering::SeqCst);
        });
        let shut = Arc::new(AtomicBool::new(false));
        let shut_flag = shut.clone();
        let teardown = std::thread::spawn(move || {
            join_after_kill(false, || shut_flag.store(true, Ordering::SeqCst), pty);
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(shut.load(Ordering::SeqCst), "shutdown was not sent after a failed kill");
        assert!(
            !teardown.is_finished(),
            "teardown returned without joining the pty thread"
        );
        go.send(()).unwrap();
        teardown.join().unwrap();
        assert!(finished.load(Ordering::SeqCst), "pty thread did not finish");
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "spawns a real ConPTY"]
    fn close_session_reaps_its_console_host() {
        fn hosts() -> usize {
            let me = std::process::id();
            crate::procs::snapshot()
                .into_iter()
                .filter(|p| {
                    p.ppid == me
                        && (p.exe.eq_ignore_ascii_case("OpenConsole.exe")
                            || p.exe.eq_ignore_ascii_case("conhost.exe"))
                })
                .count()
        }
        let baseline = hosts();
        let args: &[String] = &[];
        let session = TerminalSession::spawn(
            1,
            Context::default(),
            "cmd.exe",
            args,
            None,
            1_000,
            crate::config::CursorShapePref::Block,
            false,
            "#EDEDED",
            true,
        )
        .expect("spawn cmd");
        let mut spawned = baseline;
        let saw = Instant::now() + Duration::from_secs(3);
        while Instant::now() < saw {
            spawned = hosts();
            if spawned > baseline {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            spawned > baseline,
            "spawn did not add a console host ({baseline} -> {spawned})"
        );
        drop(session);
        let mut left = spawned;
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            left = hosts();
            if left == baseline {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(left, baseline, "console host still alive after close");
    }

    #[test]
    fn kill_order_finishes_children_before_the_host() {
        // (pid, ppid): host 1 → shell 2 and conhost 3, shell → command 4.
        let order = kill_order(1, &[(2, 1), (3, 1), (4, 2)]);
        assert_eq!(order.last().copied(), Some(1), "host dies last");
        let pos = |pid| order.iter().position(|p| *p == pid).unwrap();
        assert!(pos(4) < pos(2), "command before shell");
        assert!(pos(2) < pos(1) && pos(3) < pos(1), "children before host");
    }

    #[test]
    fn sgr_reports_motion_release_wheel_and_modifiers() {
        let mode = TermMode::SGR_MOUSE | TermMode::MOUSE_MOTION;
        assert_eq!(
            mouse_sequence(mode, 3, 4, 2, true, true, 0).unwrap(),
            b"\x1b[<35;5;3M",
            "no-button motion"
        );
        assert_eq!(
            mouse_sequence(mode, 0, 4, 2, false, false, 0).unwrap(),
            b"\x1b[<0;5;3m",
            "release uses lowercase m"
        );
        assert_eq!(
            mouse_sequence(mode, 64, 4, 2, true, false, 4).unwrap(),
            b"\x1b[<68;5;3M",
            "wheel up with shift"
        );
        assert_eq!(
            mouse_sequence(mode, 0, 4, 2, true, false, 16 | 8).unwrap(),
            b"\x1b[<24;5;3M",
            "click with ctrl+alt"
        );
    }

    #[test]
    fn color_queries_get_16_bit_replies_with_the_query_terminator() {
        use alacritty_terminal::vte::ansi::Processor;
        let (tx, rx) = mpsc::channel();
        let mut term = Term::new(
            term::Config::default(),
            &TermSize::new(80, 24),
            EventProxy(tx),
        );
        let mut parser: Processor = Processor::new();
        // OSC 10 / 11 / 12 / 4, with both BEL and ST terminators. The trailing OSC 11 + BEL is
        // what Junie and other light/dark-picking TUIs send; black means "dark theme".
        parser.advance(
            &mut term,
            b"\x1b]10;?\x07\x1b]11;?\x1b\\\x1b]12;?\x07\x1b]4;4;?\x1b\\\x1b]11;?\x07",
        );
        let colors = TermColors::default();
        let set_cursor = term.colors()[NamedColor::Cursor];
        let replies: Vec<String> = rx
            .try_iter()
            .filter_map(|event| match event {
                Event::ColorRequest(index, format) => {
                    query_color(&colors, index, set_cursor).map(|rgb| format(rgb))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            replies,
            [
                "\x1b]10;rgb:d4d4/d4d4/d4d4\x07",
                "\x1b]11;rgb:0000/0000/0000\x1b\\",
                "\x1b]12;rgb:eded/eded/eded\x07",
                "\x1b]4;4;rgb:4e4e/9b9b/ffff\x1b\\",
                "\x1b]11;rgb:0000/0000/0000\x07",
            ],
            "bytes doubled, same terminator as the query"
        );
    }

    #[test]
    fn device_attribute_queries_are_answered() {
        use alacritty_terminal::vte::ansi::Processor;
        let (tx, rx) = mpsc::channel();
        let mut term = Term::new(term::Config::default(), &TermSize::new(80, 24), EventProxy(tx));
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, b"\x1b[c\x1b[>c");
        let writes: Vec<String> = rx
            .try_iter()
            .filter_map(|e| if let Event::PtyWrite(s) = e { Some(s) } else { None })
            .collect();
        assert_eq!(writes.len(), 2);
        assert!(writes[0].starts_with("\x1b[?") && writes[0].ends_with('c'), "DA1");
        assert!(writes[1].starts_with("\x1b[>") && writes[1].ends_with('c'), "DA2");
    }

    #[test]
    fn cursor_query_answers_with_the_colour_the_app_set_until_osc_112() {
        use alacritty_terminal::vte::ansi::Processor;
        let (tx, _rx) = mpsc::channel();
        let mut term = Term::new(term::Config::default(), &TermSize::new(80, 24), EventProxy(tx));
        let mut parser: Processor = Processor::new();
        let colors = TermColors::default();
        let blue = Rgb { r: 0x3b, g: 0x82, b: 0xf6 };
        let reply = |term: &Term<EventProxy>| {
            query_color(&colors, NamedColor::Cursor as usize, term.colors()[NamedColor::Cursor])
        };
        parser.advance(&mut term, b"\x1b]12;#3b82f6\x07");
        assert_eq!(term.colors()[NamedColor::Cursor], Some(blue));
        assert_eq!(reply(&term), Some(blue));
        parser.advance(&mut term, b"\x1b]112\x07");
        assert_eq!(term.colors()[NamedColor::Cursor], None);
        assert_eq!(
            reply(&term).map(|c| (c.r, c.g, c.b)),
            Some((0xED, 0xED, 0xED)),
            "default cursor follows the configured accent"
        );
    }

    #[test]
    fn hidden_tab_keeps_the_last_screen_and_caps_scrollback() {
        use alacritty_terminal::vte::ansi::Processor;
        const SCREEN: usize = 8;
        const CONFIGURED: usize = 2_000;
        let cap = hidden_history_limit(SCREEN, CONFIGURED);
        let (tx, _rx) = mpsc::channel();
        let mut term = Term::new(
            term_config(CONFIGURED, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS),
            &TermSize::new(20, SCREEN),
            EventProxy(tx),
        );
        let mut parser: Processor = Processor::new();
        for n in 0..400u32 {
            let line = format!("M{n:04}\r\n");
            parser.advance(&mut term, line.as_bytes());
        }
        let history = term.grid().total_lines() - term.grid().screen_lines();
        assert!(history > cap, "fixture scrollback should exceed the hidden cap");
        let last_screen = viewport_chars(&term);
        assert!(
            last_screen.contains("M0399"),
            "last screen should still hold the newest line"
        );

        apply_history_limit(&mut term, cap, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS);

        let capped = term.grid().total_lines() - term.grid().screen_lines();
        assert_eq!(capped, cap, "hidden scrollback drops to the cap");
        assert_eq!(viewport_chars(&term), last_screen, "last screen stays");
        assert!(
            !grid_text(&term).contains("M0000"),
            "lines above the cap are dropped"
        );

        // Showing the tab again raises the cap for new output; dropped lines stay dropped.
        apply_history_limit(&mut term, CONFIGURED, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS);
        assert!(
            !grid_text(&term).contains("M0000"),
            "dropped lines stay dropped"
        );
        for _ in 0..50 {
            parser.advance(&mut term, b"Z\r\n");
        }
        let grown = term.grid().total_lines() - term.grid().screen_lines();
        assert!(grown > cap, "new output can use the restored scrollback cap");
    }

    #[test]
    fn hidden_cap_keeps_screen_lines_and_columns() {
        use alacritty_terminal::vte::ansi::Processor;
        const SCREEN: usize = 8;
        const COLS: usize = 20;
        let cap = hidden_history_limit(SCREEN, 2_000);
        let (tx, _rx) = mpsc::channel();
        let mut term = Term::new(
            term_config(2_000, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS),
            &TermSize::new(COLS, SCREEN),
            EventProxy(tx),
        );
        let mut parser: Processor = Processor::new();
        for n in 0..80u32 {
            parser.advance(&mut term, format!("L{n}\r\n").as_bytes());
        }
        assert_eq!(term.grid().screen_lines(), SCREEN);
        assert_eq!(term.grid().columns(), COLS);
        apply_history_limit(&mut term, cap, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS);
        assert_eq!(term.grid().screen_lines(), SCREEN);
        assert_eq!(term.grid().columns(), COLS);
    }

    fn viewport_chars(term: &Term<EventProxy>) -> String {
        let grid = term.grid();
        let mut out = String::new();
        for line in 0..grid.screen_lines() as i32 {
            let row = &grid[Line(line)];
            for col in 0..grid.columns() {
                out.push(row[Column(col)].c);
            }
            out.push('\n');
        }
        out
    }

    fn grid_text(term: &Term<EventProxy>) -> String {
        let grid = term.grid();
        let top = -(grid.total_lines().saturating_sub(grid.screen_lines()) as i32);
        let mut out = String::new();
        for line in top..grid.screen_lines() as i32 {
            let row = &grid[Line(line)];
            for col in 0..grid.columns() {
                out.push(row[Column(col)].c);
            }
        }
        out
    }

    #[test]
    fn child_exit_log_line_and_tail_lines() {
        use alacritty_terminal::vte::ansi::Processor;
        let tail = vec!["done".into(), "error".into()];
        let msg = child_exit_log_message(7, "build", false, Some(1), Duration::from_secs(42), &tail);
        assert!(msg.contains("id=7"));
        assert!(msg.contains(r#"title="build""#));
        assert!(msg.contains("tab=hidden"));
        assert!(msg.contains("code=1"));
        assert!(msg.contains("uptime=42.0s"));
        assert!(msg.contains(r#""done""#));

        let (tx, _rx) = mpsc::channel();
        let mut term = Term::new(
            term_config(200, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS),
            &TermSize::new(10, 3),
            EventProxy(tx),
        );
        let mut parser: Processor = Processor::new();
        for n in 0..25u32 {
            let line = format!("L{n:02}\r\n");
            parser.advance(&mut term, line.as_bytes());
        }
        let lines = term_last_text_lines(&term, 20);
        assert_eq!(lines.len(), 20);
        assert!(lines.iter().any(|l| l == "L24"));
        assert!(lines.first().is_some_and(|l| l.starts_with("L0")));
    }

    #[test]
    fn x10_drops_coordinates_that_do_not_fit_a_byte() {
        let mode = TermMode::MOUSE_REPORT_CLICK;
        assert!(mouse_sequence(mode, 0, 223, 0, true, false, 0).is_none());
        assert_eq!(
            mouse_sequence(mode, 0, 0, 0, false, false, 4).unwrap(),
            vec![0x1b, b'[', b'M', 32 + 7, 32 + 1, 32 + 1],
            "release is button 3 plus modifiers"
        );
    }

    #[test]
    fn regex_search_covers_case_flags_invalid_empty_wraps_anchors_and_5000_cap() {
        use alacritty_terminal::vte::ansi::Processor;

        let make = |cols: usize, lines: usize, scrollback: usize, text: &[u8]| {
            let (tx, _rx) = mpsc::channel();
            let mut term = Term::new(
                term_config(scrollback, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS),
                &TermSize::new(cols, lines),
                EventProxy(tx),
            );
            let mut parser: Processor = Processor::new();
            parser.advance(&mut term, text);
            term
        };

        // err(or)? + case override winning over smart-case + wide char spacer inclusion.
        let term = make(40, 6, 100, "err and error\r\nFoo and foo\r\n漢\r\n".as_bytes());
        let errs = scan_term(&term, "err(or)?", false, true);
        assert!(!errs.invalid && !errs.capped);
        assert_eq!(
            errs.matches,
            vec![
                vec![GridHit { line: 0, start_col: 0, end_col: 3 }],
                vec![GridHit { line: 0, start_col: 8, end_col: 13 }],
            ]
        );

        // Leading (?i) overrides uppercase smart-case when Aa is off; (?-i) overrides lowercase when Aa is on.
        let ci_upper = scan_term(&term, "Foo", false, true);
        assert_eq!(ci_upper.matches.len(), 2, "Aa off matches both Foo and foo even with uppercase query");
        let cs_lower = scan_term(&term, "foo", true, true);
        assert_eq!(
            cs_lower.matches,
            vec![vec![GridHit { line: 1, start_col: 8, end_col: 11 }]],
            "Aa on matches only typed lowercase"
        );

        // Wide character includes its spacer column (end_col = 2).
        let wide = scan_term(&term, "漢", false, true);
        assert_eq!(wide.matches, vec![vec![GridHit { line: 2, start_col: 0, end_col: 2 }]]);

        // Invalid patterns (syntax error and unsupported look-around) return invalid with no panic.
        for bad in ["(", "(?=foo)"] {
            let res = scan_term(&term, bad, false, true);
            assert!(res.invalid, "{bad} must be marked invalid");
            assert!(res.matches.is_empty());
        }

        // Empty matches (x*, ^, $) are skipped; non-empty x* still matches runs of x.
        let no_x = make(20, 3, 10, b"abc\r\ndef");
        for empty_pat in ["x*", "^", "$"] {
            let res = scan_term(&no_x, empty_pat, false, true);
            assert!(!res.invalid);
            assert!(res.matches.is_empty(), "{empty_pat} must not yield empty matches");
        }
        let with_x = make(20, 2, 10, b"axx b");
        assert_eq!(
            scan_term(&with_x, "x*", false, true).matches,
            vec![vec![GridHit { line: 0, start_col: 1, end_col: 3 }]]
        );

        // Soft wrap vs hard line start (^), and literal search unchanged.
        // 10 columns: "hello_worl" + soft-wrapped "d_end" on line 1, then hard "\r\nhello_2" on line 2.
        let wrapped = make(10, 4, 10, b"hello_world_end\r\nhello_2");
        let cross = scan_term(&wrapped, "world", false, true);
        assert_eq!(
            cross.matches,
            vec![vec![
                GridHit { line: 0, start_col: 6, end_col: 10 },
                GridHit { line: 1, start_col: 0, end_col: 1 },
            ]]
        );
        let anchored = scan_term(&wrapped, "^hello", false, true);
        assert_eq!(
            anchored.matches,
            vec![
                vec![GridHit { line: 0, start_col: 0, end_col: 5 }],
                vec![GridHit { line: 2, start_col: 0, end_col: 5 }],
            ],
            "^ matches at hard line starts, not soft-wrapped continuations"
        );
        let not_at_soft_wrap = scan_term(&wrapped, "^d_end", false, true);
        assert!(not_at_soft_wrap.matches.is_empty());
        let literal = scan_term(&wrapped, "world", false, false);
        assert_eq!(literal.matches, cross.matches, "literal search unchanged");

        // 5000 match cap.
        let mut many = Vec::new();
        for _ in 0..60 {
            many.extend_from_slice(&[b'a'; 100]);
            many.extend_from_slice(b"\r\n");
        }
        let big = make(100, 24, 200, &many);
        let capped = scan_term(&big, "a", false, true);
        assert!(capped.capped);
        assert_eq!(capped.matches.len(), REGEX_MATCH_CAP);
    }

    #[test]
    fn is_submit_bytes_detects_legacy_and_win32_plain_enter() {
        assert!(is_submit_bytes(b"\r"));
        assert!(is_submit_bytes(b"hello\r"));
        assert!(is_submit_bytes(b"\x1b[13;28;13;1;0;1_"));
        assert!(is_submit_bytes(b"\x1b[13;28;13;1;256;1_"), "Win32 numpad Enter");
        assert!(is_submit_bytes(b"\x1bOM"), "DECKPAM numpad Enter");
        assert!(is_submit_bytes(b"\x1b[13u"), "Kitty plain Enter");
        assert!(is_submit_bytes(b"\x1b[13;1u"), "Kitty plain Enter with mod 1");
        assert!(is_submit_bytes(b"\x1b[13;1:1u"), "Kitty plain Enter press");
        assert!(is_submit_bytes(b"\x1b[13;1:1;13u"), "Kitty Enter press with text");
        assert!(is_submit_bytes(b"\x1b[57414u"), "Kitty numpad Enter");
        assert!(is_submit_bytes(b"\x1b[57414;1:1u"), "Kitty numpad Enter press");
        assert!(!is_submit_bytes(b"\x1b[13;28;13;0;0;1_"), "key release");
        assert!(!is_submit_bytes(b"\x1b[13;28;13;1;16;1_"), "Shift+Enter");
        assert!(!is_submit_bytes(b"\x1b[13;28;13;1;2;1_"), "Alt+Enter");
        assert!(!is_submit_bytes(b"\x1b[13;2u"), "Kitty Shift+Enter");
        assert!(!is_submit_bytes(b"\x1b[13;3u"), "Kitty Alt+Enter");
        assert!(!is_submit_bytes(b"\x1b[13;5u"), "Kitty Ctrl+Enter");
        assert!(!is_submit_bytes(b"\x1b[13;1:3u"), "Kitty Enter release");
        assert!(!is_submit_bytes(b"hello"));
    }

    #[test]
    fn is_session_reset_prompt_matches_slash_new_and_clear_only() {
        assert!(is_session_reset_prompt("> /new"));
        assert!(is_session_reset_prompt("❯ /new  "));
        assert!(is_session_reset_prompt("/clear"));
        assert!(is_session_reset_prompt("> /NEW"));
        assert!(!is_session_reset_prompt("> /new something"));
        assert!(!is_session_reset_prompt("echo /new"));
        assert!(!is_session_reset_prompt("> levantalo"));
        assert!(!is_session_reset_prompt(""));
    }

    #[test]
    fn write_now_flags_session_reset_when_cursor_line_is_slash_new() {
        let mut session = TerminalSession::spawn_test_harness();
        session.test_feed_bytes(b"> /new");
        session.write(b"\r".to_vec());
        assert!(session.take_session_reset());
        assert!(session.session_reset_ms().is_some());
        assert!(!session.take_session_reset(), "consumed once");

        session.test_feed_bytes(b"\r\n> levantalo");
        session.write(b"\x1b[13u".to_vec());
        assert!(!session.take_session_reset());
    }

    #[test]
    fn word_separators_controls_semantic_selection() {
        use alacritty_terminal::vte::ansi::Processor;

        let (tx, _rx) = mpsc::channel();
        let mut term = Term::new(
            term_config(
                100,
                CursorShape::Block,
                true,
                alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS,
            ),
            &TermSize::new(40, 4),
            EventProxy(tx),
        );
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, b"foo-bar/baz qux");

        let select_at = |term: &mut Term<EventProxy>, col: usize| {
            term.selection = Some(Selection::new(
                SelectionType::Semantic,
                Point::new(Line(0), Column(col)),
                Side::Left,
            ));
            term.selection_to_string().unwrap_or_default()
        };

        assert_eq!(select_at(&mut term, 1), "foo-bar/baz");
        term.set_options(term_config(100, CursorShape::Block, true, "-/ "));
        assert_eq!(select_at(&mut term, 1), "foo");
        assert_eq!(select_at(&mut term, 5), "bar");
    }

    #[test]
    fn extract_command_output_handles_multiline_wrap_and_scrolled_off() {
        use alacritty_terminal::vte::ansi::Processor;

        let (tx, _rx) = mpsc::channel();
        let mut term = Term::new(
            term_config(10, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS),
            &TermSize::new(20, 6),
            EventProxy(tx),
        );
        let mut proc = Processor::new();
        let mut scanner = Osc133StreamScanner::new();
        let marks = Mutex::new(CommandMarks::default());

        // Multi-line output with trailing blank line.
        advance_term_with_osc133(
            &mut scanner,
            &mut proc,
            &mut term,
            &marks,
            b"\x1b]133;A\x07PS> \x1b]133;B\x07cmd\r\n\x1b]133;C\x07line1\r\nline2   \r\n\r\n\x1b]133;D;0\x07",
        );
        let m1 = *marks.lock().unwrap().marks().back().unwrap();
        assert_eq!(extract_command_output(&term, &m1).as_deref(), Some("line1\nline2"));

        // Single-line output without trailing newline (end_col > 0).
        advance_term_with_osc133(
            &mut scanner,
            &mut proc,
            &mut term,
            &marks,
            b"\x1b]133;A\x07PS> \x1b]133;C\x07inline\x1b]133;D;0\x07",
        );
        let m2 = *marks.lock().unwrap().marks().back().unwrap();
        assert_eq!(extract_command_output(&term, &m2).as_deref(), Some("inline"));

        // Empty output returns None.
        advance_term_with_osc133(
            &mut scanner,
            &mut proc,
            &mut term,
            &marks,
            b"\r\n\x1b]133;A\x07PS> \x1b]133;C\x07\x1b]133;D;0\x07",
        );
        let m3 = *marks.lock().unwrap().marks().back().unwrap();
        assert_eq!(extract_command_output(&term, &m3), None);

        // Push m1 completely out of scrollback: returns None without panicking.
        for _ in 0..30 {
            advance_term_with_osc133(&mut scanner, &mut proc, &mut term, &marks, b"\r\nfiller");
        }
        assert_eq!(extract_command_output(&term, &m1), None);
    }

    #[test]
    fn kitty_keyboard_stack_push_pop_set_query_alt_and_reset() {
        use alacritty_terminal::vte::ansi::Processor;

        let (tx, rx) = mpsc::channel();
        let mut term = Term::new(
            term_config(20, CursorShape::Block, true, alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS),
            &TermSize::new(40, 8),
            EventProxy(tx),
        );
        let mut proc: Processor = Processor::new();
        let last_reply = || {
            let mut replies = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                if let Event::PtyWrite(s) = ev {
                    replies.push(s);
                }
            }
            replies
        };

        // Initially 0.
        proc.advance(&mut term, b"\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?0u"]);

        // Push 1 (disambiguate), then push 3 (disambiguate | events), query -> 3.
        proc.advance(&mut term, b"\x1b[>1u\x1b[>3u\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?3u"]);
        assert!(term.mode().contains(TermMode::DISAMBIGUATE_ESC_CODES | TermMode::REPORT_EVENT_TYPES));

        // CSI = 4 ; 2 u (union REPORT_ALTERNATE_KEYS) -> 7, CSI = 2 ; 3 u (difference) -> 5.
        proc.advance(&mut term, b"\x1b[=4;2u\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?7u"]);
        proc.advance(&mut term, b"\x1b[=2;3u\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?5u"]);

        // Alt screen starts with its own empty stack; main screen keeps 5.
        proc.advance(&mut term, b"\x1b[?1049h\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?0u"]);
        proc.advance(&mut term, b"\x1b[=8;1u\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?8u"]);
        proc.advance(&mut term, b"\x1b[?1049l\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?5u"]);

        // Pop 1 restores 1; pop remaining returns 0.
        proc.advance(&mut term, b"\x1b[<1u\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?1u"]);
        proc.advance(&mut term, b"\x1b[<5u\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?0u"]);

        // Overflowing the stack does not panic (regression test for title_stack.remove(0)).
        for _ in 0..4100 {
            proc.advance(&mut term, b"\x1b[>1u");
        }
        proc.advance(&mut term, b"\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?1u"]);

        // Terminal reset clears both stacks and flags.
        proc.advance(&mut term, b"\x1bc\x1b[?u");
        assert_eq!(last_reply(), vec!["\x1b[?0u"]);
        assert!(!term.mode().intersects(TermMode::KITTY_KEYBOARD_PROTOCOL));
    }

    #[test]
    fn sync_cursor_style_updates_live_term_options() {
        let mut session = TerminalSession::spawn(
            99,
            Context::default(),
            "cmd.exe",
            &["/c".into(), "exit".into()],
            None,
            1000,
            crate::config::CursorShapePref::Block,
            true,
            "#EDEDED",
            false,
        )
        .unwrap();
        session.sync_cursor_style(crate::config::CursorShapePref::Bar, false);
        let style = session.term.lock().cursor_style();
        assert_eq!(style.shape, CursorShape::Beam);
        assert!(!style.blinking);
    }
}
