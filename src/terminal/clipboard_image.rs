use crate::shell::{self, ShellKind};
use anyhow::{ensure, Result};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const MAX_BYTES: usize = 128 * 1024 * 1024;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

pub(super) enum ClipboardImage {
    Pixels(Arc<egui::ColorImage>),
    Dib(Vec<u8>),
}

#[cfg(windows)]
pub(super) fn read_dib() -> Option<ClipboardImage> {
    use windows_sys::Win32::System::{
        DataExchange::{
            CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        },
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::{CF_DIB, CF_DIBV5},
    };

    // SAFETY: copy only within the locked HGLOBAL, before closing the clipboard.
    unsafe {
        let format = [CF_DIBV5, CF_DIB]
            .into_iter()
            .find(|&f| IsClipboardFormatAvailable(f as u32) != 0)?;
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(format as u32);
        let mut image = None;
        if !handle.is_null() {
            let len = GlobalSize(handle);
            if (40..=MAX_BYTES).contains(&len) {
                let ptr = GlobalLock(handle).cast::<u8>();
                if !ptr.is_null() {
                    image = Some(ClipboardImage::Dib(
                        std::slice::from_raw_parts(ptr, len).to_vec(),
                    ));
                    GlobalUnlock(handle);
                }
            }
        }
        CloseClipboard();
        image
    }
}

impl ClipboardImage {
    fn encode(self, out: impl Write) -> Result<()> {
        let encoder = PngEncoder::new(out);
        match self {
            Self::Pixels(image) => {
                let [w, h] = image.size;
                ensure!(
                    image.pixels.len() <= MAX_BYTES / 4,
                    "clipboard image too large"
                );
                let rgba: Vec<_> = image
                    .pixels
                    .iter()
                    .flat_map(|c| c.to_srgba_unmultiplied())
                    .collect();
                encoder.write_image(&rgba, w as u32, h as u32, ExtendedColorType::Rgba8)?;
            }
            Self::Dib(data) => {
                let (w, h, rgb) = decode_dib(&data)?;
                encoder.write_image(&rgb, w, h, ExtendedColorType::Rgb8)?;
            }
        }
        Ok(())
    }

    pub(super) fn save(self, program: &str) -> Result<String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = clipboard_dir();
        fs::create_dir_all(&dir)?;
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_millis();
        let (path, file) = loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!("clip-{stamp}-{n}.png"));
            match File::create_new(&path) {
                Ok(file) => break (path, file),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        };
        let mut out = BufWriter::new(file);
        if let Err(e) = self.encode(&mut out).and_then(|()| Ok(out.flush()?)) {
            drop(out);
            let _ = fs::remove_file(path);
            return Err(e);
        }
        Ok(paste_path(&path.to_string_lossy(), program))
    }
}

fn decode_dib(data: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    ensure!((40..=MAX_BYTES).contains(&data.len()), "invalid DIB size");
    let field = |i| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
    let header = field(0) as usize;
    ensure!(
        matches!(header, 40 | 52 | 56 | 108 | 124) && header <= data.len(),
        "invalid DIB header"
    );
    let w = field(4);
    let height = field(8) as i32;
    let h = height.unsigned_abs();
    ensure!(
        w > 0 && w <= i32::MAX as u32 && h > 0 && field(12) & 0xffff == 1,
        "invalid DIB dimensions"
    );
    let bpp = field(12) >> 16;
    ensure!(matches!(bpp, 24 | 32), "unsupported DIB depth");
    let mut offset = header;
    if field(16) == 3 {
        // BI_BITFIELDS masks follow INFOHEADER but are inside V4/V5 headers.
        ensure!(
            data.len() >= 52 && field(40) == 0xff0000 && field(44) == 0xff00 && field(48) == 0xff,
            "unsupported DIB masks"
        );
        offset = offset.max(52);
    } else {
        ensure!(field(16) == 0, "compressed DIB");
    }
    let bytes = (bpp / 8) as usize;
    let stride = (w as u64 * bytes as u64).next_multiple_of(4);
    let start = offset as u64 + u64::from(field(32)) * 4;
    ensure!(
        start <= data.len() as u64 && stride <= (data.len() as u64 - start) / u64::from(h),
        "truncated DIB"
    );
    let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
    for y in 0..h {
        let row = if height < 0 { y } else { h - 1 - y };
        let i = start as usize + row as usize * stride as usize;
        for pixel in data[i..i + w as usize * bytes].chunks_exact(bytes) {
            // BI_RGB's fourth byte is reserved, often zero on opaque screenshots.
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
    }
    Ok((w, h, rgb))
}

fn paste_path(path: &str, program: &str) -> String {
    if shell::is_wsl_program(program) {
        let path = shell::win_path_to_wsl(path).unwrap_or_else(|| path.to_owned());
        return if path.contains(|c: char| !c.is_alphanumeric() && !"/._-".contains(c)) {
            ShellKind::quote_bash_literal(&path)
        } else {
            path
        };
    }
    if shell::is_git_bash_program(program) {
        ShellKind::quote_bash_literal(path)
    } else if !path.contains(|c: char| !c.is_alphanumeric() && !r":\/._-".contains(c)) {
        path.to_owned()
    } else if shell::is_cmd_program(program) {
        ShellKind::quote_cmd_literal(path)
    } else {
        ShellKind::quote_powershell_literal(path)
    }
}

fn clipboard_dir() -> PathBuf {
    std::env::temp_dir().join("ankar-clipboard")
}

pub(crate) fn cleanup() {
    remove_expired(&clipboard_dir(), SystemTime::now());
}

fn remove_expired(dir: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some((stamp, n)) = name
            .to_str()
            .and_then(|s| s.strip_prefix("clip-"))
            .and_then(|s| s.strip_suffix(".png"))
            .and_then(|s| s.split_once('-'))
        else {
            continue;
        };
        if stamp.parse::<u64>().is_err() || n.parse::<u64>().is_err() {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.is_file()
                && meta
                    .modified()
                    .is_ok_and(|m| now.duration_since(m).is_ok_and(|age| age > DAY))
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_bottom_up_and_top_down_dibs_encode_as_png() {
        for (header, depth, height) in [(40, 24u16, 2i32), (124, 32, -2)] {
            let mut dib = vec![0; header];
            dib[..4].copy_from_slice(&(header as u32).to_le_bytes());
            dib[4] = 1;
            dib[8..12].copy_from_slice(&height.to_le_bytes());
            dib[12] = 1;
            dib[14..16].copy_from_slice(&depth.to_le_bytes());
            if depth == 32 {
                dib[16] = 3;
                dib[42] = 255;
                dib[45] = 255;
                dib[48] = 255;
                dib.extend([0, 0, 255, 0, 255, 0, 0, 0]);
            } else {
                dib.extend([255, 0, 0, 99, 0, 0, 255, 99]);
            }
            assert!(decode_dib(&dib[..dib.len() - 1]).is_err());
            let mut png = Vec::new();
            ClipboardImage::Dib(dib).encode(&mut png).unwrap();
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
            let decoded = image::load_from_memory(&png).unwrap().to_rgb8();
            assert_eq!(decoded.dimensions(), (1, 2));
            assert_eq!(decoded.as_raw(), &[255, 0, 0, 0, 0, 255]);
        }
    }

    #[test]
    fn paste_paths_match_the_spawned_shell() {
        let path = r"C:\My Temp\clip-1-2.png";
        assert_eq!(paste_path(path, "pwsh.exe"), format!("'{path}'"));
        assert_eq!(paste_path(path, "cmd.exe"), format!("\"{path}\""));
        assert_eq!(paste_path(path, "wsl.exe"), "'/mnt/c/My Temp/clip-1-2.png'");
        assert_eq!(paste_path(r"D:\Temp\a.png", "wsl"), "/mnt/d/Temp/a.png");
    }

    #[test]
    fn cleanup_only_removes_expired_clips() {
        let dir = std::env::temp_dir().join(format!("ankar-clip-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        for (name, age) in [
            ("clip-1-0.png", DAY * 2),
            ("clip-2-0.png", DAY / 2),
            ("clip-other.png", DAY * 2),
        ] {
            File::create(dir.join(name))
                .unwrap()
                .set_modified(now - age)
                .unwrap();
        }
        remove_expired(&dir, now);
        assert!(!dir.join("clip-1-0.png").exists());
        assert!(dir.join("clip-2-0.png").exists());
        assert!(dir.join("clip-other.png").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
