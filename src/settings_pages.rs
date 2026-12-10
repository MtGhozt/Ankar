//! Settings category rows (Terminal, Sessions, Notifications, Files, Updates).

use super::{SettingsAction, SettingsModal};
use crate::settings_controls as ctl;
use crate::config::{
    AutoArchiveIdle, BellMode, Config, NewTabDirectory, NewTabPlacement, OpenFilesIn, RightClickMode,
    SidebarDefaultView, StartupDirectory,
};
use crate::i18n::{t, Key};
use crate::settings_logic::{
    auto_archive_after_secs, clamp_long_job_threshold, clamp_scroll_speed, clamp_scrollback,
    clamp_toast_duration, clamp_waiting_timeout, log_level_from_ui_index, log_level_ui_index,
    syntax_theme_index, SYNTAX_THEMES,
};
use crate::shell::ShellProfile;
use crate::ui_theme::{self, TEXT};
use crate::win_startup;
use egui::{RichText, Ui};

impl SettingsModal {
    pub(super) fn draw_terminal(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        profiles: &[ShellProfile],
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        let profile = t(config.language, Key::DefaultProfile);
        let paste = t(config.language, Key::ConfirmMultilinePaste);
        if show(profile) {
            let current = profiles
                .iter()
                .find(|p| p.id == config.default_shell)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| config.default_shell.clone());
            let opts: Vec<String> = profiles.iter().map(|p| p.name.clone()).collect();
            ctl::row(ui, profile, "Shell used for a new session.", |ui| {
                if let Some(i) = ctl::select(ui, "default_shell", &current, &opts, false) {
                    if let Some(p) = profiles.get(i) {
                        config.default_shell = p.id.clone();
                        self.dirty = true;
                    }
                }
            });
        }
        if show("Startup directory") {
            let labels = ["Home", "Last used", "Custom path"];
            let idx = match config.startup_directory {
                StartupDirectory::Home => 0,
                StartupDirectory::LastUsed => 1,
                StartupDirectory::Custom => 2,
            };
            ctl::row(ui, "Startup directory", "First session when nothing is restored.", |ui| {
                if let Some(i) = ctl::segmented(ui, &labels, idx) {
                    config.startup_directory = match i {
                        0 => StartupDirectory::Home,
                        2 => StartupDirectory::Custom,
                        _ => StartupDirectory::LastUsed,
                    };
                    self.dirty = true;
                }
            });
            if config.startup_directory == StartupDirectory::Custom {
                ctl::row(ui, "Custom startup path", "", |ui| {
                    let _ = ctl::underline_text(ui, &mut config.startup_custom_path, r"C:\path");
                    self.dirty = true;
                });
            }
        }
        if show("New tab / split directory") {
            let labels = ["Same as current", "Home", "Custom path"];
            let idx = match config.new_tab_directory {
                NewTabDirectory::SameAsCurrent => 0,
                NewTabDirectory::Home => 1,
                NewTabDirectory::Custom => 2,
            };
            ctl::row(ui, "New tab / split directory", "Folder for a new session.", |ui| {
                if let Some(i) = ctl::segmented(ui, &labels, idx) {
                    config.new_tab_directory = match i {
                        1 => NewTabDirectory::Home,
                        2 => NewTabDirectory::Custom,
                        _ => NewTabDirectory::SameAsCurrent,
                    };
                    self.dirty = true;
                }
            });
        }
        if show("Scrollback lines") {
            let mut lines = config.scrollback_lines as f32;
            ctl::row(ui, "Scrollback lines", "Hard cap 50,000 lines per pane.", |ui| {
                let text = format!("{:.0}", lines);
                if ctl::slider(ui, &mut lines, 0.0..=50_000.0, &text) {
                    config.scrollback_lines = clamp_scrollback(lines as usize);
                    self.dirty = true;
                }
            });
        }
        if show("Scroll speed") {
            let mut speed = config.scroll_speed as f32;
            ctl::row(ui, "Scroll speed", "Lines per wheel notch.", |ui| {
                let text = format!("{:.0}", speed);
                if ctl::slider(ui, &mut speed, 1.0..=10.0, &text) {
                    config.scroll_speed = clamp_scroll_speed(speed as u8);
                    self.dirty = true;
                }
            });
        }
        if show("Copy on select") {
            ctl::row(ui, "Copy on select", "Copy the selection on mouse release.", |ui| {
                if ctl::toggle(ui, &mut config.copy_on_select) {
                    self.dirty = true;
                }
            });
        }
        if show("Right-click") {
            let idx = if config.right_click == RightClickMode::Paste { 1 } else { 0 };
            ctl::row(ui, "Right-click", "Context menu or paste.", |ui| {
                if let Some(i) = ctl::segmented(ui, &["Context menu", "Paste"], idx) {
                    config.right_click = if i == 1 {
                        RightClickMode::Paste
                    } else {
                        RightClickMode::ContextMenu
                    };
                    self.dirty = true;
                }
            });
        }
        if show(paste) {
            ctl::row(ui, paste, "", |ui| {
                if ctl::toggle(ui, &mut config.confirm_multiline_paste) {
                    self.dirty = true;
                }
            });
        }
        if show("OSC 52 clipboard writes") {
            ctl::row(
                ui,
                "OSC 52 clipboard writes",
                "Programs may write the clipboard. Reads stay refused.",
                |ui| {
                    let idx = usize::from(config.osc52_write);
                    if let Some(i) = ctl::segmented(ui, &["Deny", "Allow writes"], idx) {
                        config.osc52_write = i == 1;
                        self.dirty = true;
                    }
                },
            );
        }
        if show("Mouse reporting") {
            ctl::row(ui, "Mouse reporting", "Forward mouse events in mouse mode.", |ui| {
                if ctl::toggle(ui, &mut config.mouse_reporting) {
                    self.dirty = true;
                }
            });
        }
        if show("Alternate scroll") {
            ctl::row(ui, "Alternate scroll", "Wheel sends arrow keys on the alt screen.", |ui| {
                if ctl::toggle(ui, &mut config.alternate_scroll) {
                    self.dirty = true;
                }
            });
        }
        if show("Word separators") {
            ctl::row(ui, "Word separators", "Double-click word selection.", |ui| {
                let _ = ctl::underline_text(ui, &mut config.word_separators, "chars");
                self.dirty = true;
            });
        }
        if show("Bell") {
            let idx = match config.bell {
                BellMode::Off => 0,
                BellMode::Visual => 1,
                BellMode::Sound => 2,
            };
            ctl::row(ui, "Bell", "Terminal bell behaviour.", |ui| {
                if let Some(i) = ctl::segmented(ui, &["Off", "Visual flash", "Windows sound"], idx) {
                    config.bell = match i {
                        1 => BellMode::Visual,
                        2 => BellMode::Sound,
                        _ => BellMode::Off,
                    };
                    self.dirty = true;
                }
            });
        }
        if show("Confirm before closing a running process") {
            ctl::row(ui, "Confirm before closing a running process", "", |ui| {
                if ctl::toggle(ui, &mut config.confirm_close_running) {
                    self.dirty = true;
                }
            });
        }
        if show("Warn before quitting with running sessions") {
            ctl::row(ui, "Warn before quitting with running sessions", "", |ui| {
                if ctl::toggle(ui, &mut config.warn_quit_running) {
                    self.dirty = true;
                }
            });
        }
        None
    }

    pub(super) fn draw_sessions(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        if show("Restore sessions on start") {
            ctl::row(ui, "Restore sessions on start", "Reopen tabs from sessions.json.", |ui| {
                if ctl::toggle(ui, &mut config.restore_sessions_on_start) {
                    self.dirty = true;
                }
            });
        }
        if show("New tab placement") {
            let idx = if config.new_tab_placement == NewTabPlacement::AtEnd { 1 } else { 0 };
            ctl::row(ui, "New tab placement", "", |ui| {
                if let Some(i) = ctl::segmented(ui, &["After current tab", "At end"], idx) {
                    config.new_tab_placement = if i == 1 {
                        NewTabPlacement::AtEnd
                    } else {
                        NewTabPlacement::AfterCurrent
                    };
                    self.dirty = true;
                }
            });
        }
        if show("Sidebar default view") {
            let idx = if config.sidebar_default_view == SidebarDefaultView::Files { 1 } else { 0 };
            ctl::row(ui, "Sidebar default view", "Next launch.", |ui| {
                if let Some(i) = ctl::segmented(ui, &["Sessions", "Files"], idx) {
                    config.sidebar_default_view = if i == 1 {
                        SidebarDefaultView::Files
                    } else {
                        SidebarDefaultView::Sessions
                    };
                    self.dirty = true;
                }
            });
        }
        if show("Group sessions by project") {
            ctl::row(ui, "Group sessions by project", "Flat list when off.", |ui| {
                if ctl::toggle(ui, &mut config.group_sessions_by_project) {
                    self.dirty = true;
                }
            });
        }
        if show("Show pinned section") {
            ctl::row(ui, "Show pinned section", "", |ui| {
                if ctl::toggle(ui, &mut config.show_pinned_section) {
                    self.dirty = true;
                }
            });
        }
        if show("Show launchers") {
            ctl::row(ui, "Show launchers", "Agent launcher row at the bottom.", |ui| {
                if ctl::toggle(ui, &mut config.show_launchers) {
                    self.dirty = true;
                }
            });
        }
        if show("Launchers shown") {
            ctl::section_label(ui, "Launchers shown");
            for i in 0..config.launchers.len() {
                let name = config.launchers[i].name.clone();
                ctl::row(ui, &name, "", |ui| {
                    if ctl::toggle(ui, &mut config.launchers[i].enabled) {
                        self.dirty = true;
                    }
                });
            }
        }
        if show("Show status glyphs on rows") {
            ctl::row(ui, "Show status glyphs on rows", "", |ui| {
                if ctl::toggle(ui, &mut config.show_status_glyphs) {
                    self.dirty = true;
                }
            });
        }
        if show("Waiting timeout") {
            let mut secs = config.waiting_timeout_secs as f32;
            ctl::row(ui, "Waiting timeout", "Seconds without output before Waiting.", |ui| {
                let text = format!("{:.0} s", secs);
                if ctl::slider(ui, &mut secs, 5.0..=300.0, &text) {
                    config.waiting_timeout_secs = clamp_waiting_timeout(secs as u64);
                    self.dirty = true;
                }
            });
        }
        if show("Auto-archive idle sessions after") {
            let opts = ["Never", "1 day", "7 days", "30 days"];
            let thresh = auto_archive_after_secs(config.auto_archive_idle);
            let hint = thresh
                .map(|s| format!("Archives after {s} s idle"))
                .unwrap_or_else(|| "Manual archive only".into());
            let _ = thresh.is_some_and(|t| crate::settings_logic::should_auto_archive(t, Some(t)));
            ctl::row(ui, "Auto-archive idle sessions after", &hint, |ui| {
                if let Some(i) = ctl::select(ui, "auto_arch", opts[config.auto_archive_idle.select_index()], &opts.iter().map(|s| s.to_string()).collect::<Vec<_>>(), false) {
                    config.auto_archive_idle = AutoArchiveIdle::from_index(i);
                    self.dirty = true;
                }
            });
        }
        if show("Show Home tab") {
            ctl::row(ui, "Show Home tab", "", |ui| {
                if ctl::toggle(ui, &mut config.show_home_tab) {
                    self.dirty = true;
                }
            });
        }
        if show("Start Ankar with Windows") {
            let mut enabled = win_startup::read_run_enabled();
            ctl::row(ui, "Start Ankar with Windows", "HKCU Run key named Ankar.", |ui| {
                if ctl::toggle(ui, &mut enabled) {
                    let exe = std::env::current_exe().unwrap_or_default();
                    match win_startup::set_run_enabled(enabled, &exe) {
                        Ok(()) => {}
                        Err(e) => log::warn!("Run key update failed: {e}"),
                    }
                }
            });
        }
        if show("Pinned sessions") {
            ctl::row(ui, "Pinned sessions", "Pins stay on the left of the tab strip.", |_| {});
        }
        if show("Pinned projects") {
            let sub = format!("{} pinned folders in config.", config.pinned_projects.len());
            ctl::row(ui, "Pinned projects", &sub, |_| {});
        }
        if show("Collapsed groups") {
            let sub = format!("{} collapsed project groups.", config.collapsed_groups.len());
            ctl::row(ui, "Collapsed groups", &sub, |_| {});
        }
        None
    }

    pub(super) fn draw_notifications(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        if show("In-app toasts") {
            ctl::row(ui, "In-app toasts", "Inbox notifications while Ankar is open.", |ui| {
                if ctl::toggle(ui, &mut config.in_app_toasts) {
                    self.dirty = true;
                }
            });
        }
        if show("Toast duration") {
            let mut secs = config.toast_duration_secs as f32;
            ctl::row(ui, "Toast duration", "", |ui| {
                let text = format!("{:.0} s", secs);
                if ctl::slider(ui, &mut secs, 2.0..=15.0, &text) {
                    config.toast_duration_secs = clamp_toast_duration(secs as u8);
                    self.dirty = true;
                }
            });
        }
        if show("Windows notifications") || show("Desktop notifications") {
            ctl::row(
                ui,
                "Windows notifications",
                "Toast when a long job finishes while Ankar is unfocused.",
                |ui| {
                    if ctl::toggle(ui, &mut config.notifications) {
                        self.dirty = true;
                    }
                },
            );
        }
        if show("Only when Ankar is unfocused") {
            ctl::row(ui, "Only when Ankar is unfocused", "", |ui| {
                if ctl::toggle(ui, &mut config.notify_only_unfocused) {
                    self.dirty = true;
                }
            });
        }
        if show("Notify when an agent needs you (waiting)") {
            ctl::row(ui, "Notify when an agent needs you (waiting)", "", |ui| {
                if ctl::toggle(ui, &mut config.notify_agent_waiting) {
                    self.dirty = true;
                }
            });
        }
        if show("Notify when a long job finishes") {
            ctl::row(ui, "Notify when a long job finishes", "", |ui| {
                if ctl::toggle(ui, &mut config.notify_long_job_finished) {
                    self.dirty = true;
                }
            });
        }
        if show("Long-running threshold") {
            let mut secs = config.long_job_threshold_secs as f32;
            ctl::row(ui, "Long-running threshold", "", |ui| {
                let text = format!("{:.0} s", secs);
                if ctl::slider(ui, &mut secs, 10.0..=600.0, &text) {
                    config.long_job_threshold_secs = clamp_long_job_threshold(secs as u64);
                    self.dirty = true;
                }
            });
        }
        None
    }

    pub(super) fn draw_files(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        if show("Open files in") {
            let labels = ["Ankar", "Windows app", "Custom"];
            let idx = match config.open_files_in {
                OpenFilesIn::AnkarViewer => 0,
                OpenFilesIn::DefaultApp => 1,
                OpenFilesIn::CustomEditor => 2,
            };
            ctl::row(ui, "Open files in", "", |ui| {
                if let Some(i) = ctl::segmented(ui, &labels, idx) {
                    config.open_files_in = match i {
                        1 => OpenFilesIn::DefaultApp,
                        2 => OpenFilesIn::CustomEditor,
                        _ => OpenFilesIn::AnkarViewer,
                    };
                    self.dirty = true;
                }
            });
        }
        if show("Syntax theme") {
            let themes: Vec<String> = SYNTAX_THEMES.iter().map(|s| (*s).to_string()).collect();
            let current = SYNTAX_THEMES[syntax_theme_index(&config.syntax_theme)].to_string();
            ctl::row(ui, "Syntax theme", "", |ui| {
                if let Some(i) = ctl::select(ui, "syntax_theme", &current, &themes, false) {
                    config.syntax_theme.clone_from(&themes[i]);
                    self.dirty = true;
                }
            });
        }
        if show("Show hidden files") {
            ctl::row(ui, "Show hidden files", "Dimmed when visible.", |ui| {
                if ctl::toggle(ui, &mut config.show_hidden_files) {
                    self.dirty = true;
                }
            });
        }
        if show("Show line numbers") {
            ctl::row(ui, "Show line numbers", "", |ui| {
                if ctl::toggle(ui, &mut config.show_line_numbers) {
                    self.dirty = true;
                }
            });
        }
        if show("Word wrap") {
            ctl::row(ui, "Word wrap", "", |ui| {
                if ctl::toggle(ui, &mut config.word_wrap) {
                    self.dirty = true;
                }
            });
        }
        if show("Viewer font size") {
            let mut px = if config.viewer_font_size <= 0.0 {
                config.font_size
            } else {
                config.viewer_font_size
            };
            ctl::row(ui, "Viewer font size", "Match terminal when at the default.", |ui| {
                let text = if (px - config.font_size).abs() < f32::EPSILON && config.viewer_font_size <= 0.0 {
                    "Same as terminal".to_string()
                } else {
                    format!("{:.0} px", px)
                };
                if ctl::slider(ui, &mut px, 8.0..=24.0, &text) {
                    config.viewer_font_size = if (px - config.font_size).abs() < 0.5 { 0.0 } else { px };
                    self.dirty = true;
                }
            });
        }
        if show("Ignore pattern") {
            ctl::row(ui, "Ignore pattern", "Not saved yet.", |ui| {
                ctl::underline_text(ui, &mut self.files_ignore, "glob");
            });
        }
        None
    }

    pub(super) fn draw_updates(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        config_path: &std::path::Path,
        updates: &mut crate::update::UpdateState,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        let mut action = None;
        let check = t(config.language, Key::CheckUpdatesStartup);
        if show(check) {
            ctl::row(ui, check, "", |ui| {
                if ctl::toggle(ui, &mut config.check_updates) {
                    self.dirty = true;
                }
            });
            updates.draw_settings(ui, config.language);
            ui.add_space(8.0);
        }
        if show("Version") {
            ctl::row(
                ui,
                "Version",
                env!("CARGO_PKG_VERSION"),
                |_| {},
            );
        }
        let file = t(config.language, Key::ConfigFile);
        if show(file) || show("config") {
            ctl::section_label(ui, file);
            ui.label(ui_theme::text_sub(config_path.display().to_string()));
            ui.horizontal(|ui| {
                let name = config_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "config.toml".into());
                if ctl::outline_button(
                    ui,
                    None,
                    &crate::i18n::fill(config.language, Key::OpenNamed, "{name}", &name),
                )
                .clicked()
                {
                    action = Some(SettingsAction::OpenConfigInExplorer);
                }
                if ctl::outline_button(ui, None, t(config.language, Key::ViewInAnkar)).clicked() {
                    action = Some(SettingsAction::OpenConfigInViewer);
                }
            });
        }
        if show("Log level") {
            let labels = ["Off", "Error", "Warn", "Info", "Debug"];
            let idx = log_level_ui_index(&config.log_level);
            ctl::row(ui, "Log level", "RUST_LOG overrides config.", |ui| {
                if let Some(i) = ctl::select(ui, "log_level", labels[idx], &labels.iter().map(|s| s.to_string()).collect::<Vec<_>>(), false) {
                    config.log_level = log_level_from_ui_index(i).into();
                    self.dirty = true;
                }
            });
        }
        if show("Open logs folder")
            && ctl::outline_button(ui, None, "Open logs folder").clicked()
        {
            action = Some(SettingsAction::OpenLogsFolder);
        }
        if show("Reset all settings") {
            ui.add_space(8.0);
            if ctl::danger_text(ui, "Reset all settings").clicked() {
                self.reset_confirm = true;
            }
        }
        if self.reset_confirm {
            let title = RichText::new("Reset all settings?").color(TEXT);
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ui.ctx(), |ui| {
                    ui.label("Restore defaults. Pins, archive state, and launchers are kept.");
                    ui.horizontal(|ui| {
                        if ctl::outline_button(ui, None, "Cancel").clicked() {
                            self.reset_confirm = false;
                        }
                        if ctl::outline_button(ui, None, "Reset").clicked() {
                            self.reset_confirm = false;
                            action = Some(SettingsAction::ResetAllSettings);
                        }
                    });
                });
        }
        action
    }
}