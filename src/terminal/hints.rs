#![allow(dead_code)]
//! Keyboard hint target detection and labelling over the visible viewport.
//! Pure grid-text scan: no disk access and no UI dependencies.

use super::{
    links::{self, LinkAt},
    safe,
};

const ALPHABET: &[u8; 26] = b"asdfghjklqwertyuiopzxcvbnm";
const MAX_HINTS: usize = ALPHABET.len() * ALPHABET.len();

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HintKind {
    Url,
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
pub(crate) fn find_hints<S: AsRef<str>>(rows: &[(S, bool)]) -> Vec<HintTarget> {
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

    let labels = make_labels(raw_targets.len());
    raw_targets
        .into_iter()
        .zip(labels)
        .map(|((kind, text, spans), label)| HintTarget { kind, text, label, spans })
        .collect()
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
            Some(LinkAt::File { start, end, file }) => {
                if safe::local_file_allowed(&file.path) && end > start {
                    out.push(Candidate {
                        start,
                        end,
                        kind: HintKind::File { path: file.path, line: file.line },
                    });
                    col = if start > col { end + 1 } else { end.max(col + 1) };
                } else {
                    col = next_token_probe(chars, col);
                }
            }
            None => {
                col = next_token_probe(chars, col);
            }
        }
    }
    out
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
}
