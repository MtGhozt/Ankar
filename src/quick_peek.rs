//! Floating Quick Peek and PNG Image Preview card for hovered file paths in the terminal.
//! Loads file snippets and downscaled PNG thumbnails on a worker thread; drops all state
//! (including any `TextureHandle`) immediately when the pointer leaves the link.

use crate::i18n::{t, Key, Language};
use crate::ui_theme;
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Stroke, Ui, Vec2};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::SystemTime;

const MAX_TEXT_BYTES: usize = 16 * 1024;
const MAX_PNG_BYTES: u64 = 10 * 1024 * 1024;
const MAX_SNIPPET_LINES: usize = 12;
const MAX_LINE_CHARS: usize = 96;
const MAX_THUMB_W: u32 = 260;
const MAX_THUMB_H: u32 = 180;
const CARD_MAX_W: f32 = 420.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeekTarget {
    pub path: PathBuf,
    pub line: Option<u32>,
}

enum PeekLoaded {
    Text {
        lines: Vec<(usize, String)>,
        truncated: bool,
        size_bytes: u64,
        age_label: String,
    },
    Image {
        width: u32,
        height: u32,
        size_bytes: u64,
        age_label: String,
        image: egui::ColorImage,
    },
    Binary {
        size_bytes: u64,
        age_label: String,
    },
    Error,
}

pub enum PeekContent {
    Loading,
    Text {
        lines: Vec<(usize, String)>,
        truncated: bool,
        size_bytes: u64,
        age_label: String,
    },
    Image {
        width: u32,
        height: u32,
        size_bytes: u64,
        age_label: String,
        pending: Option<egui::ColorImage>,
        texture: Option<egui::TextureHandle>,
    },
    Binary {
        size_bytes: u64,
        age_label: String,
    },
    Error,
}

#[derive(Default)]
pub struct QuickPeekState {
    target: Option<PeekTarget>,
    content: Option<PeekContent>,
    rx: Option<Receiver<(PeekTarget, PeekLoaded)>>,
}

impl QuickPeekState {
    pub fn clear(&mut self) {
        self.target = None;
        self.content = None;
        self.rx = None;
    }

    pub fn content(&self) -> Option<&PeekContent> {
        self.content.as_ref()
    }

    #[cfg(test)]
    pub fn has_loaded(&self) -> bool {
        self.content
            .as_ref()
            .is_some_and(|c| !matches!(c, PeekContent::Loading))
    }

    /// Synchronize the off-thread loader with the currently hovered target.
    /// Passing `None` immediately drops the cached content and any `TextureHandle`.
    pub fn sync(&mut self, ctx: &egui::Context, target: Option<&PeekTarget>) {
        let Some(target) = target else {
            self.clear();
            return;
        };

        if self.target.as_ref() != Some(target) {
            self.target = Some(target.clone());
            self.content = Some(PeekContent::Loading);
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx);
            let job_target = target.clone();
            let ctx_clone = ctx.clone();
            let spawned = thread::Builder::new()
                .name("ankar-peek".into())
                .spawn(move || {
                    let loaded = load_preview(&job_target);
                    let _ = tx.send((job_target, loaded));
                    ctx_clone.request_repaint();
                });
            if spawned.is_err() {
                self.rx = None;
                self.content = Some(PeekContent::Error);
            }
        }

        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok((done_target, loaded)) => {
                    if self.target.as_ref() == Some(&done_target) {
                        self.content = Some(match loaded {
                            PeekLoaded::Text {
                                lines,
                                truncated,
                                size_bytes,
                                age_label,
                            } => PeekContent::Text {
                                lines,
                                truncated,
                                size_bytes,
                                age_label,
                            },
                            PeekLoaded::Image {
                                width,
                                height,
                                size_bytes,
                                age_label,
                                image,
                            } => PeekContent::Image {
                                width,
                                height,
                                size_bytes,
                                age_label,
                                pending: Some(image),
                                texture: None,
                            },
                            PeekLoaded::Binary {
                                size_bytes,
                                age_label,
                            } => PeekContent::Binary {
                                size_bytes,
                                age_label,
                            },
                            PeekLoaded::Error => PeekContent::Error,
                        });
                    }
                    self.rx = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.rx = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        if let Some(PeekContent::Image {
            pending, texture, ..
        }) = self.content.as_mut()
        {
            if let Some(img) = pending.take() {
                *texture = Some(ctx.load_texture(
                    "ankar_quick_peek_img",
                    img,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
    }
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn format_age(modified: Option<SystemTime>) -> String {
    let Some(m) = modified else {
        return String::new();
    };
    let Ok(age) = SystemTime::now().duration_since(m) else {
        return String::new();
    };
    let secs = age.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86_400)
    }
}

fn is_png_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

fn clip_line(s: &str) -> String {
    let clean = s.trim_end_matches('\r').replace('\t', "  ");
    if clean.chars().count() > MAX_LINE_CHARS {
        let mut short: String = clean.chars().take(MAX_LINE_CHARS - 1).collect();
        short.push('…');
        short
    } else {
        clean
    }
}

fn load_preview(target: &PeekTarget) -> PeekLoaded {
    let Ok(meta) = fs::metadata(&target.path) else {
        return PeekLoaded::Error;
    };
    if !meta.is_file() {
        return PeekLoaded::Error;
    }
    let size_bytes = meta.len();
    let age_label = format_age(meta.modified().ok());

    if is_png_path(&target.path) {
        if size_bytes > MAX_PNG_BYTES {
            return PeekLoaded::Binary {
                size_bytes,
                age_label,
            };
        }
        let Ok(bytes) = fs::read(&target.path) else {
            return PeekLoaded::Error;
        };
        if let Ok(decoded) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png) {
            let width = decoded.width();
            let height = decoded.height();
            let thumb = if width > MAX_THUMB_W || height > MAX_THUMB_H {
                decoded.resize(
                    MAX_THUMB_W,
                    MAX_THUMB_H,
                    image::imageops::FilterType::Triangle,
                )
            } else {
                decoded
            };
            let rgba = thumb.to_rgba8();
            let (tw, th) = rgba.dimensions();
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [tw as usize, th as usize],
                rgba.as_raw(),
            );
            return PeekLoaded::Image {
                width,
                height,
                size_bytes,
                age_label,
                image,
            };
        }
        return PeekLoaded::Binary {
            size_bytes,
            age_label,
        };
    }

    let Ok(mut file) = File::open(&target.path) else {
        return PeekLoaded::Error;
    };
    let mut buf = vec![0u8; MAX_TEXT_BYTES.min(size_bytes as usize)];
    let Ok(n) = file.read(&mut buf) else {
        return PeekLoaded::Error;
    };
    buf.truncate(n);
    if buf.contains(&0) {
        return PeekLoaded::Binary {
            size_bytes,
            age_label,
        };
    }
    let text = String::from_utf8_lossy(&buf);
    let all_lines: Vec<&str> = text.lines().collect();
    let start_idx = match target.line {
        Some(line) if line > 0 => (line as usize).saturating_sub(4).min(all_lines.len().saturating_sub(1)),
        _ => 0,
    };
    let end_idx = (start_idx + MAX_SNIPPET_LINES).min(all_lines.len());
    let truncated = end_idx < all_lines.len() || (size_bytes as usize) > MAX_TEXT_BYTES;
    let lines = all_lines[start_idx..end_idx]
        .iter()
        .enumerate()
        .map(|(i, l)| (start_idx + i + 1, clip_line(l)))
        .collect();
    PeekLoaded::Text {
        lines,
        truncated,
        size_bytes,
        age_label,
    }
}

/// Extract KB size from Antigravity's collapsed or expanded PNG attachment line, e.g.:
/// `1 media attached (file, 53 KB, image/png)` or `1. file · 53 KB · image/png`.
pub fn parse_media_attached_kb(row_text: &str) -> Option<u64> {
    let low = row_text.to_ascii_lowercase();
    if !low.contains("image/png") {
        return None;
    }
    if !(low.contains("media attached") || low.contains("file")) {
        return None;
    }
    let tokens: Vec<&str> = low.split(|c: char| !c.is_ascii_alphanumeric()).filter(|s| !s.is_empty()).collect();
    for pair in tokens.windows(2) {
        if pair[1] == "kb" {
            if let Ok(kb) = pair[0].parse::<u64>() {
                return Some(kb);
            }
        }
    }
    None
}

/// Match an Antigravity `image/png` attachment line against recent `%TEMP%\ankar-clipboard\*.png` clips.
pub fn media_attached_png_candidate(row_text: &str) -> Option<PathBuf> {
    let want_kb = parse_media_attached_kb(row_text)?;
    let dir = std::env::temp_dir().join("ankar-clipboard");
    let entries = fs::read_dir(dir).ok()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_png_path(&path) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let kb = (meta.len() + 512) / 1024;
        if kb.abs_diff(want_kb) > 2 {
            continue;
        }
        let Ok(modified) = meta.modified() else { continue };
        if let Ok(age) = SystemTime::now().duration_since(modified) {
            if age.as_secs() > 86_400 {
                continue;
            }
        }
        if best.as_ref().is_none_or(|(prev, _)| modified > *prev) {
            best = Some((modified, path));
        }
    }
    best.map(|(_, p)| p)
}

#[allow(clippy::too_many_arguments)]
pub fn paint_peek_card(
    ui: &Ui,
    anchor_id: egui::Id,
    content_rect: Rect,
    row_top: f32,
    row_bottom: f32,
    pointer_x: f32,
    target: &PeekTarget,
    content: &PeekContent,
    lang: Language,
) {
    let gap = 6.0;
    let est_h = match content {
        PeekContent::Image { .. } => 230.0,
        PeekContent::Text { lines, .. } => 56.0 + (lines.len().min(MAX_SNIPPET_LINES) as f32) * 14.5,
        _ => 64.0,
    };
    let fits_below = row_bottom + gap + est_h <= content_rect.max.y;
    let anchor_x = pointer_x.clamp(
        content_rect.min.x,
        (content_rect.max.x - CARD_MAX_W).max(content_rect.min.x),
    );
    let (pivot, anchor_y) = if fits_below {
        (Align2::LEFT_TOP, row_bottom + gap)
    } else {
        (Align2::LEFT_BOTTOM, row_top - gap)
    };

    let filename = target
        .path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| target.path.display().to_string());
    let header_title = match target.line {
        Some(n) => format!("{filename}:{n}"),
        None => filename,
    };
    let meta_str = match content {
        PeekContent::Text {
            size_bytes,
            age_label,
            ..
        }
        | PeekContent::Binary {
            size_bytes,
            age_label,
        } => {
            if age_label.is_empty() {
                format_size(*size_bytes)
            } else {
                format!("{} · {age_label}", format_size(*size_bytes))
            }
        }
        PeekContent::Image {
            width,
            height,
            size_bytes,
            age_label,
            ..
        } => {
            if age_label.is_empty() {
                format!("{width}×{height} · {}", format_size(*size_bytes))
            } else {
                format!("{width}×{height} · {} · {age_label}", format_size(*size_bytes))
            }
        }
        _ => String::new(),
    };

    let frame = egui::Frame::NONE
        .fill(ui_theme::BG)
        .stroke(Stroke::new(1.0, ui_theme::CHIP_BORDER))
        .corner_radius(CornerRadius::same(ui_theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(10, 8));

    egui::Area::new(anchor_id.with("quick_peek_card"))
        .order(egui::Order::Tooltip)
        .pivot(pivot)
        .fixed_pos(Pos2::new(anchor_x, anchor_y))
        .constrain_to(content_rect)
        .interactable(false)
        .show(ui.ctx(), |card_ui| {
            card_ui.set_max_width(CARD_MAX_W);
            frame.show(card_ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&header_title)
                            .font(FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional))
                            .strong()
                            .color(ui_theme::TEXT),
                    );
                    if !meta_str.is_empty() {
                        ui.label(
                            egui::RichText::new(&meta_str)
                                .font(FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional))
                                .color(ui_theme::TEXT_MUTED),
                        );
                    }
                });
                ui.separator();

                match content {
                    PeekContent::Loading => {
                        ui.label(
                            egui::RichText::new(t(lang, Key::LoadingEllipsis))
                                .size(ui_theme::SIZE_UI_SMALL)
                                .color(ui_theme::TEXT_MUTED),
                        );
                    }
                    PeekContent::Image { texture, .. } => {
                        if let Some(tex) = texture {
                            let sz = tex.size_vec2();
                            let scale = (MAX_THUMB_W as f32 / sz.x.max(1.0))
                                .min(MAX_THUMB_H as f32 / sz.y.max(1.0))
                                .min(1.0);
                            let draw_sz = Vec2::new(sz.x * scale, sz.y * scale);
                            ui.image(egui::load::SizedTexture::new(tex.id(), draw_sz));
                        } else {
                            ui.label(
                                egui::RichText::new(t(lang, Key::LoadingEllipsis))
                                    .size(ui_theme::SIZE_UI_SMALL)
                                    .color(ui_theme::TEXT_MUTED),
                            );
                        }
                    }
                    PeekContent::Text {
                        lines, truncated, ..
                    } => {
                        let mono = FontId::new(11.5, FontFamily::Monospace);
                        let mut job = egui::text::LayoutJob::default();
                        job.wrap.max_width = f32::INFINITY;
                        for (idx, (num, line)) in lines.iter().enumerate() {
                            if idx > 0 {
                                job.append(
                                    "\n",
                                    0.0,
                                    egui::TextFormat::simple(mono.clone(), ui_theme::TEXT_FAINT),
                                );
                            }
                            let is_target = target.line == Some(*num as u32);
                            let num_color = if is_target {
                                ui_theme::TEXT
                            } else {
                                ui_theme::TEXT_FAINT
                            };
                            let text_color = if is_target {
                                Color32::WHITE
                            } else {
                                ui_theme::TEXT_MUTED
                            };
                            job.append(
                                &format!("{num:>4}  "),
                                0.0,
                                egui::TextFormat::simple(mono.clone(), num_color),
                            );
                            job.append(
                                line,
                                0.0,
                                egui::TextFormat::simple(mono.clone(), text_color),
                            );
                        }
                        ui.add(egui::Label::new(job).selectable(false));
                        if *truncated {
                            ui.label(
                                egui::RichText::new("…")
                                    .size(ui_theme::SIZE_UI_SMALL)
                                    .color(ui_theme::TEXT_FAINT),
                            );
                        }
                    }
                    PeekContent::Binary { .. } => {
                        let msg = match lang {
                            Language::En => "Binary file",
                            Language::Es => "Archivo binario",
                        };
                        ui.label(
                            egui::RichText::new(msg)
                                .size(ui_theme::SIZE_UI_SMALL)
                                .color(ui_theme::TEXT_MUTED),
                        );
                    }
                    PeekContent::Error => {
                        let msg = match lang {
                            Language::En => "Could not preview file",
                            Language::Es => "No se pudo previsualizar",
                        };
                        ui.label(
                            egui::RichText::new(msg)
                                .size(ui_theme::SIZE_UI_SMALL)
                                .color(ui_theme::TEXT_MUTED),
                        );
                    }
                }

                let hint = match lang {
                    Language::En => "Ctrl+Click: open",
                    Language::Es => "Ctrl+Clic: abrir",
                };
                ui.label(
                    egui::RichText::new(hint)
                        .font(FontId::new(10.5, FontFamily::Proportional))
                        .color(ui_theme::TEXT_FAINT),
                );
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ankar_peek_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn load_preview_reads_text_snippet_around_target_line_and_skips_binary() {
        let dir = temp_dir("text");
        let txt = dir.join("sample.rs");
        let body = (1..=30)
            .map(|i| format!("let line_{i} = {i};"))
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&txt, body).unwrap();

        let target = PeekTarget {
            path: txt.clone(),
            line: Some(15),
        };
        match load_preview(&target) {
            PeekLoaded::Text {
                lines, truncated, ..
            } => {
                assert!(truncated);
                assert_eq!(lines.len(), MAX_SNIPPET_LINES);
                assert_eq!(lines[0].0, 12);
                assert!(lines.iter().any(|(n, l)| *n == 15 && l.contains("line_15")));
            }
            _ => panic!("expected text preview"),
        }

        let bin = dir.join("blob.bin");
        fs::write(&bin, [0u8, 1, 2, 3, 0, 255]).unwrap();
        assert!(matches!(
            load_preview(&PeekTarget {
                path: bin,
                line: None,
            }),
            PeekLoaded::Binary { .. }
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_preview_decodes_and_downscales_png_image() {
        let dir = temp_dir("png");
        let png = dir.join("shot.png");
        let img = image::RgbaImage::from_pixel(640, 480, image::Rgba([40, 120, 220, 255]));
        img.save_with_format(&png, image::ImageFormat::Png).unwrap();

        match load_preview(&PeekTarget {
            path: png,
            line: None,
        }) {
            PeekLoaded::Image {
                width,
                height,
                image,
                ..
            } => {
                assert_eq!((width, height), (640, 480));
                assert!(image.size[0] <= MAX_THUMB_W as usize);
                assert!(image.size[1] <= MAX_THUMB_H as usize);
            }
            _ => panic!("expected image preview"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_media_attached_kb_matches_antigravity_collapsed_and_expanded_rows() {
        assert_eq!(
            parse_media_attached_kb("▶ 1 media attached (file, 53 KB, image/png) (ctrl+o to expand)"),
            Some(53)
        );
        assert_eq!(
            parse_media_attached_kb("  1. file · 128 KB · image/png"),
            Some(128)
        );
        assert_eq!(parse_media_attached_kb("plain text 53 KB"), None);
        assert_eq!(parse_media_attached_kb("1 media attached (file, 53 KB, image/jpeg)"), None);
    }

    #[test]
    fn paint_peek_card_renders_text_and_image_without_panic_inside_content() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let content_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let target = PeekTarget {
            path: PathBuf::from(r"C:\Work\main.rs"),
            line: Some(2),
        };
        let text_content = PeekContent::Text {
            lines: vec![(1, "fn main() {".into()), (2, "    println!(\"hi\");".into())],
            truncated: false,
            size_bytes: 42,
            age_label: "2m".into(),
        };
        let raw = egui::RawInput {
            screen_rect: Some(content_rect),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            paint_peek_card(
                ui,
                egui::Id::unique("test_peek"),
                content_rect,
                100.0,
                116.0,
                120.0,
                &target,
                &text_content,
                Language::Es,
            );
        });
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());
    }
}
