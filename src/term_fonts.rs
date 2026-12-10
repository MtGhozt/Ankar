//! Installed font families for the terminal font picker.
//!
//! GDI supplies one name per family (not Bold/Italic files). The Fonts registry
//! supplies the file path. Font bytes are read only for the face the user selects.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, LPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, EnumFontFamiliesExW, GetDC, GetFontData, ReleaseDC, SelectObject,
    ANTIALIASED_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE,
    FIXED_PITCH, FW_NORMAL, LOGFONTW, OUT_DEFAULT_PRECIS, TEXTMETRICW,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, KEY_WOW64_64KEY, REG_EXPAND_SZ, REG_SZ,
};

const FONTS_KEY: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts";
const GDI_ERROR: u32 = 0xFFFF_FFFF;

/// Longer suffixes first so "Bold Italic" is not classified as only "Italic".
const STYLE_SUFFIXES: &[&str] = &[
    " bold italic",
    " bold oblique",
    " semi bold",
    " semi light",
    " extra bold",
    " extra light",
    " demi bold",
    " extrabold",
    " extralight",
    " semibold",
    " semilight",
    " demibold",
    " regular",
    " oblique",
    " italic",
    " medium",
    " light",
    " bold",
    " thin",
];

pub struct InstalledFonts {
    pub mono: Vec<String>,
    pub other: Vec<String>,
    paths: HashMap<String, PathBuf>,
}

/// Family names grouped for the picker. Cached; does not read font bytes.
pub fn installed_fonts() -> &'static InstalledFonts {
    static CACHE: OnceLock<InstalledFonts> = OnceLock::new();
    CACHE.get_or_init(collect_installed)
}

/// Bytes of one installed face, or `None` for bundled Hack and unreadable files.
/// Never walks every installed font into memory.
pub fn load_face_bytes(family: &str) -> Option<Vec<u8>> {
    if family.eq_ignore_ascii_case("Hack") {
        return None;
    }
    if let Some(path) = resolve_font_file(family) {
        if let Ok(bytes) = std::fs::read(&path) {
            if outline_font(&bytes) {
                return Some(bytes);
            }
        }
    }
    gdi_face_bytes(family).filter(|bytes| outline_font(bytes))
}

/// Path of the regular file for a family, including old filename-stem config values.
pub fn resolve_font_file(display_name: &str) -> Option<PathBuf> {
    if display_name.eq_ignore_ascii_case("Hack") {
        return None;
    }
    let fonts = installed_fonts();
    let key = display_name.to_lowercase();
    if let Some(path) = fonts.paths.get(&key) {
        return Some(path.clone());
    }
    let stem = key.replace(' ', "");
    fonts
        .paths
        .iter()
        .find(|(name, _)| name.replace(' ', "") == stem)
        .map(|(_, path)| path.clone())
}

fn collect_installed() -> InstalledFonts {
    let mut reg = Vec::new();
    read_registry_fonts(HKEY_LOCAL_MACHINE, &mut reg);
    read_registry_fonts(HKEY_CURRENT_USER, &mut reg);
    let (mono, other) = group_faces(enum_gdi_families());
    let paths = bind_paths(&mono, &other, &reg);
    InstalledFonts { mono, other, paths }
}

fn group_faces(raw: Vec<(String, bool)>) -> (Vec<String>, Vec<String>) {
    let merged = merge_faces(raw);
    let keys: std::collections::HashSet<String> =
        merged.iter().map(|(name, _)| name.to_lowercase()).collect();
    let mut mono = Vec::new();
    let mut other = Vec::new();
    for (name, is_mono) in merged {
        if is_style_dupe(&name, &keys) {
            continue;
        }
        if is_mono {
            mono.push(name);
        } else {
            other.push(name);
        }
    }
    sort_names(&mut mono);
    sort_names(&mut other);
    if let Some(i) = other.iter().position(|n| n.eq_ignore_ascii_case("Hack")) {
        mono.insert(0, other.remove(i));
    } else if let Some(i) = mono.iter().position(|n| n.eq_ignore_ascii_case("Hack")) {
        let hack = mono.remove(i);
        mono.insert(0, hack);
    } else {
        mono.insert(0, "Hack".into());
    }
    (mono, other)
}

fn merge_faces(raw: Vec<(String, bool)>) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for (name, mono) in raw {
        if let Some((_, flag)) = out.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            *flag |= mono;
        } else {
            out.push((name, mono));
        }
    }
    out
}

fn is_style_dupe(name: &str, families: &std::collections::HashSet<String>) -> bool {
    let lower = name.to_lowercase();
    STYLE_SUFFIXES.iter().any(|suffix| {
        lower.strip_suffix(suffix).is_some_and(|base| {
            let base = base.trim();
            !base.is_empty() && families.contains(base)
        })
    })
}

fn sort_names(names: &mut [String]) {
    names.sort_by_key(|name| name.to_lowercase());
}

fn bind_paths(mono: &[String], other: &[String], reg: &[(String, PathBuf)]) -> HashMap<String, PathBuf> {
    let mut chosen = Vec::new();
    for family in mono.iter().chain(other) {
        if let Some(path) = best_path(family, reg) {
            chosen.push((family.to_lowercase(), path));
        }
    }
    let mut paths = HashMap::new();
    for (name, path) in &chosen {
        paths.insert(name.clone(), path.clone());
    }
    for (_, path) in &chosen {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            paths.entry(stem.to_lowercase()).or_insert_with(|| path.clone());
        }
    }
    paths
}

fn best_path(family: &str, reg: &[(String, PathBuf)]) -> Option<PathBuf> {
    let family = family.to_lowercase();
    let mut best: Option<(u8, usize, PathBuf)> = None;
    for (name, path) in reg {
        let Some(rank) = path_rank(&family, name) else {
            continue;
        };
        let ttc = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("ttc"));
        let rank = rank.saturating_add(if ttc { 10 } else { 0 });
        let score = (rank, name.len());
        if best.as_ref().map(|(r, len, _)| score <= (*r, *len)).unwrap_or(true) {
            best = Some((rank, name.len(), path.clone()));
        }
    }
    best.map(|(_, _, path)| path)
}

fn path_rank(family: &str, reg_name: &str) -> Option<u8> {
    if reg_name == family {
        return Some(0);
    }
    let rest = reg_name.strip_prefix(family)?.trim();
    if rest.is_empty() {
        return Some(0);
    }
    if rest == "regular" {
        return Some(1);
    }
    STYLE_SUFFIXES
        .iter()
        .any(|suffix| suffix.trim() == rest)
        .then_some(3)
}

fn outline_font(bytes: &[u8]) -> bool {
    bytes.len() > 12
        && (bytes.starts_with(&[0x00, 0x01, 0x00, 0x00])
            || bytes.starts_with(b"OTTO")
            || bytes.starts_with(b"true")
            || bytes.starts_with(b"typ1"))
}

fn enum_gdi_families() -> Vec<(String, bool)> {
    let mut found = Vec::new();
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if hdc.is_null() {
            return found;
        }
        let lf = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..LOGFONTW::default() };
        EnumFontFamiliesExW(hdc, &lf, Some(enum_family), &mut found as *mut _ as LPARAM, 0);
        ReleaseDC(std::ptr::null_mut(), hdc);
    }
    found
}

unsafe extern "system" fn enum_family(
    lf: *const LOGFONTW,
    tm: *const TEXTMETRICW,
    font_type: u32,
    param: LPARAM,
) -> i32 {
    if lf.is_null() || tm.is_null() || param == 0 || font_type & 4 == 0 {
        return 1;
    }
    let face = &*lf;
    let end = face.lfFaceName.iter().position(|&c| c == 0).unwrap_or(face.lfFaceName.len());
    if end == 0 || face.lfFaceName[0] == u16::from(b'@') {
        return 1;
    }
    let name = String::from_utf16_lossy(&face.lfFaceName[..end]);
    let metrics = &*tm;
    // TMPF_FIXED_PITCH is set when the font is variable (GDI's inverted flag).
    let mono = metrics.tmPitchAndFamily & 1 == 0 || face.lfPitchAndFamily & 0x03 == FIXED_PITCH;
    let out = &mut *(param as *mut Vec<(String, bool)>);
    out.push((name, mono));
    1
}

fn gdi_face_bytes(family: &str) -> Option<Vec<u8>> {
    let wide: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if hdc.is_null() {
            return None;
        }
        let font = CreateFontW(
            -16,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            u32::from(OUT_DEFAULT_PRECIS),
            u32::from(CLIP_DEFAULT_PRECIS),
            u32::from(ANTIALIASED_QUALITY),
            u32::from(DEFAULT_PITCH) | u32::from(FF_DONTCARE),
            wide.as_ptr(),
        );
        if font.is_null() {
            ReleaseDC(std::ptr::null_mut(), hdc);
            return None;
        }
        let old = SelectObject(hdc, font);
        let size = GetFontData(hdc, 0, 0, std::ptr::null_mut(), 0);
        let bytes = if size == 0 || size == GDI_ERROR {
            None
        } else {
            let mut buf = vec![0u8; size as usize];
            let got = GetFontData(hdc, 0, 0, buf.as_mut_ptr().cast(), size);
            (got == size).then_some(buf)
        };
        if !old.is_null() {
            SelectObject(hdc, old);
        }
        DeleteObject(font);
        ReleaseDC(std::ptr::null_mut(), hdc);
        bytes
    }
}

struct OpenKey(HKEY);

impl Drop for OpenKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { RegCloseKey(self.0) };
        }
    }
}

enum FontValue {
    End,
    Skip,
    Face(String, PathBuf),
}

fn read_registry_fonts(root: HKEY, out: &mut Vec<(String, PathBuf)>) {
    let Some(key) = open_fonts_key(root) else {
        return;
    };
    let mut index = 0u32;
    loop {
        match next_font_value(key.0, index) {
            FontValue::End => break,
            FontValue::Skip => index += 1,
            FontValue::Face(name, path) => {
                index += 1;
                out.push((name, path));
            }
        }
    }
}

fn next_font_value(key: HKEY, index: u32) -> FontValue {
    let mut name_cap = 256u32;
    let mut data_cap = 1024u32;
    for _ in 0..6 {
        let mut name = vec![0u16; name_cap as usize];
        let mut data = vec![0u8; data_cap as usize];
        let mut name_len = name_cap;
        let mut data_len = data_cap;
        let mut typ = 0u32;
        let rc = unsafe {
            RegEnumValueW(
                key,
                index,
                name.as_mut_ptr(),
                &mut name_len,
                std::ptr::null(),
                &mut typ,
                data.as_mut_ptr(),
                &mut data_len,
            )
        };
        if rc == ERROR_MORE_DATA {
            name_cap = name_cap.saturating_mul(2).max(name_len.saturating_add(1));
            data_cap = data_cap.saturating_mul(2).max(data_len.saturating_add(2));
            continue;
        }
        if rc == ERROR_NO_MORE_ITEMS {
            return FontValue::End;
        }
        if rc != ERROR_SUCCESS {
            return FontValue::Skip;
        }
        return font_entry(&name, name_len, typ, &data, data_len)
            .map(|(n, p)| FontValue::Face(n, p))
            .unwrap_or(FontValue::Skip);
    }
    FontValue::Skip
}

fn font_entry(name: &[u16], name_len: u32, typ: u32, data: &[u8], data_len: u32) -> Option<(String, PathBuf)> {
    if typ != REG_SZ && typ != REG_EXPAND_SZ {
        return None;
    }
    let n = name_len as usize;
    if n == 0 || n > name.len() {
        return None;
    }
    let display = display_name(&String::from_utf16_lossy(&name[..n])).to_lowercase();
    let path = font_file(&utf16_bytes(data, data_len as usize))?;
    if display.is_empty() {
        None
    } else {
        Some((display, path))
    }
}

fn open_fonts_key(root: HKEY) -> Option<OpenKey> {
    let sub: Vec<u16> = FONTS_KEY.encode_utf16().chain(std::iter::once(0)).collect();
    let mut handle = std::ptr::null_mut();
    let rc = unsafe { RegOpenKeyExW(root, sub.as_ptr(), 0, KEY_READ | KEY_WOW64_64KEY, &mut handle) };
    if rc != ERROR_SUCCESS || handle.is_null() {
        None
    } else {
        Some(OpenKey(handle))
    }
}

fn display_name(raw: &str) -> String {
    let s = raw.trim();
    match s.rfind(" (") {
        Some(i) if s.ends_with(')') => s[..i].trim().to_string(),
        _ => s.to_string(),
    }
}

fn font_file(raw: &str) -> Option<PathBuf> {
    let text = raw.trim().trim_matches('\0');
    if text.is_empty() {
        return None;
    }
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let expanded = text
        .replace("%SystemRoot%", &windir)
        .replace("%WINDIR%", &windir)
        .replace("%windir%", &windir);
    let path = PathBuf::from(&expanded);
    let full = if path.is_absolute() { path } else { fonts_dir().join(path) };
    let ext = full.extension().and_then(|e| e.to_str())?;
    if ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf") || ext.eq_ignore_ascii_case("ttc") {
        Some(full)
    } else {
        None
    }
}

fn fonts_dir() -> PathBuf {
    std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts")
}

fn utf16_bytes(data: &[u8], len: usize) -> String {
    let bytes = &data[..len.min(data.len())];
    let (chunks, _) = bytes.as_chunks::<2>();
    let mut units = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let unit = u16::from_le_bytes(*chunk);
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    String::from_utf16_lossy(&units)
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
    fn style_faces_collapse_onto_the_family() {
        let faces = vec![
            ("Arial".into(), false),
            ("Arial Bold".into(), false),
            ("Arial Bold Italic".into(), false),
            ("Arial Black".into(), false),
            ("Consolas".into(), true),
            ("Consolas Bold".into(), true),
            ("Segoe UI".into(), false),
            ("Segoe UI Semibold".into(), false),
        ];
        let (mono, other) = group_faces(faces);
        assert_eq!(mono, vec!["Hack".to_string(), "Consolas".to_string()]);
        assert_eq!(
            other,
            vec!["Arial".to_string(), "Arial Black".to_string(), "Segoe UI".to_string()]
        );
    }

    #[test]
    fn installed_families_use_real_names_and_split_pitch() {
        let fonts = installed_fonts();
        assert!(fonts.mono.first().is_some_and(|n| n.eq_ignore_ascii_case("Hack")));
        assert!(fonts.mono.iter().any(|n| {
            let l = n.to_lowercase();
            l.contains("consolas") || l.contains("courier") || l.contains("cascadia")
        }));
        assert!(fonts.other.iter().any(|n| {
            n.eq_ignore_ascii_case("Arial") || n.eq_ignore_ascii_case("Segoe UI") || n.eq_ignore_ascii_case("Calibri")
        }));
        let names: Vec<String> = fonts.mono.iter().chain(&fonts.other).map(|n| n.to_lowercase()).collect();
        assert!(names.iter().any(|n| n == "arial"));
        assert!(!names.iter().any(|n| n == "arial bold" || n == "arial italic" || n == "consolas bold"));
        let sample = fonts.mono.iter().find(|n| n.eq_ignore_ascii_case("Consolas")).or_else(|| fonts.mono.iter().find(|n| n.to_lowercase().contains("courier")));
        if let Some(name) = sample {
            assert!(load_face_bytes(name).as_deref().is_some_and(outline_font), "{name}");
        }
    }

    #[test]
    fn accent_normalization_rejects_red_and_maps_unknown_to_white() {
        assert_eq!(normalize_accent("#E5312B"), "#EDEDED");
        assert_eq!(normalize_accent("#EDEDED"), "#EDEDED");
        assert_eq!(normalize_accent("#0F8CEC"), "#0F8CEC");
        assert_eq!(normalize_accent("#ABCDEF"), "#EDEDED");
    }

    #[test]
    fn outline_header_rejects_collections() {
        assert!(outline_font(&[0x00, 0x01, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!outline_font(b"ttcf\0\0\0\0\0\0\0"));
    }
}
