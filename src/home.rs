//! Built-in Home surface. Not a workspace tab, so it is never saved or spawned.
//! Painting this does not start a ConPTY. A PTY starts only when the prompt submits.

use crate::config::Config;
use crate::i18n::{t, Key};
use crate::layout::Workspace;
use crate::sysinfo::Snapshot;
use egui::{Color32, CornerRadius, Sense};

const HOME_BG: Color32 = Color32::from_rgb(0x0a, 0x0a, 0x0a);
const LOGO: Color32 = Color32::from_rgb(0x6a, 0xb8, 0x7a);
const PROMPT: Color32 = Color32::from_rgb(0x5c, 0xa8, 0x6a);
const RULE: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x3a);

/// Braille Ankar dragon. Every character is U+2800..U+28FF; do not trim.
const MARK: &[&str] = &[
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢀⣀⣀⡤⠴⠊⠀⠀⠀⠀⠀⠀",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢠⣤⣶⣶⠿⣿⣭⡁⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢀⣠⠖⠛⠋⠉⠉⠛⠳⡝⣧⠀⠀⠀⠀⠀⠀⣀⡀⠀⠀",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢀⡴⠋⠀⠀⠀⠀⠀⠀⠀⠀⠻⢾⢧⣀⣀⣠⠖⠋⣩⣍⡳⣄",
    "⠀⠀⠀⠀⠀⠀⠀⠀⢀⣠⠖⠋⢀⣠⠶⠚⠛⠛⠛⠒⠒⠀⠀⠀⠳⣭⣭⡤⠂⠚⠀⠀⠹⣾",
    "⠀⠀⠀⠀⠀⢀⡤⠖⠋⠀⢀⡴⠋⣀⡴⠚⠛⢦⠀⠀⠀⠀⠀⠀⠀⠀⠉⠀⠀⠀⠀⠀⠀⣿",
    "⣀⣠⡤⠖⠋⠉⠀⠀⠀⢀⣡⠴⡋⠁⠀⠀⠀⢸⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⡇",
    "⠙⠲⢦⡤⠤⢤⠤⠶⠚⠉⠀⠀⠘⠦⠀⠀⠀⠈⠂⠀⠀⣠⣄⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⡇",
    "⠀⠀⠀⠙⠢⠼⣇⣀⠀⠀⣀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣆⠃⠀⠀⠀⢸⡄⠀⠀⠀⠀⠀⡇",
    "⠀⠀⠀⠀⠀⠀⠀⠉⠻⢭⣉⡑⠄⠀⠀⠀⣀⣀⣀⣀⣠⠟⠀⠀⠀⢘⡼⠁⠀⠀⠀⠀⢀⡇",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠈⠉⠉⠛⠻⣅⢬⡁⠤⠀⠀⠀⠀⢀⣰⣸⠁⠀⠀⠀⠀⠀⣸⠁",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠈⣧⠴⠶⠶⠂⣀⡴⢟⡵⠋⠀⠀⠀⠀⣠⠖⠁⠀",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣿⣼⣿⣶⣴⣿⢳⠏⠀⠀⠀⠀⡠⠞⠁⠀⠀⠀",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢻⣿⡿⠟⢫⢇⡞⠀⠀⠀⣠⠞⠀⠀⠀⠀⠀⠀",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢸⡇⠈⠀⢀⡞⠀⠀⢀⡴⠁⠀⠀⠀⠀⠀⠀⠀",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠘⡇⣠⠔⠋⠀⢀⡴⠋⠀⠀⠀⠀⠀⠀⠀⠀⠀",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢸⠉⠁⠀⡤⠚⠉⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀",
    "⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠘⢦⣀⡼⠁⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀",
];

/// Key/value rows. Battery is omitted when the machine has none.
/// `None` (first read still running) yields "—" for every value.
pub fn info_rows(snap: Option<&Snapshot>) -> Vec<(&'static str, String)> {
    let text = |get: fn(&Snapshot) -> &str| snap.map(get).unwrap_or("—").to_string();
    let mut rows = vec![
        ("OS", text(|s| &s.os)),
        ("Kernel", text(|s| &s.kernel_arch)),
        ("Uptime", text(|s| &s.uptime)),
        ("Shell", text(|s| &s.shell)),
        ("Display", text(|s| &s.display)),
        ("CPU", text(|s| &s.cpu)),
        ("GPU", text(|s| &s.gpu)),
        ("Memory", text(|s| &s.memory)),
        ("Disk", text(|s| &s.disk)),
    ];
    if let Some(battery) = snap.and_then(|s| s.battery.clone()) {
        rows.push(("Battery", battery));
    }
    rows.push(("Locale", text(|s| &s.locale)));
    let terminal = snap
        .map(|s| format!("Ankar {}", s.version))
        .unwrap_or_else(|| "—".into());
    rows.push(("Terminal", terminal));
    rows
}

/// `None` opens a plain shell (no bytes). Otherwise the typed line plus CR.
/// ConPTY Enter is CR, the same byte the terminal key bindings send.
fn command_bytes(line: &str) -> Option<Vec<u8>> {
    if line.trim().is_empty() {
        None
    } else {
        let mut bytes = line.as_bytes().to_vec();
        bytes.push(b'\r');
        Some(bytes)
    }
}

pub fn draw(
    ui: &mut egui::Ui,
    workspace: &mut Workspace,
    config: &Config,
    pause_prompt_focus: bool,
) {
    ui.painter()
        .rect_filled(ui.max_rect(), CornerRadius::ZERO, HOME_BG);

    let snap = crate::sysinfo::snapshot();
    let host = snap
        .as_ref()
        .map(|s| s.user_host.clone())
        .unwrap_or_else(|| "—".into());
    let rows = info_rows(snap.as_ref());
    let size = crate::ui_theme::term_font_size();

    let full = ui.max_rect();
    let content = egui::Rect::from_min_max(
        full.min + egui::vec2(16.0, 16.0),
        egui::pos2(
            (full.right() - 16.0).max(full.left() + 16.0),
            (full.bottom() - 8.0).max(full.top() + 16.0),
        ),
    );
    let mut page = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    egui::ScrollArea::both()
        .id_salt("home_fetch")
        .auto_shrink([false, false])
        .show(&mut page, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            fetch_header(ui, &host, size);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 28.0;
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for line in MARK {
                        line_label(ui, line, size, LOGO);
                    }
                });
                paint_specs(ui, &host, &rows, size, config);
            });
            prompt_line(ui, workspace, &host, size, pause_prompt_focus);
        });
    // The cache does not change again until a refresh finishes. Poll only then.
    if snap.is_none() || crate::sysinfo::busy() {
        crate::window_watch::wake_after(ui.ctx(), std::time::Duration::from_millis(300));
    }
}

fn fetch_header(ui: &mut egui::Ui, host: &str, size: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        line_label(ui, host, size, PROMPT);
        line_label(ui, ":~$ ", size, crate::ui_theme::TEXT_MUTED);
        line_label(ui, "ankarfetch", size, crate::ui_theme::TERM_FG);
    });
}

fn paint_specs(
    ui: &mut egui::Ui,
    host: &str,
    rows: &[(&str, String)],
    size: f32,
    config: &Config,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            paint_bold(ui, host, size, crate::ui_theme::TERM_FG);
            let refresh = ui
                .add(egui::Label::new(mono("↻", size, crate::ui_theme::TEXT_MUTED)).sense(Sense::click()))
                .on_hover_text(t(config.language, Key::Refresh));
            if refresh.clicked() {
                crate::sysinfo::refresh(config.default_shell.clone());
            }
        });
        let dashes = "-".repeat(host.chars().count().clamp(16, 48));
        line_label(ui, &dashes, size, RULE);
        for (key, value) in rows {
            let shown = if *key == "Terminal" {
                t(config.language, Key::Terminal)
            } else {
                key
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                line_label(ui, &format!("{shown}: "), size, crate::ui_theme::ACCENT);
                line_label(ui, value, size, crate::ui_theme::TERM_FG);
            });
        }
        ui.add_space(8.0);
        paint_ansi(ui);
    });
}

fn paint_ansi(ui: &mut egui::Ui) {
    let ansi = crate::terminal::theme::TermColors::default().ansi;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0 * 8.0, 14.0 * 2.0), Sense::hover());
    for (i, color) in ansi.iter().enumerate() {
        let col = (i % 8) as f32;
        let row = (i / 8) as f32;
        let swatch = egui::Rect::from_min_size(
            rect.min + egui::vec2(col * 18.0, row * 14.0),
            egui::vec2(18.0, 14.0),
        );
        ui.painter()
            .rect_filled(swatch, CornerRadius::ZERO, *color);
    }
}

fn prompt_line(
    ui: &mut egui::Ui,
    workspace: &mut Workspace,
    host: &str,
    size: f32,
    pause_prompt_focus: bool,
) {
    ui.with_layout(
        egui::Layout::left_to_right(egui::Align::Center).with_main_justify(false),
        |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        line_label(ui, host, size, PROMPT);
        line_label(ui, ":~$ ", size, crate::ui_theme::TEXT_MUTED);
        let id = ui.make_persistent_id("home_prompt");
        let mut line = ui.data(|d| d.get_temp::<String>(id).unwrap_or_default());
        let width = ui.available_width();
        let width = if width.is_finite() { width.max(40.0) } else { 240.0 };
        let font = egui::FontId::new(size, egui::FontFamily::Monospace);
        let row_h = ui.fonts_mut(|f| f.row_height(&font));
        ui.set_height(row_h);
        let resp = ui.add_sized(
            egui::vec2(width, row_h),
            egui::TextEdit::singleline(&mut line)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(font)
                .text_color(crate::ui_theme::TERM_FG),
        );
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.is_none());
        if resp.lost_focus() && enter {
            let bytes = command_bytes(&line);
            if launch(ui, workspace, bytes) {
                line.clear();
            }
        } else if !pause_prompt_focus && !resp.has_focus() && !ui.ctx().text_edit_focused() {
            resp.request_focus();
        }
        ui.data_mut(|d| d.insert_temp(id, line));
    });
}

/// Opens the default shell in the active tab's folder (or `C:\`). Writes `bytes` when present.
fn launch(ui: &egui::Ui, workspace: &mut Workspace, bytes: Option<Vec<u8>>) -> bool {
    let cwd = crate::layout::new_session_cwd(workspace.active_tab().and_then(|t| t.cwd.as_deref()));
    let profile = crate::shell::default_profile();
    if let Err(e) = workspace.open_tab(ui.ctx(), &profile, Some(cwd)) {
        log::warn!("home prompt failed to open a tab: {e}");
        return false;
    }
    let Some(bytes) = bytes else {
        return true;
    };
    if let Some(tab) = workspace.active_tab_mut() {
        let pane = tab.focused_pane;
        if let Some(session) = tab.sessions.get_mut(&pane) {
            session.write(bytes);
        }
    }
    true
}

fn paint_bold(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) {
    let font = egui::FontId::new(size, egui::FontFamily::Monospace);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, color));
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    // Hack has no bold face; a 1px overstrike is the bold.
    ui.painter().galley(rect.min, galley.clone(), color);
    ui.painter()
        .galley(rect.min + egui::vec2(0.6, 0.0), galley, color);
}

fn line_label(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) {
    ui.add(egui::Label::new(mono(text, size, color)).extend());
}

fn mono(text: &str, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(egui::FontId::new(size, egui::FontFamily::Monospace))
        .color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(battery: Option<&str>) -> Snapshot {
        let s = |t: &str| t.to_string();
        Snapshot {
            user_host: s("ada@ankar"),
            os: s("Windows"),
            kernel_arch: s("10 x64"),
            uptime: s("1h"),
            shell: s("pwsh"),
            display: s("1920x1080"),
            cpu: s("cpu"),
            gpu: s("gpu"),
            memory: s("8 GB"),
            disk: s("100 GB"),
            battery: battery.map(str::to_string),
            locale: s("en-US"),
            version: s("0.1.0"),
        }
    }

    #[test]
    fn rows_dash_until_the_first_read_and_skip_a_missing_battery() {
        let rows = info_rows(None);
        assert!(rows.iter().all(|(_, v)| v == "—"));
        assert!(rows.iter().all(|(k, _)| *k != "Battery"));
        assert_eq!(rows.first().map(|(k, _)| *k), Some("OS"));
        assert_eq!(rows.last().map(|(k, _)| *k), Some("Terminal"));

        let with = snap(Some("80%"));
        let rows = info_rows(Some(&with));
        let keys: Vec<_> = rows.iter().map(|(k, _)| *k).collect();
        let disk = keys.iter().position(|k| *k == "Disk").unwrap();
        assert_eq!(keys[disk + 1], "Battery");
        assert_eq!(keys[disk + 2], "Locale");
        assert_eq!(
            rows.last().map(|(k, v)| (*k, v.as_str())),
            Some(("Terminal", "Ankar 0.1.0"))
        );
        let without = snap(None);
        assert!(info_rows(Some(&without))
            .iter()
            .all(|(k, _)| *k != "Battery"));
    }

    #[test]
    fn enter_on_an_empty_prompt_sends_nothing_and_a_command_sends_cr() {
        assert_eq!(command_bytes(""), None);
        assert_eq!(command_bytes("   \t"), None);
        assert_eq!(command_bytes("dir"), Some(b"dir\r".to_vec()));
        assert_eq!(command_bytes("echo hi"), Some(b"echo hi\r".to_vec()));
    }

    #[test]
    fn a_typed_command_is_not_wrapped_in_cmd_c() {
        let line = r#"echo a&b|c"d^e%f;g h"#;
        let text = String::from_utf8(command_bytes(line).unwrap()).unwrap();
        assert_eq!(text, format!("{line}\r"));
        let lower = text.to_ascii_lowercase();
        assert!(!lower.contains("cmd /c") && !lower.contains("-command"));
    }
}
