//! Settings category rows (Terminal, Sessions, Notifications, Files, Updates).

use super::{SettingsAction, SettingsModal};
use crate::settings_controls as ctl;
use crate::config::{
    BellMode, Config, NewTabDirectory, NewTabPlacement, OpenFilesIn, RightClickMode,
    SidebarDefaultView, StartupDirectory,
};
use crate::i18n::{self, t, Key};
use crate::settings_logic::{
    clamp_long_job_threshold, clamp_scroll_speed, clamp_scrollback,
    clamp_toast_duration, clamp_waiting_timeout, log_level_from_ui_index, log_level_ui_index,
    syntax_theme_index, SYNTAX_THEMES,
};
use crate::shell::ShellProfile;
use crate::ui_theme::TEXT;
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
        let lang = config.language;
        let profile = t(lang, Key::DefaultProfile);
        let paste = t(lang, Key::ConfirmMultilinePaste);
        if show(profile) {
            let current = profiles
                .iter()
                .find(|p| p.id == config.default_shell)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| config.default_shell.clone());
            let opts: Vec<String> = profiles.iter().map(|p| p.name.clone()).collect();
            ctl::row(ui, profile, t(lang, Key::SetDefaultProfileSub), |ui| {
                if let Some(i) = ctl::select(ui, "default_shell", &current, &opts, false) {
                    if let Some(p) = profiles.get(i) {
                        config.default_shell = p.id.clone();
                        self.dirty = true;
                    }
                }
            });
        }
        if show(t(lang, Key::SetStartupDirectory)) {
            let labels = [t(lang, Key::SetOptHome), t(lang, Key::SetOptLastUsed), t(lang, Key::SetOptCustomPath)];
            let idx = match config.startup_directory {
                StartupDirectory::Home => 0,
                StartupDirectory::LastUsed => 1,
                StartupDirectory::Custom => 2,
            };
            ctl::row(ui, t(lang, Key::SetStartupDirectory), t(lang, Key::SetStartupDirectorySub), |ui| {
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
                ctl::row(ui, t(lang, Key::SetCustomStartupPath), "", |ui| {
                    if ctl::underline_text(ui, &mut config.startup_custom_path, t(lang, Key::SetHintPath)).changed() {
                        self.dirty = true;
                    }
                });
            }
        }
        if show(t(lang, Key::SetNewTabDirectory)) {
            let labels = [t(lang, Key::SetOptSameAsCurrent), t(lang, Key::SetOptHome), t(lang, Key::SetOptCustomPath)];
            let idx = match config.new_tab_directory {
                NewTabDirectory::SameAsCurrent => 0,
                NewTabDirectory::Home => 1,
                NewTabDirectory::Custom => 2,
            };
            ctl::row(ui, t(lang, Key::SetNewTabDirectory), t(lang, Key::SetNewTabDirectorySub), |ui| {
                if let Some(i) = ctl::segmented(ui, &labels, idx) {
                    config.new_tab_directory = match i {
                        1 => NewTabDirectory::Home,
                        2 => NewTabDirectory::Custom,
                        _ => NewTabDirectory::SameAsCurrent,
                    };
                    self.dirty = true;
                }
            });
            if config.new_tab_directory == NewTabDirectory::Custom {
                ctl::row(ui, t(lang, Key::SetCustomNewTabPath), "", |ui| {
                    if ctl::underline_text(ui, &mut config.new_tab_custom_path, t(lang, Key::SetHintPath)).changed() {
                        self.dirty = true;
                    }
                });
            }
        }
        if show(t(lang, Key::SetScrollbackLines)) {
            let mut lines = config.scrollback_lines as f32;
            ctl::row(ui, t(lang, Key::SetScrollbackLines), t(lang, Key::SetScrollbackLinesSub), |ui| {
                let text = format!("{:.0}", lines);
                if ctl::slider(ui, &mut lines, 0.0..=50_000.0, &text) {
                    config.scrollback_lines = clamp_scrollback(lines as usize);
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetScrollSpeed)) {
            let mut speed = config.scroll_speed as f32;
            ctl::row(ui, t(lang, Key::SetScrollSpeed), t(lang, Key::SetScrollSpeedSub), |ui| {
                let text = format!("{:.0}", speed);
                if ctl::slider(ui, &mut speed, 1.0..=10.0, &text) {
                    config.scroll_speed = clamp_scroll_speed(speed as u8);
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetCopyOnSelect)) {
            ctl::row(ui, t(lang, Key::SetCopyOnSelect), t(lang, Key::SetCopyOnSelectSub), |ui| {
                if ctl::toggle(ui, &mut config.copy_on_select) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetRightClick)) {
            let idx = if config.right_click == RightClickMode::Paste { 1 } else { 0 };
            ctl::row(ui, t(lang, Key::SetRightClick), t(lang, Key::SetRightClickSub), |ui| {
                if let Some(i) = ctl::segmented(ui, &[t(lang, Key::SetContextMenu), t(lang, Key::Paste)], idx) {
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
        if show(t(lang, Key::SetOsc52Writes)) {
            ctl::row(
                ui,
                t(lang, Key::SetOsc52Writes),
                t(lang, Key::SetOsc52WritesSub),
                |ui| {
                    let idx = usize::from(config.osc52_write);
                    if let Some(i) = ctl::segmented(ui, &[t(lang, Key::SetDeny), t(lang, Key::SetAllowWrites)], idx) {
                        config.osc52_write = i == 1;
                        self.dirty = true;
                    }
                },
            );
        }
        if show(t(lang, Key::SetShellIntegration)) {
            ctl::row(
                ui,
                t(lang, Key::SetShellIntegration),
                t(lang, Key::SetShellIntegrationSub),
                |ui| {
                    if ctl::toggle(ui, &mut config.shell_integration) {
                        self.dirty = true;
                    }
                },
            );
        }
        if show(t(lang, Key::SetMouseReporting)) {
            ctl::row(ui, t(lang, Key::SetMouseReporting), t(lang, Key::SetMouseReportingSub), |ui| {
                if ctl::toggle(ui, &mut config.mouse_reporting) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetAlternateScroll)) {
            ctl::row(ui, t(lang, Key::SetAlternateScroll), t(lang, Key::SetAlternateScrollSub), |ui| {
                if ctl::toggle(ui, &mut config.alternate_scroll) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetWordSeparators)) {
            ctl::row(ui, t(lang, Key::SetWordSeparators), t(lang, Key::SetWordSeparatorsSub), |ui| {
                if ctl::underline_text(ui, &mut config.word_separators, t(lang, Key::SetHintChars)).changed() {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetBell)) {
            let idx = match config.bell {
                BellMode::Off => 0,
                BellMode::Visual => 1,
                BellMode::Sound => 2,
            };
            ctl::row(ui, t(lang, Key::SetBell), t(lang, Key::SetBellSub), |ui| {
                if let Some(i) = ctl::segmented(ui, &[t(lang, Key::SetLogOff), t(lang, Key::SetBellVisual), t(lang, Key::SetBellSound)], idx) {
                    config.bell = match i {
                        1 => BellMode::Visual,
                        2 => BellMode::Sound,
                        _ => BellMode::Off,
                    };
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetConfirmCloseRunning)) {
            ctl::row(ui, t(lang, Key::SetConfirmCloseRunning), "", |ui| {
                if ctl::toggle(ui, &mut config.confirm_close_running) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetWarnQuitRunning)) {
            ctl::row(ui, t(lang, Key::SetWarnQuitRunning), "", |ui| {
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
        let lang = config.language;
        if show(t(lang, Key::SetRestoreSessions)) {
            ctl::row(ui, t(lang, Key::SetRestoreSessions), t(lang, Key::SetRestoreSessionsSub), |ui| {
                if ctl::toggle(ui, &mut config.restore_sessions_on_start) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetNewTabPlacement)) {
            let idx = if config.new_tab_placement == NewTabPlacement::AtEnd { 1 } else { 0 };
            ctl::row(ui, t(lang, Key::SetNewTabPlacement), "", |ui| {
                if let Some(i) = ctl::segmented(ui, &[t(lang, Key::SetAfterCurrentTab), t(lang, Key::SetAtEnd)], idx) {
                    config.new_tab_placement = if i == 1 {
                        NewTabPlacement::AtEnd
                    } else {
                        NewTabPlacement::AfterCurrent
                    };
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetSidebarDefaultView)) {
            let idx = if config.sidebar_default_view == SidebarDefaultView::Files { 1 } else { 0 };
            ctl::row(ui, t(lang, Key::SetSidebarDefaultView), t(lang, Key::SetSidebarDefaultViewSub), |ui| {
                if let Some(i) = ctl::segmented(ui, &[t(lang, Key::Sessions), t(lang, Key::SetNavFiles)], idx) {
                    config.sidebar_default_view = if i == 1 {
                        SidebarDefaultView::Files
                    } else {
                        SidebarDefaultView::Sessions
                    };
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetGroupByProject)) {
            ctl::row(ui, t(lang, Key::SetGroupByProject), t(lang, Key::SetGroupByProjectSub), |ui| {
                if ctl::toggle(ui, &mut config.group_sessions_by_project) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetShowPinnedSection)) {
            ctl::row(ui, t(lang, Key::SetShowPinnedSection), "", |ui| {
                if ctl::toggle(ui, &mut config.show_pinned_section) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetShowLaunchers)) {
            ctl::row(ui, t(lang, Key::SetShowLaunchers), t(lang, Key::SetShowLaunchersSub), |ui| {
                if ctl::toggle(ui, &mut config.show_launchers) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetLaunchersShown)) {
            ctl::section_label(ui, t(lang, Key::SetLaunchersShown));
            for i in 0..config.launchers.len() {
                let name = config.launchers[i].name.clone();
                ctl::row(ui, &name, "", |ui| {
                    if ctl::toggle(ui, &mut config.launchers[i].enabled) {
                        self.dirty = true;
                    }
                });
            }
        }
        if show(t(lang, Key::SetShowStatusGlyphs)) {
            ctl::row(ui, t(lang, Key::SetShowStatusGlyphs), "", |ui| {
                if ctl::toggle(ui, &mut config.show_status_glyphs) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetWaitingTimeout)) {
            let mut secs = config.waiting_timeout_secs as f32;
            ctl::row(ui, t(lang, Key::SetWaitingTimeout), t(lang, Key::SetWaitingTimeoutSub), |ui| {
                let text = format!("{:.0} s", secs);
                if ctl::slider(ui, &mut secs, 5.0..=300.0, &text) {
                    config.waiting_timeout_secs = clamp_waiting_timeout(secs as u64);
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetShowHomeTab)) {
            ctl::row(ui, t(lang, Key::SetShowHomeTab), "", |ui| {
                if ctl::toggle(ui, &mut config.show_home_tab) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetStartWithWindows)) {
            let mut enabled = win_startup::read_run_enabled();
            ctl::row(ui, t(lang, Key::SetStartWithWindows), t(lang, Key::SetStartWithWindowsSub), |ui| {
                if ctl::toggle(ui, &mut enabled) {
                    let exe = std::env::current_exe().unwrap_or_default();
                    match win_startup::set_run_enabled(enabled, &exe) {
                        Ok(()) => {}
                        Err(e) => log::warn!("Run key update failed: {e}"),
                    }
                }
            });
        }
        if show(t(lang, Key::SetPinnedSessions)) {
            ctl::row(ui, t(lang, Key::SetPinnedSessions), t(lang, Key::SetPinnedSessionsSub), |_| {});
        }
        if show(t(lang, Key::SetPinnedProjects)) {
            let sub = i18n::fill(lang, Key::SetPinnedProjectsSub, "{n}", &config.pinned_projects.len().to_string());
            ctl::row(ui, t(lang, Key::SetPinnedProjects), &sub, |_| {});
        }
        if show(t(lang, Key::SetCollapsedGroups)) {
            let sub = i18n::fill(lang, Key::SetCollapsedGroupsSub, "{n}", &config.collapsed_groups.len().to_string());
            ctl::row(ui, t(lang, Key::SetCollapsedGroups), &sub, |_| {});
        }
        None
    }

    pub(super) fn draw_notifications(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        show: &dyn Fn(&str) -> bool,
    ) -> Option<SettingsAction> {
        let lang = config.language;
        if show(t(lang, Key::SetInAppToasts)) {
            ctl::row(ui, t(lang, Key::SetInAppToasts), t(lang, Key::SetInAppToastsSub), |ui| {
                if ctl::toggle(ui, &mut config.in_app_toasts) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetToastDuration)) {
            let mut secs = config.toast_duration_secs as f32;
            ctl::row(ui, t(lang, Key::SetToastDuration), "", |ui| {
                let text = format!("{:.0} s", secs);
                if ctl::slider(ui, &mut secs, 2.0..=15.0, &text) {
                    config.toast_duration_secs = clamp_toast_duration(secs as u8);
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetWindowsNotifications)) || show(t(lang, Key::SetDesktopNotifications)) {
            ctl::row(
                ui,
                t(lang, Key::SetWindowsNotifications),
                t(lang, Key::SetWindowsNotificationsSub),
                |ui| {
                    if ctl::toggle(ui, &mut config.notifications) {
                        self.dirty = true;
                    }
                },
            );
        }
        if show(t(lang, Key::SetOnlyWhenUnfocused)) {
            ctl::row(ui, t(lang, Key::SetOnlyWhenUnfocused), "", |ui| {
                if ctl::toggle(ui, &mut config.notify_only_unfocused) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetNotifyWaiting)) {
            ctl::row(ui, t(lang, Key::SetNotifyWaiting), "", |ui| {
                if ctl::toggle(ui, &mut config.notify_agent_waiting) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetNotifyLongJob)) {
            ctl::row(ui, t(lang, Key::SetNotifyLongJob), "", |ui| {
                if ctl::toggle(ui, &mut config.notify_long_job_finished) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetLongJobThreshold)) {
            let mut secs = config.long_job_threshold_secs as f32;
            ctl::row(ui, t(lang, Key::SetLongJobThreshold), "", |ui| {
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
        let lang = config.language;
        if show(t(lang, Key::SetOpenFilesIn)) {
            let labels = [t(lang, Key::SetOpenInAnkar), t(lang, Key::SetOpenInWindows), t(lang, Key::SetOpenInCustom)];
            let idx = match config.open_files_in {
                OpenFilesIn::AnkarViewer => 0,
                OpenFilesIn::DefaultApp => 1,
                OpenFilesIn::CustomEditor => 2,
            };
            ctl::row(ui, t(lang, Key::SetOpenFilesIn), "", |ui| {
                if let Some(i) = ctl::segmented(ui, &labels, idx) {
                    config.open_files_in = match i {
                        1 => OpenFilesIn::DefaultApp,
                        2 => OpenFilesIn::CustomEditor,
                        _ => OpenFilesIn::AnkarViewer,
                    };
                    self.dirty = true;
                }
            });
            if config.open_files_in == OpenFilesIn::CustomEditor {
                ctl::row(ui, t(lang, Key::SetCustomEditor), t(lang, Key::SetCustomEditorSub), |ui| {
                    if ctl::underline_text(ui, &mut config.files_custom_editor, t(lang, Key::SetHintEditor)).changed() {
                        self.dirty = true;
                    }
                });
            }
        }
        if show(t(lang, Key::SetSyntaxTheme)) {
            let themes: Vec<String> = SYNTAX_THEMES.iter().map(|s| (*s).to_string()).collect();
            let current = SYNTAX_THEMES[syntax_theme_index(&config.syntax_theme)].to_string();
            ctl::row(ui, t(lang, Key::SetSyntaxTheme), "", |ui| {
                if let Some(i) = ctl::select(ui, "syntax_theme", &current, &themes, false) {
                    config.syntax_theme.clone_from(&themes[i]);
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetShowHiddenFiles)) {
            ctl::row(ui, t(lang, Key::SetShowHiddenFiles), t(lang, Key::SetShowHiddenFilesSub), |ui| {
                if ctl::toggle(ui, &mut config.show_hidden_files) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetShowLineNumbers)) {
            ctl::row(ui, t(lang, Key::SetShowLineNumbers), "", |ui| {
                if ctl::toggle(ui, &mut config.show_line_numbers) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetWordWrap)) {
            ctl::row(ui, t(lang, Key::SetWordWrap), "", |ui| {
                if ctl::toggle(ui, &mut config.word_wrap) {
                    self.dirty = true;
                }
            });
        }
        if show(t(lang, Key::SetViewerFontSize)) {
            let mut px = if config.viewer_font_size <= 0.0 {
                config.font_size
            } else {
                config.viewer_font_size
            };
            ctl::row(ui, t(lang, Key::SetViewerFontSize), t(lang, Key::SetViewerFontSizeSub), |ui| {
                let text = if (px - config.font_size).abs() < f32::EPSILON && config.viewer_font_size <= 0.0 {
                    t(lang, Key::SetSameAsTerminal).to_string()
                } else {
                    format!("{:.0} px", px)
                };
                if ctl::slider(ui, &mut px, 8.0..=24.0, &text) {
                    config.viewer_font_size = if (px - config.font_size).abs() < 0.5 { 0.0 } else { px };
                    self.dirty = true;
                }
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
        self.draw_updates_with_portable(
            ui,
            config,
            config_path,
            updates,
            show,
            crate::config::is_portable(),
        )
    }

    pub(super) fn draw_updates_with_portable(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        config_path: &std::path::Path,
        updates: &mut crate::update::UpdateState,
        show: &dyn Fn(&str) -> bool,
        portable: bool,
    ) -> Option<SettingsAction> {
        let lang = config.language;
        let mut action = None;
        let check = t(lang, Key::CheckUpdatesStartup);
        if show(check) {
            ctl::row(ui, check, "", |ui| {
                if portable {
                    ctl::mono_value(ui, t(lang, Key::UpdatePortableDisabled));
                } else if ctl::toggle(ui, &mut config.check_updates) {
                    self.dirty = true;
                }
            });
        }
        let now = t(lang, Key::CheckUpdatesNow);
        if show(now) {
            let status = if portable {
                String::new()
            } else {
                updates.settings_status_line(lang)
            };
            ctl::row(ui, now, &status, |ui| {
                if portable {
                    ctl::mono_value(ui, t(lang, Key::UpdatePortableDisabled));
                } else if updates.draw_check_now_pill(ui, lang) {
                    updates.check_now(ui.ctx());
                }
            });
        }
        if show(t(lang, Key::SetVersion)) {
            ctl::row(ui, t(lang, Key::SetVersion), "", |ui| {
                ctl::mono_value(ui, env!("CARGO_PKG_VERSION"));
            });
        }
        let file = t(lang, Key::ConfigFile);
        if show(file) || show("config") {
            ctl::row(ui, file, &config_path.display().to_string(), |ui| {
                if ctl::outline_pill(ui, t(lang, Key::Open)).clicked() {
                    action = Some(SettingsAction::OpenConfigInExplorer);
                }
                if ctl::outline_pill(ui, t(lang, Key::ViewInAnkar)).clicked() {
                    action = Some(SettingsAction::OpenConfigInViewer);
                }
            });
        }
        if show(t(lang, Key::SetLogLevel)) {
            let labels = [
                t(lang, Key::SetLogError),
                t(lang, Key::SetLogWarn),
                t(lang, Key::SetLogInfo),
                t(lang, Key::SetLogDebug),
                t(lang, Key::SetLogTrace),
            ];
            let idx = log_level_ui_index(&config.log_level);
            let opts: Vec<String> = labels.iter().map(|s| (*s).to_string()).collect();
            ctl::row(ui, t(lang, Key::SetLogLevel), t(lang, Key::SetLogLevelSub), |ui| {
                if let Some(i) = ctl::select(ui, "log_level", labels[idx], &opts, false) {
                    config.log_level = log_level_from_ui_index(i).into();
                    self.dirty = true;
                }
                if ctl::outline_pill(ui, t(lang, Key::OpenLogFolder)).clicked() {
                    action = Some(SettingsAction::OpenLogsFolder);
                }
            });
        }
        if show(t(lang, Key::SetResetAllSettings)) {
            ctl::row(ui, t(lang, Key::SetResetAllSettings), "", |ui| {
                if ctl::danger_text(ui, t(lang, Key::SetResetAllSettings)).clicked() {
                    self.reset_confirm = true;
                }
            });
        }
        if self.reset_confirm {
            let title = RichText::new(t(lang, Key::SetResetAllSettingsAsk)).color(TEXT);
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ui.ctx(), |ui| {
                    ui.label(t(lang, Key::SetResetAllSettingsSub));
                    ui.horizontal(|ui| {
                        if ctl::outline_button(ui, None, t(lang, Key::Cancel)).clicked() {
                            self.reset_confirm = false;
                        }
                        if ctl::outline_button(ui, None, t(lang, Key::SetReset)).clicked() {
                            self.reset_confirm = false;
                            action = Some(SettingsAction::ResetAllSettings);
                        }
                    });
                });
        }
        action
    }
}