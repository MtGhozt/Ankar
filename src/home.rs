//! Built-in Home surface. Not a workspace tab, so it is never saved or spawned.

use crate::config::Config;
use crate::layout::Workspace;
use crate::sysinfo::Snapshot;
use egui::{Color32, CornerRadius, Sense, Stroke};

const HOME_BG: Color32 = Color32::from_rgb(0x0a, 0x0a, 0x0a);
const ART: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xb4);
const RULE: Color32 = Color32::from_rgb(0x2e, 0x2e, 0x2e);

/// Original mark. Not copied from another terminal's art.
const MARK: &[&str] = &[
    "         /^\\",
    "        /   \\",
    "       | o o |",
    "       |  \\_/|",
    "      /|     |\\",
    "     / |     | \\",
    "    /  |_____|  \\",
    "   |  /       \\  |",
    "   | |  ankar  | |",
    "    \\|         |/",
    "     \\_________/",
    "      ||     ||",
    "     /__|   |__\\",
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
    rows.push(("Version", text(|s| &s.version)));
    rows
}

pub fn draw(ui: &mut egui::Ui, workspace: &mut Workspace, config: &Config) {
    ui.painter()
        .rect_filled(ui.max_rect(), CornerRadius::ZERO, HOME_BG);
    // shortcut: the sysinfo thread cannot wake egui, so Home polls while it is open.
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(300));

    let snap = crate::sysinfo::snapshot();
    let header = snap
        .as_ref()
        .map(|s| s.user_host.clone())
        .unwrap_or_else(|| "—".into());
    let rows = info_rows(snap.as_ref());

    let mut page = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(ui.max_rect())
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    page.add_space(28.0);
    page.horizontal(|ui| {
        let width = 560.0;
        let pad = ((ui.available_width() - width) * 0.5).max(0.0);
        ui.add_space(pad);
        ui.spacing_mut().item_spacing.x = 28.0;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for line in MARK {
                ui.label(mono(line, 13.0, ART));
            }
        });
        ui.vertical(|ui| {
            ui.label(mono(&header, 16.0, crate::ui_theme::TERM_FG));
            let (rule, _) = ui.allocate_exact_size(egui::vec2(300.0, 10.0), Sense::hover());
            ui.painter()
                .hline(rule.x_range(), rule.center().y, Stroke::new(1.0, RULE));
            ui.spacing_mut().item_spacing.y = 2.0;
            for (key, value) in &rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.add_sized(
                        [72.0, 16.0],
                        egui::Label::new(mono(key, 13.0, crate::ui_theme::ACCENT)),
                    );
                    ui.label(mono(value, 13.0, crate::ui_theme::TERM_FG));
                });
            }
        });
    });
    page.add_space(16.0);
    paint_ansi(&mut page);
    page.add_space(16.0);
    chips(&mut page, workspace, config);
}

fn paint_ansi(ui: &mut egui::Ui) {
    let ansi = crate::terminal::theme::TermColors::default().ansi;
    for chunk in ansi.chunks(8) {
        ui.horizontal(|ui| {
            let row_w = 8.0 * 18.0 + 7.0 * 4.0;
            ui.add_space(((ui.available_width() - row_w) * 0.5).max(0.0));
            ui.spacing_mut().item_spacing.x = 4.0;
            for color in chunk {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 12.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(2), *color);
            }
        });
    }
}

fn chips(ui: &mut egui::Ui, workspace: &mut Workspace, config: &Config) {
    let launchers = config.launchers.clone();
    let cwd = workspace.active_tab().and_then(|t| t.cwd.clone());
    ui.vertical_centered(|ui| {
        ui.set_max_width(640.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
            if chip(ui, "Terminal").clicked() {
                let profile = crate::shell::default_profile();
                let _ = workspace.open_tab(ui.ctx(), &profile, cwd.clone());
            }
            for launcher in &launchers {
                if chip(ui, &launcher.name).clicked() {
                    let _ = crate::launchers::run_launcher(
                        ui.ctx(),
                        workspace,
                        launcher,
                        cwd.clone(),
                    );
                }
            }
            if chip(ui, "Refresh").clicked() {
                crate::sysinfo::refresh(config.default_shell.clone());
            }
        });
    });
}

fn chip(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(mono(label, 12.0, crate::ui_theme::TEXT_MUTED))
            .fill(crate::ui_theme::CHIP_BG)
            .stroke(Stroke::new(1.0, crate::ui_theme::CHIP_BORDER))
            .corner_radius(CornerRadius::same(4)),
    )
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
        assert_eq!(rows.last().map(|(k, _)| *k), Some("Version"));

        let with = snap(Some("80%"));
        let keys: Vec<_> = info_rows(Some(&with)).iter().map(|(k, _)| *k).collect();
        let disk = keys.iter().position(|k| *k == "Disk").unwrap();
        assert_eq!(keys[disk + 1], "Battery");
        assert_eq!(keys[disk + 2], "Locale");
        let without = snap(None);
        assert!(info_rows(Some(&without)).iter().all(|(k, _)| *k != "Battery"));
    }
}
