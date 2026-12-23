//! Keyboard hint target detection, labelling, and input state over the visible viewport.

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use super::{
    bindings,
    links::{self, LinkAt, Osc8Span, Osc8Target},
    safe,
};
use crate::ui_theme;

const ALPHABET: &[u8; 26] = b"asdfghjklqwertyuiopzxcvbnm";
const MAX_HINTS: usize = ALPHABET.len() * ALPHABET.len();

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HintKind {
    Url,
    Osc8,
    File { path: String, line: Option<u32> },
    Ip,
    Hash,
}

/// Cell range on a single 0-based viewport row (`end_col` exclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HintSpan {
    pub row: u16,
    pub start_col: u16,
    pub end_col: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HintTarget {
    pub kind: HintKind,
    pub text: String,
    pub label: String,
    pub spans: Vec<HintSpan>,
}

#[derive(Clone, Debug)]
struct Candidate {
    start: usize,
    end: usize,
    kind: HintKind,
}

impl Candidate {
    fn len(&self) -> usize {
        self.end - self.start
    }
}

/// Scan visible viewport rows `(text, wrapped)` and assign reading-order hint labels.
#[cfg(test)]
fn find_hints<S: AsRef<str>>(rows: &[(S, bool)]) -> Vec<HintTarget> {
    find_hints_with_osc8(rows, &[])
}

pub(crate) fn find_hints_with_osc8<S: AsRef<str>>(
    rows: &[(S, bool)],
    osc8_links: &[Osc8Span],
) -> Vec<HintTarget> {
    let mut raw_targets = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let mut line = String::new();
        let mut map: Vec<(u16, u16)> = Vec::new();
        loop {
            let (row_text, wrapped) = (&rows[i].0, rows[i].1);
            for (col, ch) in row_text.as_ref().chars().enumerate() {
                line.push(ch);
                map.push((i as u16, col as u16));
            }
            i += 1;
            if !wrapped || i >= rows.len() {
                break;
            }
        }
        scan_logical_line(&line, &map, &mut raw_targets);
        if raw_targets.len() >= MAX_HINTS {
            raw_targets.truncate(MAX_HINTS);
            break;
        }
    }

    let mut osc8_targets: Vec<(u32, String, String, Vec<HintSpan>)> = Vec::new();
    for span in osc8_links {
        if !osc8_target_is_openable(&span.uri) {
            continue;
        }
        let target = osc8_targets
            .iter_mut()
            .find(|(group, id, uri, _)| *group == span.group && id == &span.id && uri == &span.uri);
        let target = match target {
            Some(target) => target,
            None => {
                osc8_targets.push((span.group, span.id.clone(), span.uri.clone(), Vec::new()));
                osc8_targets.last_mut().unwrap()
            }
        };
        target.3.push(HintSpan {
            row: span.row,
            start_col: span.start_col,
            end_col: span.end_col,
        });
    }
    let osc8_spans: Vec<HintSpan> = osc8_targets
        .iter()
        .flat_map(|(_, _, _, spans)| spans.iter().copied())
        .collect();
    raw_targets.retain(|(_, _, spans)| {
        !spans.iter().any(|span| {
            osc8_spans.iter().any(|osc| {
                span.row == osc.row && span.start_col < osc.end_col && osc.start_col < span.end_col
            })
        })
    });
    raw_targets.extend(osc8_targets.into_iter().map(|(_, _, uri, spans)| {
        (HintKind::Osc8, uri.clone(), spans)
    }));
    raw_targets.sort_by_key(|(_, _, spans)| {
        spans.first().map_or((u16::MAX, u16::MAX), |s| (s.row, s.start_col))
    });
    raw_targets.truncate(MAX_HINTS);

    let labels = make_labels(raw_targets.len());
    raw_targets
        .into_iter()
        .zip(labels)
        .map(|((kind, text, spans), label)| HintTarget { kind, text, label, spans })
        .collect()
}

fn osc8_target_is_openable(uri: &str) -> bool {
    match links::parse_osc8_target(uri) {
        Some(Osc8Target::Url(_)) => true,
        Some(Osc8Target::File { path, .. }) => safe::openable_local_file(&path) && path.is_file(),
        None => false,
    }
}

fn scan_logical_line(
    line: &str,
    map: &[(u16, u16)],
    out: &mut Vec<(HintKind, String, Vec<HintSpan>)>,
) {
    if line.is_empty() {
        return;
    }
    let chars: Vec<char> = line.chars().collect();

    let mut urls: Vec<Candidate> = links::extract_urls(line)
        .into_iter()
        .filter(|u| safe::browser_url_allowed(&u.url) && u.end > u.start)
        .map(|u| Candidate { start: u.start, end: u.end, kind: HintKind::Url })
        .collect();
    let url_spans: Vec<(usize, usize)> = urls.iter().map(|u| (u.start, u.end)).collect();

    let mut paths = extract_paths(line, &chars);
    let mut ips = extract_ips(&chars, &url_spans);
    let mut hashes = extract_hashes(&chars);

    for group in [&mut urls, &mut paths, &mut ips, &mut hashes] {
        group.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.start.cmp(&b.start)));
    }

    let mut accepted: Vec<Candidate> = Vec::new();
    for cand in urls.into_iter().chain(paths).chain(ips).chain(hashes) {
        if accepted.iter().any(|a| cand.start < a.end && a.start < cand.end) {
            continue;
        }
        accepted.push(cand);
    }

    accepted.sort_by_key(|a| a.start);
    for cand in accepted {
        let text: String = chars[cand.start..cand.end].iter().collect();
        let spans = spans_from_map(&map[cand.start..cand.end]);
        if !spans.is_empty() {
            out.push((cand.kind, text, spans));
        }
    }
}

fn extract_paths(line: &str, chars: &[char]) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut col = 0;
    while col < chars.len() {
        if chars[col].is_whitespace() {
            col += 1;
            continue;
        }
        match links::link_at(line, col) {
            Some(LinkAt::Url(u)) => {
                col = u.end.max(col + 1);
            }
            Some(LinkAt::File { start, end, file })
                if safe::local_file_allowed(&file.path)
                    && !hint_path_needs_explicit_context(&file.path, file.line)
                    && end > start =>
            {
                out.push(Candidate {
                    start,
                    end,
                    kind: HintKind::File { path: file.path, line: file.line },
                });
                col = if start > col { end + 1 } else { end.max(col + 1) };
            }
            Some(LinkAt::File { .. }) | None => {
                col = next_token_probe(chars, col);
            }
        }
    }
    out
}

fn hint_path_needs_explicit_context(path: &str, line: Option<u32>) -> bool {
    if line.is_some()
        || Path::new(path).is_absolute()
        || path.starts_with('/')
        || path.starts_with("./")
        || path.starts_with("../")
        || path.starts_with("~/")
        || path.as_bytes().get(1) == Some(&b':')
    {
        return false;
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    !name.rsplit_once('.').is_some_and(|(_, ext)| !ext.is_empty())
}

fn next_token_probe(chars: &[char], col: usize) -> usize {
    if matches!(chars[col], '(' | '[' | '\'' | '"' | '<') {
        return col + 1;
    }
    let mut i = col + 1;
    while i < chars.len() && !chars[i].is_whitespace() && !matches!(chars[i], '\'' | '"') {
        i += 1;
    }
    i
}

fn extract_ips(chars: &[char], url_spans: &[(usize, usize)]) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        if i > 0 && (chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '.') {
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            continue;
        }
        if let Some(end) = parse_ipv4_at(chars, i) {
            if !url_spans.iter().any(|&(us, ue)| i >= us && end <= ue) {
                out.push(Candidate { start: i, end, kind: HintKind::Ip });
            }
            i = end;
        } else {
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
        }
    }
    out
}

fn parse_ipv4_at(chars: &[char], start: usize) -> Option<usize> {
    let mut p = start;
    for octet in 0..4 {
        if octet > 0 {
            if chars.get(p) != Some(&'.') {
                return None;
            }
            p += 1;
        }
        let d0 = p;
        while p < chars.len() && chars[p].is_ascii_digit() && p - d0 < 4 {
            p += 1;
        }
        let len = p - d0;
        if len == 0 || len > 3 {
            return None;
        }
        let mut val = 0u16;
        for &c in &chars[d0..p] {
            val = val * 10 + (c as u16 - b'0' as u16);
        }
        if val > 255 {
            return None;
        }
    }
    if chars.get(p) == Some(&'.') && chars.get(p + 1).is_some_and(|c| c.is_ascii_digit()) {
        return None;
    }
    if chars.get(p) == Some(&':') {
        let port_start = p + 1;
        let mut q = port_start;
        while q < chars.len() && chars[q].is_ascii_digit() && q - port_start < 6 {
            q += 1;
        }
        let port_len = q - port_start;
        if (1..=5).contains(&port_len)
            && !chars.get(q).is_some_and(|c| c.is_ascii_alphanumeric())
        {
            let mut port = 0u32;
            for &c in &chars[port_start..q] {
                port = port * 10 + (c as u32 - b'0' as u32);
            }
            if (1..=65535).contains(&port) {
                p = q;
            }
        }
    }
    if chars.get(p).is_some_and(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(p)
}

fn is_hash_neighbor(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '/' | '\\' | '.' | '-' | ':')
}

fn extract_hashes(chars: &[char]) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_hexdigit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i].is_ascii_hexdigit() {
            i += 1;
        }
        let end = i;
        if !(7..=40).contains(&(end - start)) {
            continue;
        }
        if start > 0 && is_hash_neighbor(chars[start - 1]) {
            continue;
        }
        if end < chars.len() && is_hash_neighbor(chars[end]) {
            continue;
        }
        let slice = &chars[start..end];
        let has_hex_alpha = slice.iter().any(|c| matches!(c.to_ascii_lowercase(), 'a'..='f'));
        let has_digit = slice.iter().any(|c| c.is_ascii_digit());
        if has_hex_alpha && has_digit {
            out.push(Candidate { start, end, kind: HintKind::Hash });
        }
    }
    out
}

fn spans_from_map(slice: &[(u16, u16)]) -> Vec<HintSpan> {
    let mut spans: Vec<HintSpan> = Vec::new();
    for &(row, col) in slice {
        match spans.last_mut() {
            Some(last) if last.row == row && last.end_col == col => {
                last.end_col = col + 1;
            }
            _ => spans.push(HintSpan { row, start_col: col, end_col: col + 1 }),
        }
    }
    spans
}

fn make_labels(count: usize) -> Vec<String> {
    let n = count.min(MAX_HINTS);
    if n <= ALPHABET.len() {
        (0..n).map(|i| (ALPHABET[i] as char).to_string()).collect()
    } else {
        (0..n)
            .map(|i| {
                let mut s = String::with_capacity(2);
                s.push(ALPHABET[i / ALPHABET.len()] as char);
                s.push(ALPHABET[i % ALPHABET.len()] as char);
                s
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct HintState {
    pub pane_id: u64,
    pub targets: Vec<HintTarget>,
    pub prefix: String,
    pub display_offset: usize,
    pub grid: (u16, u16),
    pub last_output_at: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HintOutcome {
    Copy(String),
    OpenUrl(String),
    OpenFile { path: PathBuf, line: Option<u32> },
}

enum HintFeed {
    Keep,
    Close,
    Complete { target: HintTarget, open: bool },
}

impl HintState {
    #[cfg(test)]
    pub(crate) fn open<S: AsRef<str>>(
        pane_id: u64,
        rows: &[(S, bool)],
        display_offset: usize,
        grid: (u16, u16),
        last_output_at: Instant,
    ) -> Option<Self> {
        Self::open_with_osc8(pane_id, rows, &[], display_offset, grid, last_output_at)
    }

    pub(crate) fn open_with_osc8<S: AsRef<str>>(
        pane_id: u64,
        rows: &[(S, bool)],
        osc8_links: &[Osc8Span],
        display_offset: usize,
        grid: (u16, u16),
        last_output_at: Instant,
    ) -> Option<Self> {
        let targets = find_hints_with_osc8(rows, osc8_links);
        if targets.is_empty() {
            return None;
        }
        Some(Self {
            pane_id,
            targets,
            prefix: String::new(),
            display_offset,
            grid,
            last_output_at,
        })
    }

    pub(crate) fn visible_targets(&self) -> impl Iterator<Item = &HintTarget> {
        let prefix = self.prefix.as_str();
        self.targets.iter().filter(move |t| t.label.starts_with(prefix))
    }

    /// Re-validates open hints against scroll, resize, and new PTY output.
    /// Returns `false` when hints must close.
    #[cfg(test)]
    pub(crate) fn sync_viewport<S: AsRef<str>>(
        &mut self,
        display_offset: usize,
        grid: (u16, u16),
        last_output_at: Instant,
        rows_fn: impl FnOnce() -> Vec<(S, bool)>,
    ) -> bool {
        self.sync_viewport_with_osc8(display_offset, grid, last_output_at, || (rows_fn(), Vec::new()))
    }

    pub(crate) fn sync_viewport_with_osc8<S: AsRef<str>>(
        &mut self,
        display_offset: usize,
        grid: (u16, u16),
        last_output_at: Instant,
        rows_fn: impl FnOnce() -> (Vec<(S, bool)>, Vec<Osc8Span>),
    ) -> bool {
        if display_offset != self.display_offset || grid != self.grid {
            return false;
        }
        if last_output_at != self.last_output_at {
            self.last_output_at = last_output_at;
            let (rows, osc8_links) = rows_fn();
            let fresh = find_hints_with_osc8(&rows, &osc8_links);
            let intact = self.targets.iter().all(|old| {
                fresh
                    .iter()
                    .any(|n| n.kind == old.kind && n.text == old.text && n.spans == old.spans)
            });
            if !intact {
                return false;
            }
        }
        true
    }

    fn feed_events(&mut self, events: &[egui::Event], frame_modifiers: egui::Modifiers) -> HintFeed {
        let has_plain_text = events
            .iter()
            .any(|e| matches!(e, egui::Event::Text(s) if !s.is_empty()));
        let shift_in_frame = frame_modifiers.shift
            || events.iter().any(|e| {
                matches!(e, egui::Event::Key { pressed: true, modifiers, .. } if modifiers.shift)
            });

        for event in events {
            match event {
                egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } => {
                    return HintFeed::Close;
                }
                egui::Event::Key { key: egui::Key::Backspace, pressed: true, modifiers, .. }
                    if !modifiers.ctrl && !modifiers.command && !modifiers.alt =>
                {
                    self.prefix.pop();
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    if bindings::is_modifier_key(*key) {
                        continue;
                    }
                    if is_non_text_key(*key) {
                        return HintFeed::Close;
                    }
                    if has_plain_text && !modifiers.ctrl && !modifiers.command && !modifiers.alt {
                        continue;
                    }
                    return HintFeed::Close;
                }
                egui::Event::Key { pressed: false, .. } => {}
                egui::Event::Text(text) => {
                    for ch in text.chars() {
                        if !ch.is_ascii_alphabetic() {
                            return HintFeed::Close;
                        }
                        let mut next = self.prefix.clone();
                        next.push(ch.to_ascii_lowercase());
                        if let Some(target) = self.targets.iter().find(|t| t.label == next) {
                            return HintFeed::Complete { target: target.clone(), open: shift_in_frame };
                        }
                        if self.targets.iter().any(|t| t.label.starts_with(&next)) {
                            self.prefix = next;
                        } else {
                            return HintFeed::Close;
                        }
                    }
                }
                egui::Event::Paste(_)
                | egui::Event::PasteImage(_)
                | egui::Event::Copy
                | egui::Event::Cut
                | egui::Event::Ime(_) => return HintFeed::Close,
                _ => {}
            }
        }
        HintFeed::Keep
    }
}

fn is_non_text_key(key: egui::Key) -> bool {
    matches!(
        key,
        egui::Key::Tab
            | egui::Key::Enter
            | egui::Key::Delete
            | egui::Key::Insert
            | egui::Key::Home
            | egui::Key::End
            | egui::Key::PageUp
            | egui::Key::PageDown
            | egui::Key::ArrowLeft
            | egui::Key::ArrowRight
            | egui::Key::ArrowUp
            | egui::Key::ArrowDown
            | egui::Key::Copy
            | egui::Key::Cut
            | egui::Key::Paste
            | egui::Key::F1
            | egui::Key::F2
            | egui::Key::F3
            | egui::Key::F4
            | egui::Key::F5
            | egui::Key::F6
            | egui::Key::F7
            | egui::Key::F8
            | egui::Key::F9
            | egui::Key::F10
            | egui::Key::F11
            | egui::Key::F12
    )
}

fn is_terminal_key_or_clip_event(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::Key { .. }
            | egui::Event::Text(_)
            | egui::Event::Ime(_)
            | egui::Event::Paste(_)
            | egui::Event::PasteImage(_)
            | egui::Event::Copy
            | egui::Event::Cut
    )
}

/// Removes terminal key/text/clipboard events from `input` while hints are active (or closing).
/// Returns `Some((target, open))` when typing completed a hint label.
pub(crate) fn capture_input(
    state: &mut Option<HintState>,
    input: &mut egui::InputState,
    opened_this_frame: bool,
    swallow_when_closed: bool,
) -> Option<(HintTarget, bool)> {
    if state.is_none() {
        if swallow_when_closed {
            input.events.retain(|e| !is_terminal_key_or_clip_event(e));
        }
        return None;
    }

    let mut wheel = false;
    let mut captured = Vec::new();
    input.events.retain(|e| {
        if matches!(e, egui::Event::MouseWheel { .. }) {
            wheel = true;
            return false;
        }
        if is_terminal_key_or_clip_event(e) {
            captured.push(e.clone());
            return false;
        }
        true
    });
    if wheel {
        input.smooth_scroll_delta = egui::Vec2::ZERO;
        *state = None;
        return None;
    }
    if opened_this_frame {
        return None;
    }
    let feed = state
        .as_mut()
        .expect("checked Some")
        .feed_events(&captured, input.modifiers);
    match feed {
        HintFeed::Keep => None,
        HintFeed::Close => {
            *state = None;
            None
        }
        HintFeed::Complete { target, open } => {
            *state = None;
            Some((target, open))
        }
    }
}

/// Decides whether a selected hint copies text, opens a URL, or opens a local file in the viewer.
pub(crate) fn resolve_action(target: &HintTarget, open: bool, cwd: Option<&Path>) -> HintOutcome {
    if !open {
        return HintOutcome::Copy(target.text.clone());
    }
    match &target.kind {
        HintKind::Url => {
            if safe::browser_url_allowed(&target.text) {
                HintOutcome::OpenUrl(target.text.clone())
            } else {
                HintOutcome::Copy(target.text.clone())
            }
        }
        HintKind::Osc8 => match links::parse_osc8_target(&target.text) {
            Some(Osc8Target::Url(url)) => HintOutcome::OpenUrl(url),
            Some(Osc8Target::File { path, line })
                if safe::openable_local_file(&path) && path.is_file() =>
            {
                HintOutcome::OpenFile { path, line }
            }
            Some(Osc8Target::File { .. }) | None => HintOutcome::Copy(target.text.clone()),
        },
        HintKind::File { path, line } => {
            let raw_path = Path::new(path);
            if !raw_path.is_absolute() && cwd.is_none() {
                return HintOutcome::Copy(target.text.clone());
            }
            let full = links::resolve_local_path(cwd, path);
            if safe::openable_local_file(&full) && full.is_file() {
                HintOutcome::OpenFile { path: full, line: *line }
            } else {
                HintOutcome::Copy(target.text.clone())
            }
        }
        HintKind::Ip | HintKind::Hash => HintOutcome::Copy(target.text.clone()),
    }
}

/// Badge horizontal `(min_x, max_x, text_x)`, shifted left when wider than the right edge.
pub(crate) fn badge_x_span(
    origin_x: f32,
    start_col: u16,
    label_cells: u16,
    pane_min_x: f32,
    content_max_x: f32,
    ppp: f32,
) -> (f32, f32, f32) {
    let pad = 2.0;
    let raw_x0 = ui_theme::term_col_x(origin_x, start_col, ppp);
    let raw_x1 = ui_theme::term_col_x(origin_x, start_col.saturating_add(label_cells), ppp);
    let w = (raw_x1 - raw_x0) + pad * 2.0;
    let mut x0 = raw_x0 - pad;
    if x0 + w > content_max_x {
        x0 -= (x0 + w) - content_max_x;
    }
    x0 = ui_theme::snap(x0.max(pane_min_x), ppp);
    let x1 = ui_theme::snap((x0 + w).min(content_max_x.max(x0)), ppp);
    let text_x = ui_theme::snap(x0 + pad, ppp);
    (x0, x1, text_x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_trims_trailing_punctuation() {
        let hits = find_hints(&[("See https://example.com/docs, now.", false)]);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, HintKind::Url);
        assert_eq!(hits[0].text, "https://example.com/docs");
        assert_eq!(hits[0].label, "a");
        assert_eq!(hits[0].spans, vec![HintSpan { row: 0, start_col: 4, end_col: 28 }]);
    }

    #[test]
    fn osc8_targets_are_hinted_and_override_detected_urls() {
        let link = Osc8Span {
            row: 0,
            start_col: 0,
            end_col: 4,
            group: 0,
            id: "docs".into(),
            uri: "https://example.com/target".into(),
        };
        let plain = find_hints_with_osc8(&[("docs", false)], std::slice::from_ref(&link));
        assert_eq!(plain.len(), 1);
        assert_eq!(plain[0].kind, HintKind::Osc8);
        assert_eq!(plain[0].text, "https://example.com/target");

        let wrapped = find_hints_with_osc8(
            &[("docs", true), ("s", false)],
            &[
                link.clone(),
                Osc8Span { row: 1, start_col: 0, end_col: 1, ..link.clone() },
            ],
        );
        assert_eq!(wrapped.len(), 1);
        assert_eq!(
            wrapped[0].spans,
            vec![
                HintSpan { row: 0, start_col: 0, end_col: 4 },
                HintSpan { row: 1, start_col: 0, end_col: 1 },
            ]
        );

        let visible_url = "https://visible.example";
        let overlay = Osc8Span { end_col: visible_url.len() as u16, ..link };
        let over_url = find_hints_with_osc8(&[(visible_url, false)], &[overlay]);
        assert_eq!(over_url.len(), 1);
        assert_eq!(over_url[0].kind, HintKind::Osc8);
        assert_eq!(over_url[0].text, "https://example.com/target");
    }

    #[test]
    fn osc8_hints_reject_schemes_and_copy_or_open_the_real_uri() {
        for uri in ["javascript:alert(1)", "mailto:x@y"] {
            let span = Osc8Span {
                row: 0,
                start_col: 0,
                end_col: 4,
                group: 0,
                id: "link".into(),
                uri: uri.into(),
            };
            assert!(find_hints_with_osc8(&[("docs", false)], &[span]).is_empty());
        }

        let span = Osc8Span {
            row: 0,
            start_col: 0,
            end_col: 4,
            group: 0,
            id: "link".into(),
            uri: "https://example.com/target".into(),
        };
        let target = find_hints_with_osc8(&[("docs", false)], &[span]).remove(0);
        assert_eq!(
            resolve_action(&target, false, None),
            HintOutcome::Copy("https://example.com/target".into())
        );
        assert_eq!(
            resolve_action(&target, true, None),
            HintOutcome::OpenUrl("https://example.com/target".into())
        );
    }

    #[test]
    fn path_with_line_and_col_and_quoted_path_with_spaces() {
        let hits = find_hints(&[
            ("  --> src/main.rs:12:4", false),
            (r#"open "C:\My Project\notes file.md:7" please"#, false),
        ]);
        assert_eq!(hits.len(), 2);
        assert_eq!(
            hits[0].kind,
            HintKind::File { path: "src/main.rs".into(), line: Some(12) }
        );
        assert_eq!(hits[0].text, "src/main.rs:12:4");
        assert_eq!(
            hits[1].kind,
            HintKind::File { path: r"C:\My Project\notes file.md".into(), line: Some(7) }
        );
        assert_eq!(hits[1].text, r"C:\My Project\notes file.md:7");
    }

    #[test]
    fn paths_without_extensions_are_skipped_but_explicit_paths_and_other_targets_remain() {
        let hits = find_hints(&[
            (
                "4.1 2.9s 16.6 v4.1 tok/s core/date file.rs a.7z 2024.md src/Makefile",
                false,
            ),
            (
                "docs/Makefile:12 ./Makefile ../Makefile ~/Makefile C:\\Makefile /etc/Makefile",
                false,
            ),
            (
                "IPv4 192.168.1.1 commit 4b6d216 https://example.com src/app.rs:42",
                false,
            ),
        ]);
        let texts: Vec<_> = hits.iter().map(|hit| hit.text.as_str()).collect();
        for ignored in ["4.1", "2.9s", "16.6", "v4.1", "tok/s", "core/date", "src/Makefile"] {
            assert!(!texts.contains(&ignored), "{ignored} was treated as a hint");
        }
        for retained in [
            "file.rs",
            "a.7z",
            "2024.md",
            "docs/Makefile:12",
            "./Makefile",
            "../Makefile",
            "~/Makefile",
            "C:\\Makefile",
            "/etc/Makefile",
            "192.168.1.1",
            "4b6d216",
            "https://example.com",
            "src/app.rs:42",
        ] {
            assert!(texts.contains(&retained), "{retained} was not hinted: {texts:?}");
        }
    }

    #[test]
    fn ipv4_with_port_and_url_with_ip_host_is_single_url() {
        let hits = find_hints(&[
            ("listen 127.0.0.1:8080 and http://192.168.1.10:3000/api", false),
        ]);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].kind, HintKind::Ip);
        assert_eq!(hits[0].text, "127.0.0.1:8080");
        assert_eq!(hits[1].kind, HintKind::Url);
        assert_eq!(hits[1].text, "http://192.168.1.10:3000/api");
    }

    #[test]
    fn git_hash_detected_while_plain_words_and_numbers_are_not() {
        let hits = find_hints(&[("commit 4b6d216 was defaced 1234567", false)]);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, HintKind::Hash);
        assert_eq!(hits[0].text, "4b6d216");
    }

    #[test]
    fn soft_wrapped_url_becomes_one_target_with_two_spans() {
        let hits = find_hints(&[
            ("go https://example.c", true),
            ("om/long/path        ", false),
        ]);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, HintKind::Url);
        assert_eq!(hits[0].text, "https://example.com/long/path");
        assert_eq!(
            hits[0].spans,
            vec![
                HintSpan { row: 0, start_col: 3, end_col: 20 },
                HintSpan { row: 1, start_col: 0, end_col: 12 },
            ]
        );
    }

    #[test]
    fn duplicates_keep_separate_labels_in_reading_order() {
        let hits = find_hints(&[
            ("src/a.rs and https://x.dev", false),
            ("src/a.rs and 10.0.0.1", false),
        ]);
        let summary: Vec<(&str, &str)> =
            hits.iter().map(|h| (h.label.as_str(), h.text.as_str())).collect();
        assert_eq!(
            summary,
            vec![
                ("a", "src/a.rs"),
                ("s", "https://x.dev"),
                ("d", "src/a.rs"),
                ("f", "10.0.0.1"),
            ]
        );
    }

    #[test]
    fn twenty_six_use_one_letter_and_twenty_seven_switch_all_to_two() {
        let rows_26: Vec<(String, bool)> =
            (0..26).map(|i| (format!("10.0.0.{i}"), false)).collect();
        let h26 = find_hints(&rows_26);
        assert_eq!(h26.len(), 26);
        assert_eq!(h26[0].label, "a");
        assert_eq!(h26[25].label, "m");
        assert!(h26.iter().all(|h| h.label.len() == 1));

        let rows_27: Vec<(String, bool)> =
            (0..27).map(|i| (format!("10.0.0.{i}"), false)).collect();
        let h27 = find_hints(&rows_27);
        assert_eq!(h27.len(), 27);
        assert_eq!(h27[0].label, "aa");
        assert_eq!(h27[1].label, "as");
        assert_eq!(h27[26].label, "sa");
        assert!(h27.iter().all(|h| h.label.len() == 2));
    }

    fn key_ev(key: egui::Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn captured_frames_leave_no_events_for_terminal_and_keep_release_safe() {
        let now = Instant::now();
        let rows = [("https://example.com and commit 4b6d216", false)];

        // Opening frame swallows any Text from Ctrl+Shift+Space, and the release frame stays open.
        let mut state = HintState::open(1, &rows, 0, (80, 24), now);
        let mut input = egui::InputState::default();
        input.events = vec![egui::Event::Text(" ".into())];
        assert_eq!(capture_input(&mut state, &mut input, true, false), None);
        assert!(state.is_some());
        assert!(input.events.is_empty());

        input.events = vec![
            key_ev(egui::Key::Space, false, egui::Modifiers::NONE),
            key_ev(egui::Key::ShiftLeft, false, egui::Modifiers::NONE),
            key_ev(egui::Key::ControlLeft, false, egui::Modifiers::NONE),
        ];
        assert_eq!(capture_input(&mut state, &mut input, false, false), None);
        assert!(state.is_some(), "opening chord release keeps hints open");
        assert!(input.events.is_empty());

        // Letter press + Text + release completes once and leaves zero events.
        input.events = vec![
            key_ev(egui::Key::A, true, egui::Modifiers::NONE),
            egui::Event::Text("a".into()),
            key_ev(egui::Key::A, false, egui::Modifiers::NONE),
        ];
        let done = capture_input(&mut state, &mut input, false, false);
        assert_eq!(done.as_ref().map(|(t, open)| (t.text.as_str(), *open)), Some(("https://example.com", false)));
        assert!(state.is_none());
        assert!(input.events.is_empty());

        // Esc press + release closes with no action and leaves zero events.
        let mut state = HintState::open(1, &rows, 0, (80, 24), now);
        input.events = vec![
            key_ev(egui::Key::Escape, true, egui::Modifiers::NONE),
            key_ev(egui::Key::Escape, false, egui::Modifiers::NONE),
        ];
        assert_eq!(capture_input(&mut state, &mut input, false, false), None);
        assert!(state.is_none());
        assert!(input.events.is_empty());

        // Paste closes with no action and leaves zero events.
        let mut state = HintState::open(1, &rows, 0, (80, 24), now);
        input.events = vec![egui::Event::Paste("rm -rf /".into())];
        assert_eq!(capture_input(&mut state, &mut input, false, false), None);
        assert!(state.is_none());
        assert!(input.events.is_empty());
    }

    #[test]
    fn plain_hint_label_copies_and_shifted_uppercase_opens() {
        let now = Instant::now();
        let rows = [("https://example.com", false)];
        let mut state = HintState::open(1, &rows, 0, (80, 24), now);
        let mut input = egui::InputState::default();
        input.events = vec![egui::Event::Text("a".into())];

        let (target, open) = capture_input(&mut state, &mut input, false, false).unwrap();
        assert!(!open);
        assert_eq!(resolve_action(&target, open, None), HintOutcome::Copy("https://example.com".into()));

        let mut state = HintState::open(1, &rows, 0, (80, 24), now);
        input.events = vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: Some(egui::Key::A),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            },
            egui::Event::Text("A".into()),
        ];
        let (target, open) = capture_input(&mut state, &mut input, false, false).unwrap();
        assert!(open);
        assert_eq!(
            resolve_action(&target, open, None),
            HintOutcome::OpenUrl("https://example.com".into())
        );
    }

    #[test]
    fn prefix_narrows_labels_and_shift_opens_existing_targets_or_copies_missing_files() {
        let now = Instant::now();
        let mut rows: Vec<(String, bool)> =
            (0..27).map(|i| (format!("10.0.0.{i}"), false)).collect();
        rows[0] = ("src/main.rs:12:4".into(), false);
        rows[1] = ("https://example.com".into(), false);
        rows[2] = ("src/missing_hint_file.rs:9".into(), false);

        let mut state = HintState::open(1, &rows, 0, (80, 30), now);
        let mut input = egui::InputState::default();
        input.events = vec![
            key_ev(egui::Key::A, true, egui::Modifiers::NONE),
            egui::Event::Text("a".into()),
        ];
        assert_eq!(capture_input(&mut state, &mut input, false, false), None);
        assert_eq!(state.as_ref().unwrap().visible_targets().count(), 26);

        // Backspace restores all 27 targets.
        input.events = vec![key_ev(egui::Key::Backspace, true, egui::Modifiers::NONE)];
        assert_eq!(capture_input(&mut state, &mut input, false, false), None);
        assert_eq!(state.as_ref().unwrap().visible_targets().count(), 27);

        // Plain "aa" copies visible text as shown (including :12:4).
        input.events = vec![
            key_ev(egui::Key::A, true, egui::Modifiers::NONE),
            egui::Event::Text("aa".into()),
        ];
        let (t0, open0) = capture_input(&mut state, &mut input, false, false).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(!open0);
        assert_eq!(resolve_action(&t0, open0, Some(root)), HintOutcome::Copy("src/main.rs:12:4".into()));

        // Shift + "aa" opens existing file at line 12; Shift + "as" opens URL; missing file copies.
        assert_eq!(
            resolve_action(&t0, true, Some(root)),
            HintOutcome::OpenFile { path: root.join("src/main.rs"), line: Some(12) }
        );
        let all = find_hints(&rows);
        assert_eq!(
            resolve_action(&all[1], true, Some(root)),
            HintOutcome::OpenUrl("https://example.com".into())
        );
        assert_eq!(
            resolve_action(&all[2], true, Some(root)),
            HintOutcome::Copy("src/missing_hint_file.rs:9".into())
        );
    }

    #[test]
    fn spinner_output_keeps_hints_while_target_change_scroll_or_resize_closes() {
        let t0 = Instant::now();
        let initial = [
            ("* thinking...", false),
            ("see https://example.com and src/main.rs:5", false),
        ];
        let mut s = HintState::open(7, &initial, 0, (80, 24), t0).unwrap();
        s.prefix = "a".into();

        // Spinner update on row 0 leaves targets intact (even if a new hash appears elsewhere).
        let t1 = t0 + std::time::Duration::from_millis(50);
        let spinner = [
            ("+ thinking... commit 4b6d216", false),
            ("see https://example.com and src/main.rs:5", false),
        ];
        assert!(s.sync_viewport(0, (80, 24), t1, || spinner.to_vec()));
        assert_eq!(s.targets.len(), 2, "new targets ignored while open");
        assert_eq!(s.prefix, "a");

        // Scroll or resize closes.
        assert!(!s.clone().sync_viewport(3, (80, 24), t1, || spinner.to_vec()));
        assert!(!s.clone().sync_viewport(0, (100, 24), t1, || spinner.to_vec()));

        // Output that moves or edits a labelled target closes.
        let t2 = t1 + std::time::Duration::from_millis(50);
        let moved = [
            ("pushed down", false),
            ("more", false),
            ("see https://example.com and src/main.rs:5", false),
        ];
        assert!(!s.sync_viewport(0, (80, 24), t2, || moved.to_vec()));
    }
}
