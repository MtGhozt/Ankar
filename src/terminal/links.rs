//! URL and `file:line` spans on one terminal row. No disk access.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Osc8Span {
    pub row: u16,
    pub start_col: u16,
    pub end_col: u16,
    pub group: u32,
    pub id: String,
    pub uri: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Osc8Target {
    Url(String),
    File { path: PathBuf, line: Option<u32> },
}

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

pub(crate) fn osc8_span_at(spans: &[Osc8Span], row: u16, col: u16) -> Option<&Osc8Span> {
    spans
        .iter()
        .find(|span| span.row == row && col >= span.start_col && col < span.end_col)
}

pub(crate) fn parse_osc8_target(uri: &str) -> Option<Osc8Target> {
    if uri.chars().count() > 2048 || uri.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    if (uri.starts_with("http://") || uri.starts_with("https://"))
        && super::safe::browser_url_allowed(uri)
    {
        return Some(Osc8Target::Url(uri.to_owned()));
    }
    let (file_uri, line) = split_file_uri_line(uri);
    let path = super::osc::parse_osc7(file_uri)?;
    let path_text = path.to_string_lossy();
    if path_text.chars().any(char::is_control) || !super::safe::local_file_allowed(&path_text) {
        return None;
    }
    Some(Osc8Target::File { path, line })
}

fn split_file_uri_line(uri: &str) -> (&str, Option<u32>) {
    if let Some((base, suffix)) = uri.rsplit_once("#L") {
        if !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()) {
            return (base, suffix.parse().ok());
        }
    }
    if let Some((base, suffix)) = uri.rsplit_once(':') {
        if uri.starts_with("file://") && !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()) {
            return (base, suffix.parse().ok());
        }
    }
    (uri, None)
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

/// Join a detected relative path to the pane cwd; absolute paths are unchanged.
pub(crate) fn resolve_local_path(cwd: Option<&Path>, raw: &str) -> PathBuf {
    let raw_path = Path::new(raw);
    if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        cwd.map_or_else(|| raw_path.to_path_buf(), |c| c.join(raw_path))
    }
}

/// `http://` and `https://` spans. Indices are char offsets. Trailing punctuation is trimmed
/// unless `)` / `]` are balanced inside the URL (Wikipedia-style).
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
        let start = i;
        let mut end = i + scheme;
        while end < chars.len() && !chars[end].is_whitespace() {
            end += 1;
        }
        let trim = trim_url_end(&chars, start, end);
        if trim > start + scheme {
            out.push(UrlHit {
                start,
                end: trim,
                url: chars[start..trim].iter().collect(),
            });
        }
        i = end.max(i + 1);
    }
    out
}

/// `path`, `path:line`, or `path:line:col`. Relative (`src/a.rs`, `./a.ts`, `file.rs`) and `C:\...`.
pub(crate) fn parse_file_token(token: &str) -> Option<FileHit> {
    parse_file_path_token(token, false)
}

fn parse_file_path_token(token: &str, allow_spaces: bool) -> Option<FileHit> {
    if token.is_empty() || token.contains("://") {
        return None;
    }
    if !allow_spaces && token.chars().any(char::is_whitespace) {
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
    let (start, end, token, allow_spaces) =
        if let Some((start, end, token)) = quoted_token_at(line, col) {
            (start, end, token, true)
        } else {
            let (start, end, token) = token_at(line, col)?;
            (start, end, token, false)
        };
    let file = if allow_spaces {
        parse_file_path_token(&token, true)?
    } else {
        parse_file_token(&token)?
    };
    Some(LinkAt::File { start, end, file })
}

fn trim_url_end(chars: &[char], start: usize, end: usize) -> usize {
    let mut trim = end;
    while trim > start {
        let c = chars[trim - 1];
        match c {
            '.' | ',' | ';' | '\'' | '"' => trim -= 1,
            ')' => {
                let slice = &chars[start..trim];
                let open = slice.iter().filter(|&&x| x == '(').count();
                let close = slice.iter().filter(|&&x| x == ')').count();
                if close > open {
                    trim -= 1;
                } else {
                    break;
                }
            }
            ']' => {
                let slice = &chars[start..trim];
                let open = slice.iter().filter(|&&x| x == '[').count();
                let close = slice.iter().filter(|&&x| x == ']').count();
                if close > open {
                    trim -= 1;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    trim
}

fn quoted_token_at(line: &str, col: usize) -> Option<(usize, usize, String)> {
    let chars: Vec<char> = line.chars().collect();
    if col >= chars.len() {
        return None;
    }
    let mut i = 0;
    while i < chars.len() {
        let q = chars[i];
        if q != '"' && q != '\'' {
            i += 1;
            continue;
        }
        let open = i;
        i += 1;
        let inner_start = i;
        while i < chars.len() && chars[i] != q {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let inner_end = i;
        i += 1;
        if col >= open && col <= inner_end {
            let token: String = chars[inner_start..inner_end].iter().collect();
            if token.is_empty() {
                continue;
            }
            return Some((inner_start, inner_end, token));
        }
    }
    None
}

fn token_at(line: &str, col: usize) -> Option<(usize, usize, String)> {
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

fn looks_like_path(path: &str) -> bool {
    let b = path.as_bytes();
    if b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && matches!(b[2], b'\\' | b'/')
    {
        return true;
    }
    if path.contains('/') || path.contains('\\') {
        return true;
    }
    looks_like_bare_file(path)
}

fn looks_like_bare_file(path: &str) -> bool {
    let Some((stem, ext)) = path.rsplit_once('.') else {
        return false;
    };
    if ext.is_empty() || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    if ext.bytes().all(|b| b.is_ascii_digit())
        || stem.bytes().all(|b| b.is_ascii_digit()) && ext.as_bytes()[0].is_ascii_digit()
    {
        return false;
    }
    if stem.is_empty() {
        return path.len() > 1;
    }
    stem.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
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

/// When `Some`, opening the URL in a browser should show a confirmation naming this host.
pub(crate) fn deceptive_url_host(url: &str) -> Option<String> {
    let (authority, has_userinfo) = parse_url_authority(url)?;
    let host = authority_host(authority)?;
    if has_userinfo || host_looks_deceptive(&host) {
        Some(host)
    } else {
        None
    }
}

fn parse_url_authority(url: &str) -> Option<(&str, bool)> {
    let rest = url.split_once("://")?.1;
    if rest.is_empty() {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    (!authority.is_empty()).then_some((authority, authority.contains('@')))
}

fn authority_host(authority: &str) -> Option<String> {
    let host_port = authority.rsplit('@').next()?;
    if let Some(inner) = host_port
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
    {
        return (!inner.is_empty()).then(|| inner.to_string());
    }
    let host = host_port.split(':').next()?;
    (!host.is_empty()).then(|| host.to_string())
}

fn host_looks_deceptive(host: &str) -> bool {
    if host.to_ascii_lowercase().contains("xn--") {
        return true;
    }
    if !host.is_ascii() {
        return true;
    }
    looks_like_ipv4(host) || looks_like_ipv6(host)
}

fn looks_like_ipv4(host: &str) -> bool {
    let parts = host.split('.');
    let mut count = 0usize;
    for part in parts {
        if part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        let Ok(n) = part.parse::<u16>() else {
            return false;
        };
        if n > 255 {
            return false;
        }
        count += 1;
    }
    count == 4
}

fn looks_like_ipv6(host: &str) -> bool {
    host.contains(':')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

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
            ("see http://example.com);", "http://example.com"),
            ("https://example.com/a.b/c", "https://example.com/a.b/c"),
        ];
        for (line, want) in cases {
            let hits = extract_urls(line);
            assert_eq!(hits.len(), 1, "{line}");
            assert_eq!(hits[0].url, want, "{line}");
        }
        let dotted = "https://example.com.";
        assert!(link_at(dotted, dotted.chars().count() - 1).is_none());
        assert!(extract_urls("foohttps://example.com").is_empty());
    }

    #[test]
    fn urls_keep_balanced_trailing_parenthesis() {
        let wiki = "https://en.wikipedia.org/wiki/Foo_(bar)";
        let hits = extract_urls(wiki);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, wiki);

        let extra = "read https://example.com/x)";
        let hits = extract_urls(extra);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, "https://example.com/x");

        let nested = "(https://example.com/a(b)c)";
        let hits = extract_urls(nested);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, "https://example.com/a(b)c");
    }

    #[test]
    fn quoted_paths_with_spaces() {
        let line = r#"open "C:\My Folder\file.txt""#;
        let col = line.find('M').unwrap();
        match link_at(line, col) {
            Some(LinkAt::File { file, start, end }) => {
                assert_eq!(file.path, r"C:\My Folder\file.txt");
                assert_eq!(file.line, None);
                assert_eq!(start, 6);
                assert_eq!(end, 27);
            }
            other => panic!("expected file link, got {other:?}"),
        }

        let rel = r#"see "src/my module/app.rs:12""#;
        let col = rel.find('m').unwrap();
        let file = link_at(rel, col).and_then(|l| match l {
            LinkAt::File { file, .. } => Some(file),
            _ => None,
        });
        assert_eq!(
            file,
            Some(FileHit {
                path: "src/my module/app.rs".into(),
                line: Some(12),
                col: None,
            })
        );
    }

    #[test]
    fn bare_relative_file_tokens() {
        assert_eq!(
            parse_file_token("file.rs"),
            Some(FileHit {
                path: "file.rs".into(),
                line: None,
                col: None,
            })
        );
        assert_eq!(
            parse_file_token("file.rs:42"),
            Some(FileHit {
                path: "file.rs".into(),
                line: Some(42),
                col: None,
            })
        );
        assert_eq!(
            parse_file_token("src/app.rs:42"),
            Some(FileHit {
                path: "src/app.rs".into(),
                line: Some(42),
                col: None,
            })
        );
        assert!(parse_file_token("v1.2.3:4").is_none());
        assert!(parse_file_token("not_a_path").is_none());
    }

    #[test]
    fn numeric_extensions_are_not_bare_file_links() {
        for token in ["4.1", "v4.1", "16.6", "2.9s"] {
            assert_eq!(parse_file_token(token), None, "{token}");
            assert_eq!(link_at(token, 0), None, "{token}");
        }
        for token in ["file.rs", "a.7z", "2024.md"] {
            assert!(parse_file_token(token).is_some(), "{token}");
            assert!(matches!(link_at(token, 0), Some(LinkAt::File { .. })), "{token}");
        }
    }

    #[test]
    fn resolve_relative_against_cwd() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let main = resolve_local_path(Some(root), "src/main.rs");
        assert!(main.is_file(), "{}", main.display());
        let missing = resolve_local_path(Some(root), "src/no_such_file_ankar_test.rs");
        assert!(!missing.is_file());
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

    #[test]
    fn echo_double_quoted_path_with_spaces() {
        let line = r#""C:\Temp\Carpeta Con Espacios\algo.txt""#;
        let col = line.find('C').unwrap();
        match link_at(line, col) {
            Some(LinkAt::File { file, start, end }) => {
                assert_eq!(file.path, r"C:\Temp\Carpeta Con Espacios\algo.txt");
                assert_eq!(start, 1);
                assert_eq!(end, 38);
                assert!(file.line.is_none());
            }
            other => panic!("expected file link, got {other:?}"),
        }
    }

    #[test]
    fn deceptive_url_hosts() {
        assert_eq!(
            deceptive_url_host("https://example.com/a").as_deref(),
            None
        );
        assert_eq!(
            deceptive_url_host("http://127.0.0.1/x").as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(
            deceptive_url_host("https://[::1]/x").as_deref(),
            Some("::1")
        );
        assert_eq!(
            deceptive_url_host("https://xn--fo-fka.example").as_deref(),
            Some("xn--fo-fka.example")
        );
        assert_eq!(
            deceptive_url_host("https://münchen.example/x").as_deref(),
            Some("münchen.example")
        );
        assert_eq!(
            deceptive_url_host("https://user:pass@example.com/x").as_deref(),
            Some("example.com")
        );
    }

    #[test]
    fn osc8_targets_accept_safe_urls_and_local_files_only() {
        assert_eq!(
            parse_osc8_target("https://example.com"),
            Some(Osc8Target::Url("https://example.com".into()))
        );
        assert_eq!(
            parse_osc8_target("file:///C:/a%20b.txt#L7"),
            Some(Osc8Target::File {
                path: PathBuf::from("C:/a b.txt"),
                line: Some(7),
            })
        );
        assert_eq!(
            parse_osc8_target("file:///C:/a%20b.txt:9"),
            Some(Osc8Target::File {
                path: PathBuf::from("C:/a b.txt"),
                line: Some(9),
            })
        );
        for uri in [
            "file://server/C:/x",
            "javascript:alert(1)",
            "mailto:x@y",
            "https://example.com/\u{1b}",
            "https://example.com/a b",
        ] {
            assert_eq!(parse_osc8_target(uri), None, "{uri:?}");
        }
        assert_eq!(parse_osc8_target(&format!("https://x/{}", "a".repeat(2048))), None);
    }

    #[test]
    fn osc8_cell_target_takes_priority_over_the_visible_url() {
        let visible = "https://visible.example";
        let span = Osc8Span {
            row: 0,
            start_col: 0,
            end_col: visible.len() as u16,
            group: 0,
            id: "link-1".into(),
            uri: "https://real.example/target".into(),
        };
        assert_eq!(extract_urls(visible)[0].url, visible);
        assert_eq!(osc8_span_at(&[span], 0, 4).unwrap().uri, "https://real.example/target");
    }
}