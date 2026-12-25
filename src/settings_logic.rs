//! Pure settings helpers (paths, thresholds, reset, startup Run value).

use crate::config::{
    AutoArchiveIdle, Config, Launcher, NewTabDirectory, StartupDirectory,
};
use std::path::{Path, PathBuf};

pub const SYNTAX_THEMES: &[&str] = &[
    "base16-ocean.dark",
    "base16-eighties.dark",
    "base16-mocha.dark",
    "Solarized (dark)",
];

pub fn clamp_waiting_timeout(secs: u64) -> u64 {
    secs.clamp(5, 300)
}

pub fn clamp_long_job_threshold(secs: u64) -> u64 {
    secs.clamp(10, 600)
}

pub fn clamp_scroll_speed(n: u8) -> u8 {
    n.clamp(1, 10)
}

pub fn clamp_toast_duration(secs: u8) -> u8 {
    secs.clamp(2, 15)
}

/// Runtime duration for in-app toasts (honors 1..=30 s if edited in `config.toml`).
pub fn toast_duration(secs: u8) -> std::time::Duration {
    std::time::Duration::from_secs(u64::from(secs.clamp(1, 30)))
}

pub fn clamp_scrollback(lines: usize) -> usize {
    lines.min(50_000)
}

pub fn scroll_wheel_lines(base_lines: i32, scroll_speed: u8) -> i32 {
    let speed = clamp_scroll_speed(scroll_speed) as i32;
    base_lines.saturating_mul(speed)
}

pub fn resolve_path_dir(path: &str) -> Option<PathBuf> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = PathBuf::from(trimmed);
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

pub fn resolve_startup_cwd(
    mode: StartupDirectory,
    home: Option<&Path>,
    last_used: Option<&Path>,
    custom: &str,
) -> Option<PathBuf> {
    match mode {
        StartupDirectory::Home => home.map(Path::to_path_buf),
        StartupDirectory::LastUsed => last_used
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| home.map(Path::to_path_buf)),
        StartupDirectory::Custom => resolve_path_dir(custom).or_else(|| home.map(Path::to_path_buf)),
    }
}

pub fn resolve_new_tab_cwd(
    mode: NewTabDirectory,
    current: Option<&Path>,
    home: Option<&Path>,
    custom: &str,
) -> PathBuf {
    match mode {
        NewTabDirectory::SameAsCurrent => current
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| home.map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from(r"C:\")),
        NewTabDirectory::Home => home
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(r"C:\")),
        NewTabDirectory::Custom => resolve_path_dir(custom)
            .or_else(|| home.map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from(r"C:\")),
    }
}

pub fn auto_archive_after_secs(idle: AutoArchiveIdle) -> Option<u64> {
    match idle {
        AutoArchiveIdle::Never => None,
        AutoArchiveIdle::Day1 => Some(86_400),
        AutoArchiveIdle::Day7 => Some(7 * 86_400),
        AutoArchiveIdle::Day30 => Some(30 * 86_400),
    }
}

pub fn should_auto_archive(idle_secs: u64, threshold: Option<u64>) -> bool {
    threshold.is_some_and(|t| t > 0 && idle_secs >= t)
}

pub fn viewer_font_size_px(viewer_font_size: f32, terminal_font_size: f32) -> f32 {
    if viewer_font_size <= 0.0 {
        terminal_font_size
    } else {
        viewer_font_size.clamp(8.0, 24.0)
    }
}

/// HKCU Run value: quoted path of the executable.
pub fn quoted_run_command(exe: &Path) -> String {
    let text = exe.display().to_string();
    if text.contains(' ') {
        format!("\"{text}\"")
    } else {
        text
    }
}

pub fn log_level_from_ui_index(i: usize) -> &'static str {
    match i {
        0 => "error",
        1 => "warn",
        2 => "info",
        3 => "debug",
        4 => "trace",
        _ => "info",
    }
}

pub fn log_level_ui_index(level: &str) -> usize {
    match level.trim().to_lowercase().as_str() {
        "error" | "off" => 0,
        "warn" => 1,
        "debug" => 3,
        "trace" => 4,
        _ => 2,
    }
}

pub fn syntax_theme_index(name: &str) -> usize {
    SYNTAX_THEMES
        .iter()
        .position(|t| t.eq_ignore_ascii_case(name))
        .unwrap_or(0)
}

pub fn resolve_syntax_theme(name: &str) -> &'static str {
    SYNTAX_THEMES[syntax_theme_index(name)]
}

/// Reset to defaults while keeping pins, archive collapse state, and launchers.
pub fn reset_all_settings(mut cfg: Config) -> Config {
    let pinned_projects = std::mem::take(&mut cfg.pinned_projects);
    let pinned_sessions = std::mem::take(&mut cfg.pinned_sessions);
    let launchers = std::mem::take(&mut cfg.launchers);
    let collapsed_groups = std::mem::take(&mut cfg.collapsed_groups);
    let mut fresh = Config::default();
    fresh.pinned_projects = pinned_projects;
    fresh.pinned_sessions = pinned_sessions;
    fresh.launchers = if launchers.is_empty() {
        fresh.launchers
    } else {
        launchers
    };
    fresh.collapsed_groups = collapsed_groups;
    fresh
}

pub fn launcher_enabled(launchers: &[Launcher], index: usize) -> bool {
    launchers.get(index).is_some_and(|l| l.enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AutoArchiveIdle, NewTabDirectory, StartupDirectory};

    #[test]
    fn startup_cwd_respects_mode_and_fallbacks() {
        let home = std::env::temp_dir();
        let last = std::env::temp_dir().join(format!("ankar-last-{}", std::process::id()));
        std::fs::create_dir_all(&last).unwrap();
        assert_eq!(
            resolve_startup_cwd(StartupDirectory::Home, Some(&home), None, "").as_deref(),
            Some(home.as_path())
        );
        assert_eq!(
            resolve_startup_cwd(StartupDirectory::LastUsed, Some(&home), Some(&last), "")
                .as_deref(),
            Some(last.as_path())
        );
        assert_eq!(
            resolve_startup_cwd(StartupDirectory::LastUsed, Some(&home), None, "").as_deref(),
            Some(home.as_path())
        );
    }

    #[test]
    fn new_tab_cwd_same_as_current_or_home() {
        let home = std::env::temp_dir();
        let cur = home.join(format!("ankar-cur-{}", std::process::id()));
        std::fs::create_dir_all(&cur).unwrap();
        assert_eq!(
            resolve_new_tab_cwd(NewTabDirectory::SameAsCurrent, Some(&cur), Some(&home), ""),
            cur
        );
        assert_eq!(
            resolve_new_tab_cwd(NewTabDirectory::Home, Some(&cur), Some(&home), ""),
            home
        );
    }

    #[test]
    fn auto_archive_thresholds() {
        assert_eq!(auto_archive_after_secs(AutoArchiveIdle::Never), None);
        assert_eq!(auto_archive_after_secs(AutoArchiveIdle::Day7), Some(7 * 86_400));
        assert!(should_auto_archive(7 * 86_400, auto_archive_after_secs(AutoArchiveIdle::Day7)));
        assert!(!should_auto_archive(100, auto_archive_after_secs(AutoArchiveIdle::Day7)));
    }

    #[test]
    fn quoted_run_command_quotes_spaces() {
        assert_eq!(
            quoted_run_command(Path::new(r"C:\Ankar\ankar.exe")),
            r"C:\Ankar\ankar.exe"
        );
        assert_eq!(
            quoted_run_command(Path::new(r"C:\Program Files\ankar.exe")),
            r#""C:\Program Files\ankar.exe""#
        );
    }

    #[test]
    fn reset_keeps_pins_launchers_and_collapsed_groups() {
        let mut cfg = Config::default();
        cfg.pinned_projects.push(String::from(r"C:\pin"));
        cfg.pinned_sessions.push(String::from("alpha"));
        cfg.collapsed_groups.push(String::from("proj"));
        let name = cfg.launchers[0].name.clone();
        cfg.font_size = 20.0;
        let out = reset_all_settings(cfg);
        assert_eq!(out.font_size, Config::default().font_size);
        assert_eq!(out.pinned_projects, vec![String::from(r"C:\pin")]);
        assert_eq!(out.pinned_sessions, vec![String::from("alpha")]);
        assert_eq!(out.collapsed_groups, vec![String::from("proj")]);
        assert!(out.launchers.iter().any(|l| l.name == name));
    }

    #[test]
    fn toast_duration_clamps_to_sane_range() {
        use std::time::Duration;
        assert_eq!(toast_duration(0), Duration::from_secs(1));
        assert_eq!(toast_duration(1), Duration::from_secs(1));
        assert_eq!(toast_duration(5), Duration::from_secs(5));
        assert_eq!(toast_duration(30), Duration::from_secs(30));
        assert_eq!(toast_duration(99), Duration::from_secs(30));
    }
}