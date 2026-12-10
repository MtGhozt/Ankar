//! Installed monospace faces for the terminal font picker (Windows).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Names suitable for the Appearance font list (Hack first when present).
pub fn monospace_font_names() -> &'static [String] {
    static CACHE: OnceLock<Vec<String>> = OnceLock::new();
    CACHE.get_or_init(collect_monospace_fonts).as_slice()
}

fn collect_monospace_fonts() -> Vec<String> {
    let mut names = vec!["Hack".to_string()];
    let dir = fonts_dir();
    if let Ok(read) = std::fs::read_dir(&dir) {
        for entry in read.flatten() {
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"))
                .unwrap_or(false);
            if !ext {
                continue;
            }
            if !is_monospace_font_file(&path) && !filename_mono_hint(&path) {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let label = stem.replace('-', " ");
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&label)) {
                names.push(label);
            }
        }
    }
    names.sort_by(|a, b| {
        if a.eq_ignore_ascii_case("Hack") {
            std::cmp::Ordering::Less
        } else if b.eq_ignore_ascii_case("Hack") {
            std::cmp::Ordering::Greater
        } else {
            a.to_lowercase().cmp(&b.to_lowercase())
        }
    });
    names
}

/// Resolve a display name to a `.ttf` / `.otf` under `%WINDIR%\Fonts`.
pub fn resolve_font_file(display_name: &str) -> Option<PathBuf> {
    if display_name.eq_ignore_ascii_case("Hack") {
        return None;
    }
    let dir = fonts_dir();
    let target = display_name.to_lowercase().replace(' ', "");
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase()
            .replace(' ', "");
        if stem == target || stem.contains(&target) || target.contains(&stem) {
            return path.is_file().then_some(path);
        }
    }
    None
}

fn fonts_dir() -> PathBuf {
    std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts")
}

/// True when the font file sets the TTF `head` fixed-pitch flag.
pub fn is_monospace_font_file(path: &Path) -> bool {
    std::fs::read(path)
        .ok()
        .filter(|b| ttf_fixed_pitch(b))
        .is_some()
}

/// `head.flags` bit 1 — fixed-pitch.
pub fn ttf_fixed_pitch(bytes: &[u8]) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let mut head_off = None;
    for i in 0..num_tables {
        let base = 12 + i * 16;
        if base + 16 > bytes.len() {
            break;
        }
        let tag = &bytes[base..base + 4];
        if tag == b"head" {
            head_off = Some(u32::from_be_bytes([
                bytes[base + 8],
                bytes[base + 9],
                bytes[base + 10],
                bytes[base + 11],
            ]) as usize);
            break;
        }
    }
    let Some(off) = head_off else {
        return false;
    };
    if off + 18 > bytes.len() {
        return false;
    }
    let flags = u16::from_be_bytes([bytes[off + 16], bytes[off + 17]]);
    flags & 0x0002 != 0
}

pub fn filename_mono_hint(path: &Path) -> bool {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    [
        "hack", "cascadia", "consolas", "courier", "jetbrains", "fira", "source", "ubuntu",
        "iosevka", "droid", "lucida", "monaco", "menlo",
    ]
    .iter()
    .any(|h| name.contains(h))
}

const ACCENT_SWATCHES: &[&str] = &["#EDEDED", "#0F8CEC", "#C4A882", "#8C8C8C"];

/// Map a stored accent to a legal swatch id (red becomes white).
pub fn normalize_accent(hex: &str) -> &'static str {
    let h = hex.trim();
    if h.eq_ignore_ascii_case("#E5312B") {
        return "#EDEDED";
    }
    ACCENT_SWATCHES
        .iter()
        .find(|id| id.eq_ignore_ascii_case(h))
        .copied()
        .unwrap_or("#EDEDED")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ttf_head_fixed_pitch_flag() {
        let mut bytes = vec![0u8; 64];
        bytes[4..6].copy_from_slice(&1u16.to_be_bytes());
        bytes[12..16].copy_from_slice(b"head");
        bytes[20..24].copy_from_slice(&32u32.to_be_bytes());
        bytes[48..50].copy_from_slice(&0x0002u16.to_be_bytes());
        assert!(ttf_fixed_pitch(&bytes));
        bytes[48..50].copy_from_slice(&0u16.to_be_bytes());
        assert!(!ttf_fixed_pitch(&bytes));
    }

    #[test]
    fn accent_normalization_rejects_red_and_maps_unknown_to_white() {
        assert_eq!(normalize_accent("#E5312B"), "#EDEDED");
        assert_eq!(normalize_accent("#EDEDED"), "#EDEDED");
        assert_eq!(normalize_accent("#0F8CEC"), "#0F8CEC");
        assert_eq!(normalize_accent("#ABCDEF"), "#EDEDED");
    }

    #[test]
    fn hack_is_always_listed() {
        assert!(monospace_font_names()
            .iter()
            .any(|n| n.eq_ignore_ascii_case("Hack")));
    }
}