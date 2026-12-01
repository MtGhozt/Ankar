//! URL and `file:line` spans on one terminal row. No disk access.

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UrlHit {
    pub start: usize,
    pub end: usize,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileHit {
    pub path: String,
    pub line: Option<u32>,
    pub col: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LinkAt {
    Url(UrlHit),
    File {
        start: usize,
        end: usize,
        file: FileHit,
    },
}

impl LinkAt {
    pub(crate) fn start(&self) -> usize {
        match self {
            Self::Url(url) => url.start,
            Self::File { start, .. } => *start,
        }
    }

    pub(crate) fn end(&self) -> usize {
        match self {
            Self::Url(url) => url.end,
            Self::File { end, .. } => *end,
        }
    }
}

/// `http://` and `https://` spans. Indices are char offsets. Trailing `. , ) ] ' "` is excluded.
pub(crate) fn extract_urls(line: &str) -> Vec<UrlHit> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let scheme = if has_prefix(&chars, i, "https://") {
            8
        } else if has_prefix(&chars, i, "http://") {
            7
        } else {
            i += 1;
            continue;
        };
        if i > 0 && chars[i - 1].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        let mut end = i + scheme;
        while end < chars.len() && !chars[end].is_whitespace() {
            end += 1;
        }
        // shortcut: a URL that itself ends in ) or ] loses that character; upgrade if balanced brackets matter
        let mut trim = end;
        while trim > i + scheme && is_trail(chars[trim - 1]) {
            trim -= 1;
        }
        if trim > i + scheme {
            out.push(UrlHit {
                start: i,
                end: trim,
                url: chars[i..trim].iter().collect(),
            });
        }
        i = end.max(i + 1);
    }
    out
}

/// `path`, `path:line`, or `path:line:col`. Relative (`src/a.rs`, `./a.ts`) and `C:\...`.
pub(crate) fn parse_file_token(token: &str) -> Option<FileHit> {
    if token.is_empty() || token.contains("://") || token.chars().any(char::is_whitespace) {
        return None;
    }
    let (path, line, col) = split_line_col(token);
    if !looks_like_path(path) {
        return None;
    }
    Some(FileHit {
        path: path.to_string(),
        line,
        col,
    })
}

/// Link whose span covers `col` (char offset). Punctuation wrapped around the token is not part of the span.
pub(crate) fn link_at(line: &str, col: usize) -> Option<LinkAt> {
    for url in extract_urls(line) {
        if col >= url.start && col < url.end {
            return Some(LinkAt::Url(url));
        }
    }
    let (start, end, token) = token_at(line, col)?;
    let file = parse_file_token(&token)?;
    Some(LinkAt::File { start, end, file })
}

fn token_at(line: &str, col: usize) -> Option<(usize, usize, String)> {
    // shortcut: tokens end at whitespace, so a path with spaces is not a link; upgrade if quoted paths show up
    let chars: Vec<char> = line.chars().collect();
    if col >= chars.len() || chars[col].is_whitespace() {
        return None;
    }
    let mut start = col;
    while start > 0 && !chars[start - 1].is_whitespace() {
        start -= 1;
    }
    let mut end = col + 1;
    while end < chars.len() && !chars[end].is_whitespace() {
        end += 1;
    }
    while start < end && is_lead(chars[start]) {
        start += 1;
    }
    while end > start && is_trail(chars[end - 1]) {
        end -= 1;
    }
    if col < start || col >= end {
        return None;
    }
    Some((start, end, chars[start..end].iter().collect()))
}

fn split_line_col(s: &str) -> (&str, Option<u32>, Option<u32>) {
    let Some(i) = s.rfind(':') else {
        return (s, None, None);
    };
    let Some(n) = digits(&s[i + 1..]) else {
        return (s, None, None);
    };
    let head = &s[..i];
    if let Some(j) = head.rfind(':') {
        if let Some(line) = digits(&head[j + 1..]) {
            let path = &head[..j];
            if !path.is_empty() && !is_bare_drive(path) {
                return (path, Some(line), Some(n));
            }
        }
    }
    if head.is_empty() || is_drive_colon(s, i) {
        return (s, None, None);
    }
    (head, Some(n), None)
}

fn digits(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u32 = s.parse().ok()?;
    (n >= 1).then_some(n)
}

fn is_drive_colon(s: &str, colon: usize) -> bool {
    colon == 1
        && s.as_bytes().first().is_some_and(|b| b.is_ascii_alphabetic())
        && matches!(s.as_bytes().get(2), Some(b'\\' | b'/'))
}

fn is_bare_drive(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() == 1 && b[0].is_ascii_alphabetic()
}

/// A separator, or a `C:\` / `C:/` prefix. Bare `file.rs:10` is not a path.
fn looks_like_path(path: &str) -> bool {
    let b = path.as_bytes();
    if b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && matches!(b[2], b'\\' | b'/')
    {
        return true;
    }
    path.contains('/') || path.contains('\\')
}

fn has_prefix(chars: &[char], at: usize, prefix: &str) -> bool {
    let mut rest = chars[at..].iter().copied();
    prefix.chars().all(|c| rest.next() == Some(c))
}

fn is_lead(c: char) -> bool {
    matches!(c, '(' | '[' | '\'' | '"' | '<')
}

fn is_trail(c: char) -> bool {
    matches!(c, '.' | ',' | ')' | ']' | '\'' | '"')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_drop_trailing_punctuation() {
        let cases = [
            ("https://example.com.", "https://example.com"),
            ("https://example.com,", "https://example.com"),
            ("(https://example.com)", "https://example.com"),
            ("[https://example.com]", "https://example.com"),
            ("'https://example.com'", "https://example.com"),
            ("\"https://example.com\"", "https://example.com"),
            ("see http://example.com).", "http://example.com"),
            ("https://example.com/a.b/c", "https://example.com/a.b/c"),
        ];
        for (line, want) in cases {
            let hits = extract_urls(line);
            assert_eq!(hits.len(), 1, "{line}");
            assert_eq!(hits[0].url, want, "{line}");
            let got: String = line
                .chars()
                .skip(hits[0].start)
                .take(hits[0].end - hits[0].start)
                .collect();
            assert_eq!(got, want, "{line}");
        }
        let dotted = "https://example.com.";
        assert!(link_at(dotted, dotted.chars().count() - 1).is_none());
        assert!(extract_urls("foohttps://example.com").is_empty());
    }

    #[test]
    fn file_line_and_file_line_col() {
        assert_eq!(
            parse_file_token("src/app.rs:142"),
            Some(FileHit {
                path: "src/app.rs".into(),
                line: Some(142),
                col: None,
            })
        );
        assert_eq!(
            parse_file_token("src/app.rs:142:5"),
            Some(FileHit {
                path: "src/app.rs".into(),
                line: Some(142),
                col: Some(5),
            })
        );
        assert_eq!(
            parse_file_token("./foo/bar.ts:20"),
            Some(FileHit {
                path: "./foo/bar.ts".into(),
                line: Some(20),
                col: None,
            })
        );
        assert_eq!(
            parse_file_token(r"C:\foo\bar.rs:10:5"),
            Some(FileHit {
                path: r"C:\foo\bar.rs".into(),
                line: Some(10),
                col: Some(5),
            })
        );
        assert_eq!(
            parse_file_token(r"C:\foo\bar.rs"),
            Some(FileHit {
                path: r"C:\foo\bar.rs".into(),
                line: None,
                col: None,
            })
        );
        assert!(parse_file_token("foo.rs:10").is_none());

        let wrapped = "(src/app.rs:142),";
        match link_at(wrapped, 1) {
            Some(LinkAt::File { file, start, .. }) => {
                assert_eq!(start, 1);
                assert_eq!(file.path, "src/app.rs");
                assert_eq!(file.line, Some(142));
                assert_eq!(file.col, None);
            }
            other => panic!("expected file, got {other:?}"),
        }
        assert!(link_at(wrapped, 0).is_none());
    }
}
