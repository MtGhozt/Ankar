//! Filters for text that comes from the user (paste) or the program (OSC).

/// OSC 52 writes larger than this are dropped.
pub(crate) const OSC52_MAX: usize = 1024 * 1024;
pub(crate) const TITLE_MAX: usize = 256;
pub(crate) const NOTICE_MAX: usize = 512;

/// Drop ESC and other C0 controls so a paste cannot close bracketed paste (`\x1b[201~`)
/// or send an escape sequence. Tab and newlines stay.
pub(crate) fn sanitize_paste(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '\t' || c == '\n' || c == '\r' {
            out.push(c);
        } else if (c as u32) < 0x20 || c == '\u{7f}' {
            continue;
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) fn paste_is_multiline(text: &str) -> bool {
    text.contains('\n') || text.contains('\r')
}

/// What a paste shortcut should do. Text wins, then Explorer file drops, then the raw key.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PasteAction {
    Text,
    Paths(String),
    PassKey,
}

/// `has_text` is CF_UNICODETEXT. `files` are CF_HDROP paths. `has_other` is an image or anything else.
pub(crate) fn paste_action(has_text: bool, files: &[String], has_other: bool) -> PasteAction {
    let paths = format_dropped_paths(files);
    match (has_text, paths.is_empty(), has_other) {
        (true, _, _) => PasteAction::Text,
        (false, false, _) => PasteAction::Paths(paths),
        (false, true, _) => PasteAction::PassKey,
    }
}

fn format_dropped_paths(files: &[String]) -> String {
    files
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| {
            if p.contains(' ') {
                format!("\"{p}\"")
            } else {
                p.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lines a multiline paste would insert. A trailing break does not add an empty line.
pub(crate) fn paste_line_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let b = text.as_bytes();
    let mut n = 1usize;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\n' || b[i] == b'\r' {
            n += 1;
            if b[i] == b'\r' && i + 1 < b.len() && b[i + 1] == b'\n' {
                i += 1;
            }
            if i + 1 == b.len() {
                n -= 1;
            }
        }
        i += 1;
    }
    n.max(1)
}

/// `http://` and `https://` only, with no whitespace or control characters.
pub(crate) fn browser_url_allowed(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if rest.is_empty()
        || (!scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https"))
        || !scheme.bytes().all(|b| b.is_ascii_alphabetic())
    {
        return false;
    }
    !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// A terminal token that may be opened as a local file. Schemes and UNC paths are not.
pub(crate) fn local_file_allowed(raw: &str) -> bool {
    if raw.is_empty() || raw.chars().any(|c| c.is_control()) {
        return false;
    }
    if raw.chars().any(char::is_whitespace) && !local_path_may_contain_spaces(raw) {
        return false;
    }
    if raw.contains("://") || raw.starts_with('\\') || raw.starts_with("//") {
        return false;
    }
    if let Some(idx) = raw.find(':') {
        let drive = idx == 1
            && raw.as_bytes()[0].is_ascii_alphabetic()
            && matches!(raw.as_bytes().get(2), Some(b'\\' | b'/'));
        if !drive || raw[idx + 1..].contains(':') {
            return false;
        }
    }
    true
}

/// Windows drive paths and anything with a path separator may include spaces.
fn local_path_may_contain_spaces(raw: &str) -> bool {
    let b = raw.as_bytes();
    (b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && matches!(b.get(2), Some(b'\\' | b'/')))
        || raw.contains('\\')
        || raw.contains('/')
}

/// Resolved path is a local disk file, not `\\server\...` or a device path.
pub(crate) fn openable_local_file(path: &std::path::Path) -> bool {
    use std::path::{Component, Prefix};
    match path.components().next() {
        Some(Component::Prefix(p)) => matches!(
            p.kind(),
            Prefix::Disk(_) | Prefix::VerbatimDisk(_)
        ),
        Some(Component::RootDir | Component::CurDir | Component::Normal(_)) => true,
        _ => false,
    }
}

/// Strip control characters and cap to `max_chars` (titles 256, notice bodies 512).
pub(crate) fn sanitize_osc_text(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_control() {
            continue;
        }
        if out.chars().count() >= max_chars {
            break;
        }
        out.push(c);
    }
    out
}

/// OSC 9 message, or OSC 777 `notify`. ConPTY progress (`9;4`) and cwd (`9;9`) are not notices.
pub(crate) fn osc_notification(payload: &str) -> Option<String> {
    if let Some(rest) = payload.strip_prefix("9;") {
        if rest.starts_with("4;") || rest.starts_with("9;") {
            return None;
        }
        let text = sanitize_osc_text(rest, NOTICE_MAX);
        return (!text.is_empty()).then_some(text);
    }
    let rest = payload.strip_prefix("777;")?;
    let mut parts = rest.splitn(3, ';');
    if !parts.next()?.eq_ignore_ascii_case("notify") {
        return None;
    }
    let title = parts.next().unwrap_or("");
    let text = match parts.next() {
        Some(body) => sanitize_osc_text(body, NOTICE_MAX),
        None => sanitize_osc_text(title, TITLE_MAX),
    };
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_strips_esc_and_c0_but_keeps_tab_and_newlines() {
        let raw = "a\x1b[201~b\x00c\td\ne\rf\x7fg";
        assert_eq!(sanitize_paste(raw), "a[201~bc\td\ne\rfg");
        assert!(!sanitize_paste("\x1b[201~").contains('\u{1b}'));
    }

    #[test]
    fn paste_action_prefers_text_then_paths_then_the_key() {
        assert_eq!(
            paste_action(true, &["C:\\a".into()], true),
            PasteAction::Text
        );
        assert_eq!(
            paste_action(false, &["C:\\a".into(), "D:\\b".into()], false),
            PasteAction::Paths("C:\\a D:\\b".into())
        );
        assert_eq!(paste_action(false, &[], true), PasteAction::PassKey);
        assert_eq!(paste_action(false, &[], false), PasteAction::PassKey);
    }

    #[test]
    fn paste_action_quotes_paths_that_contain_spaces() {
        assert_eq!(
            paste_action(
                false,
                &["C:\\a".into(), "C:\\My Files\\b".into()],
                false
            ),
            PasteAction::Paths("C:\\a \"C:\\My Files\\b\"".into())
        );
    }

    #[test]
    fn multiline_paste_detects_breaks_and_counts_lines() {
        assert!(!paste_is_multiline("one line"));
        assert!(paste_is_multiline("a\nb"));
        assert!(paste_is_multiline("a\rb"));
        assert_eq!(paste_line_count("solo"), 1);
        assert_eq!(paste_line_count("a\nb\nc"), 3);
        assert_eq!(paste_line_count("a\r\nb\r\n"), 2);
        assert_eq!(paste_line_count("a\n"), 1);
    }

    #[test]
    fn link_allowlist_accepts_http_and_local_files_only() {
        assert!(browser_url_allowed("https://example.com/a"));
        assert!(browser_url_allowed("http://127.0.0.1:9/x"));
        assert!(browser_url_allowed("HTTP://Example.com"));
        for rejected in [
            "file:///C:/Windows/notepad.exe",
            "javascript:alert(1)",
            "ms-settings:privacy",
            "search-ms:query=foo",
            "cmd:/c calc",
            "powershell:Start-Process",
            "http://bad host",
            "http://bad\n.com",
            "https://bad\u{1b}.com",
            "http://",
            r"\\server\share",
        ] {
            assert!(!browser_url_allowed(rejected), "{rejected}");
        }
        assert!(local_file_allowed(r"src\main.rs"));
        assert!(local_file_allowed(r"C:\Programacion\Terminal\Cargo.toml"));
        assert!(local_file_allowed(
            r"C:\Temp\Carpeta Con Espacios\algo.txt"
        ));
        assert!(local_file_allowed("./a.ts"));
        for rejected in [
            r"\\server\share\a.txt",
            "//server/share/a",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ms-settings:display",
            "search-ms:query=x",
            "cmd:calc",
            "powershell:evil",
            "http://example.com",
            "a file.rs",
            "C:\\a\u{1b}.txt",
        ] {
            assert!(!local_file_allowed(rejected), "{rejected}");
        }
        assert!(openable_local_file(std::path::Path::new(
            r"C:\Programacion\Terminal\Cargo.toml"
        )));
        assert!(!openable_local_file(std::path::Path::new(r"\\server\share\a.txt")));
    }

    #[test]
    fn title_and_notice_text_drops_controls_and_caps_length() {
        assert_eq!(sanitize_osc_text("hi\x1b[0m\nthere\t", TITLE_MAX), "hi[0mthere");
        assert_eq!(sanitize_osc_text(&"x".repeat(300), TITLE_MAX).chars().count(), TITLE_MAX);
        assert_eq!(sanitize_osc_text(&"y".repeat(600), NOTICE_MAX).chars().count(), NOTICE_MAX);
        assert_eq!(osc_notification("9;hello\x1b world").as_deref(), Some("hello world"));
        assert_eq!(osc_notification("9;4;1;50"), None);
        assert_eq!(osc_notification(r"9;9;C:\Users\Matías\a & b"), None);
        let body = format!("777;notify;Title;{}", "z".repeat(600));
        assert_eq!(osc_notification(&body).unwrap().chars().count(), NOTICE_MAX);
        assert_eq!(
            osc_notification("777;notify;ti\ntle").as_deref(),
            Some("title")
        );
    }
}
