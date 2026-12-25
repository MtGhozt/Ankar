//! In-terminal search. Hits are positions in the grid the session already holds;
//! the match list is not a second copy of scrollback.

use std::time::Instant;

use crate::i18n::{t, Key, Language};

pub(crate) const REGEX_MATCH_CAP: usize = 5000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SearchScan {
    pub matches: Vec<Vec<GridHit>>,
    pub invalid: bool,
    pub capped: bool,
}

/// One piece of a match on a single row. `start`/`end` are char indexes in that row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

/// Columns of one row covered by a match. `line` is an alacritty grid line
/// (negative in scrollback). `end_col` is exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GridHit {
    pub line: i32,
    pub start_col: u16,
    pub end_col: u16,
}

/// Substring matches over `lines`, in order. Rows are concatenated with no
/// separator, so a hit can start on one row and finish on the next.
pub(crate) fn find_matches(lines: &[&str], query: &str, case_sensitive: bool) -> Vec<Vec<Span>> {
    let q: Vec<char> = query.chars().collect();
    if q.is_empty() {
        return Vec::new();
    }
    let mut flat = Vec::new();
    for (line, text) in lines.iter().enumerate() {
        for (ch, c) in text.chars().enumerate() {
            flat.push((line, ch, c));
        }
    }
    let n = q.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i + n <= flat.len() {
        let matched = flat[i..i + n].iter().zip(&q).all(|((_, _, c), want)| {
            if case_sensitive {
                c == want
            } else {
                c.eq_ignore_ascii_case(want)
            }
        });
        if matched {
            out.push(spans_of(&flat[i..i + n]));
            i += n;
        } else {
            i += 1;
        }
    }
    out
}

fn spans_of(hit: &[(usize, usize, char)]) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut i = 0;
    while i < hit.len() {
        let line = hit[i].0;
        let start = hit[i].1;
        let mut j = i + 1;
        while j < hit.len() && hit[j].0 == line {
            j += 1;
        }
        spans.push(Span {
            line,
            start,
            end: hit[j - 1].1 + 1,
        });
        i = j;
    }
    spans
}

/// Next (`forward`) or previous index, wrapping at the ends. `None` when there is nothing to select.
pub(crate) fn wrap_step(len: usize, current: usize, forward: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let current = current % len;
    Some(if forward {
        (current + 1) % len
    } else if current == 0 {
        len - 1
    } else {
        current - 1
    })
}

/// One search bar for the focused pane. Closing it drops `matches`, which clears highlights.
#[derive(Default)]
pub(crate) struct TermSearch {
    open: bool,
    query: String,
    case_sensitive: bool,
    use_regex: bool,
    invalid: bool,
    capped: bool,
    active: usize,
    matches: Vec<Vec<GridHit>>,
    scanned_query: String,
    scanned_case: bool,
    scanned_regex: bool,
    scanned_output: Option<Instant>,
    pane: Option<u64>,
    want_focus: bool,
}

impl TermSearch {
    pub(crate) fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open = true;
            self.want_focus = true;
        }
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.case_sensitive = false;
        self.use_regex = false;
        self.invalid = false;
        self.capped = false;
        self.active = 0;
        self.matches.clear();
        self.scanned_query.clear();
        self.scanned_case = false;
        self.scanned_regex = false;
        self.scanned_output = None;
        self.pane = None;
        self.want_focus = false;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn focus_pending(&self) -> bool {
        self.want_focus
    }

    /// Clears the pending focus request and reports whether the bar should take the keyboard.
    pub(crate) fn take_focus_request(&mut self) -> bool {
        let want = self.want_focus;
        self.want_focus = false;
        want
    }

    pub(crate) fn query(&self) -> &str {
        &self.query
    }

    pub(crate) fn query_mut(&mut self) -> &mut String {
        &mut self.query
    }

    pub(crate) fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    pub(crate) fn toggle_case(&mut self) {
        self.case_sensitive = !self.case_sensitive;
    }

    pub(crate) fn use_regex(&self) -> bool {
        self.use_regex
    }

    pub(crate) fn toggle_regex(&mut self) {
        self.use_regex = !self.use_regex;
    }

    pub(crate) fn counter(&self, lang: Language) -> String {
        if self.invalid {
            t(lang, Key::InvalidPattern).to_string()
        } else if self.matches.is_empty() {
            t(lang, Key::NoMatches).to_string()
        } else if self.capped {
            format!("{} / {}+", self.active + 1, REGEX_MATCH_CAP)
        } else {
            format!("{} / {}", self.active + 1, self.matches.len())
        }
    }

    pub(crate) fn hits(&self) -> &[Vec<GridHit>] {
        &self.matches
    }

    pub(crate) fn active(&self) -> usize {
        self.active
    }

    pub(crate) fn active_line(&self) -> Option<i32> {
        self.matches.get(self.active)?.first().map(|h| h.line)
    }

    pub(crate) fn step(&mut self, forward: bool) {
        if let Some(i) = wrap_step(self.matches.len(), self.active, forward) {
            self.active = i;
        }
    }

    pub(crate) fn needs_rescan(&self, pane: u64, output: Instant) -> bool {
        self.query != self.scanned_query
            || self.case_sensitive != self.scanned_case
            || self.use_regex != self.scanned_regex
            || self.pane != Some(pane)
            || self.scanned_output != Some(output)
    }

    /// Stores a fresh scan. Returns true when the view should scroll to the active hit
    /// (query or pane changed, or a case/regex toggle changed which hit is active).
    pub(crate) fn store(&mut self, pane: u64, output: Instant, scan: SearchScan) -> bool {
        let reset_to_first = self.query != self.scanned_query || self.pane != Some(pane);
        let toggle_changed =
            self.case_sensitive != self.scanned_case || self.use_regex != self.scanned_regex;
        let prev_hit = self.matches.get(self.active).cloned();
        self.matches = scan.matches;
        self.invalid = scan.invalid;
        self.capped = scan.capped;
        if self.matches.is_empty() || reset_to_first {
            self.active = 0;
        } else if toggle_changed {
            self.active = match prev_hit.as_ref() {
                Some(prev) => {
                    if let Some(pos) = self.matches.iter().position(|m| m == prev) {
                        pos
                    } else if let Some(p0) = prev.first() {
                        self.matches
                            .iter()
                            .enumerate()
                            .min_by_key(|(_, m)| {
                                m.first()
                                    .map(|h| (h.line.abs_diff(p0.line), h.start_col.abs_diff(p0.start_col)))
                                    .unwrap_or((u32::MAX, u16::MAX))
                            })
                            .map(|(i, _)| i)
                            .unwrap_or(0)
                    } else {
                        0
                    }
                }
                None => 0,
            };
        } else if self.active >= self.matches.len() {
            self.active = 0;
        }
        self.scanned_query.clone_from(&self.query);
        self.scanned_case = self.case_sensitive;
        self.scanned_regex = self.use_regex;
        self.scanned_output = Some(output);
        self.pane = Some(pane);
        reset_to_first
            || (toggle_changed
                && !self.matches.is_empty()
                && self.matches.get(self.active) != prev_hit.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_matches_across_lines_and_respects_case() {
        let lines = ["prehel", "lo end", "Foo foo"];
        let across = find_matches(&lines, "hello", false);
        assert_eq!(
            across,
            vec![vec![
                Span { line: 0, start: 3, end: 6 },
                Span { line: 1, start: 0, end: 2 },
            ]]
        );
        // A character between the rows breaks the span.
        assert!(find_matches(&["a", "x", "b"], "ab", false).is_empty());

        let loose = find_matches(&lines, "foo", false);
        assert_eq!(loose.len(), 2, "case-insensitive hits both Foo and foo");
        assert_eq!(loose[0][0], Span { line: 2, start: 0, end: 3 });
        assert_eq!(loose[1][0], Span { line: 2, start: 4, end: 7 });
        let strict = find_matches(&lines, "foo", true);
        assert_eq!(strict.len(), 1);
        assert_eq!(strict[0][0].start, 4);
        assert!(find_matches(&lines, "", false).is_empty());
    }

    #[test]
    fn navigation_wraps_at_both_ends() {
        assert_eq!(wrap_step(0, 0, true), None);
        assert_eq!(wrap_step(4, 3, true), Some(0));
        assert_eq!(wrap_step(4, 0, false), Some(3));
        assert_eq!(wrap_step(4, 1, true), Some(2));
        assert_eq!(wrap_step(4, 2, false), Some(1));
        assert_eq!(wrap_step(1, 0, true), Some(0));
    }

    #[test]
    fn regex_toggle_triggers_rescan_formats_invalid_and_cap_and_close_resets() {
        let now = Instant::now();
        let mut s = TermSearch::default();
        s.toggle();
        assert!(!s.use_regex(), "literal is the default");
        *s.query_mut() = "err(or)?".into();
        assert!(s.needs_rescan(1, now));
        assert!(s.store(1, now, SearchScan::default()));
        assert!(!s.needs_rescan(1, now));

        s.toggle_regex();
        assert!(s.use_regex());
        assert!(s.needs_rescan(1, now), "toggling regex triggers rescan");

        let hit = vec![GridHit { line: 0, start_col: 0, end_col: 1 }];
        assert!(s.store(
            1,
            now,
            SearchScan {
                matches: vec![hit; REGEX_MATCH_CAP],
                invalid: false,
                capped: true,
            },
        ));
        assert_eq!(s.counter(Language::En), "1 / 5000+");
        s.step(true);
        assert_eq!(s.counter(Language::En), "2 / 5000+");

        *s.query_mut() = "(".into();
        s.store(1, now, SearchScan { matches: Vec::new(), invalid: true, capped: false });
        assert!(s.hits().is_empty());
        assert_eq!(s.counter(Language::En), "Invalid");
        assert_eq!(s.counter(Language::Es), "No válido");

        s.close();
        assert!(!s.use_regex(), "closing resets regex to off");
        assert_eq!(s.counter(Language::En), "0 matches");
        assert_eq!(s.counter(Language::Es), "0 resultados");
    }

    #[test]
    fn toggle_case_or_regex_keeps_current_match_or_picks_nearest() {
        let hit = |line, start_col, end_col| vec![GridHit { line, start_col, end_col }];
        let now = Instant::now();
        let mut s = TermSearch::default();
        *s.query_mut() = "foo".into();
        let h1 = hit(1, 0, 3);
        let h2 = hit(5, 2, 5);
        let h3 = hit(8, 0, 3);
        s.store(
            1,
            now,
            SearchScan {
                matches: vec![h1.clone(), h2.clone(), h3.clone()],
                invalid: false,
                capped: false,
            },
        );
        s.step(true); // active = h2 (index 1)
        assert_eq!(s.active(), 1);

        // Toggle case: h1 disappears, h2 stays at index 0 -> keeps h2!
        s.toggle_case();
        s.store(
            1,
            now,
            SearchScan {
                matches: vec![h2.clone(), h3.clone()],
                invalid: false,
                capped: false,
            },
        );
        assert_eq!(s.active(), 0);
        assert_eq!(s.active_line(), Some(5));

        // Toggle regex: h2 disappears -> picks nearest by (line, col), which is h3 (line 8 vs line 1).
        let h0 = hit(1, 0, 3);
        s.toggle_regex();
        s.store(
            1,
            now,
            SearchScan {
                matches: vec![h0, h3.clone()],
                invalid: false,
                capped: false,
            },
        );
        assert_eq!(s.active(), 1);
        assert_eq!(s.active_line(), Some(8));

        // Changing query text still resets to first match (index 0).
        *s.query_mut() = "bar".into();
        assert!(s.store(
            1,
            now,
            SearchScan {
                matches: vec![hit(0, 0, 3), h3],
                invalid: false,
                capped: false,
            },
        ));
        assert_eq!(s.active(), 0);
        assert_eq!(s.active_line(), Some(0));
    }
}
