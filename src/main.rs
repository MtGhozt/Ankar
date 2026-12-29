#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent_history;
mod app;
mod changes;
mod close_confirm;
mod config;
mod files;
mod launchers;
mod layout;
mod color_check;
mod dir_picker;
mod dotmatrix;
mod folder_pick;
mod footer;
mod git_watch;
mod gitinfo;
mod home;
mod i18n;
mod inbox;
mod logging;
mod logos;
mod notify;
mod palette;
mod pane_tree;
mod settings;
mod settings_controls;
mod settings_logic;
mod win_startup;
mod shortcuts;
mod persist;
mod procs;
mod quick_peek;
mod shell;
mod sidebar;
mod tab_bar;
mod term_fonts;
#[cfg(test)]
mod layout_guard;
mod stats;
mod status;
mod sysinfo;
mod terminal;
mod ui_theme;
mod update;
mod usage_limits;
mod voice_controls;
mod window_watch;
#[cfg(windows)]
mod win_effect;
mod winpath;

use anyhow::Context;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Bumped whenever we need Matias to confirm he's running a fresh binary.
const BUILD_MARK: &str = "r15";

/// What `ankar` was asked to do. `Run.dir` is the raw positional path, not yet resolved.
#[derive(Debug, PartialEq)]
enum Cli {
    Version,
    Help,
    Run {
        window_size: Option<[f32; 2]>,
        dir: Option<PathBuf>,
        /// `--demo-tabs N` without `--screenshot`: stay open with N shells. 0 keeps normal restore.
        demo_tabs: u8,
    },
    /// Dev-only. Not listed in `--help`. See `docs/harness/screenshots.md`.
    Screenshot {
        out: PathBuf,
        page: String,
        size: [f32; 2],
        sidebar: bool,
        lang: Option<i18n::Language>,
        open_menu: Option<app::ShotOpenMenu>,
        demo_tabs: u8,
        sidebar_files: bool,
        scroll_y: f32,
        sidebar_projects_expanded: bool,
        shot_hover_project_row: bool,
    },
    /// Hidden installer helpers. Not listed in `--help`.
    PathAdd(String),
    PathRemove(String),
    Fail(&'static str),
}

/// `args` is `std::env::args_os()` without argv0.
fn parse_cli<I, S>(args: I) -> Cli
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut window_size = None;
    let mut dir = None;
    let mut shot_out: Option<PathBuf> = None;
    let mut shot_page: Option<String> = None;
    let mut shot_size: Option<[f32; 2]> = None;
    let mut shot_sidebar: Option<bool> = None;
    let mut shot_lang: Option<i18n::Language> = None;
    let mut shot_open_menu: Option<app::ShotOpenMenu> = None;
    let mut shot_demo_tabs: Option<u8> = None;
    let mut shot_sidebar_files = false;
    let mut shot_scroll_y = 0.0_f32;
    let mut shot_sidebar_projects_expanded = false;
    let mut shot_hover_project_row = false;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let arg = arg.as_ref();
        if arg == "--version" || arg == "-V" {
            return Cli::Version;
        }
        if arg == "--help" || arg == "-h" {
            return Cli::Help;
        }
        let text = arg.to_string_lossy();
        if arg == "--screenshot" {
            let Some(val) = iter.next() else {
                return Cli::Fail("--screenshot needs a path");
            };
            shot_out = Some(PathBuf::from(val.as_ref()));
            continue;
        }
        if arg == "--page" {
            let Some(val) = iter.next() else {
                return Cli::Fail("--page needs a name");
            };
            shot_page = Some(val.as_ref().to_string_lossy().into_owned());
            continue;
        }
        if let Some(rest) = text.strip_prefix("--size=") {
            shot_size = parse_wh(rest);
            if shot_size.is_none() {
                return Cli::Fail("--size is WIDTHxHEIGHT");
            }
            continue;
        }
        if arg == "--size" {
            let Some(val) = iter.next() else {
                return Cli::Fail("--size is WIDTHxHEIGHT");
            };
            shot_size = parse_wh(&val.as_ref().to_string_lossy());
            if shot_size.is_none() {
                return Cli::Fail("--size is WIDTHxHEIGHT");
            }
            continue;
        }
        if arg == "--sidebar" {
            let Some(val) = iter.next() else {
                return Cli::Fail("--sidebar is on or off");
            };
            shot_sidebar = match val.as_ref().to_string_lossy().as_ref() {
                "on" => Some(true),
                "off" => Some(false),
                _ => return Cli::Fail("--sidebar is on or off"),
            };
            continue;
        }
        if arg == "--lang" {
            let Some(val) = iter.next() else {
                return Cli::Fail("--lang is es or en");
            };
            shot_lang = match val.as_ref().to_string_lossy().as_ref() {
                "es" => Some(i18n::Language::Es),
                "en" => Some(i18n::Language::En),
                _ => return Cli::Fail("--lang is es or en"),
            };
            continue;
        }
        if arg == "--open-menu" {
            let Some(val) = iter.next() else {
                return Cli::Fail("--open-menu needs session-context|new-tab-profiles|font-picker|language|stats|inbox|term-search|viewer|close-confirm|update|history|usage|palette");
            };
            let name = val.as_ref().to_string_lossy();
            let Some(menu) = app::ShotOpenMenu::parse(&name) else {
                return Cli::Fail("--open-menu needs session-context|new-tab-profiles|font-picker|language|stats|inbox|term-search|viewer|close-confirm|update|history|usage|palette");
            };
            shot_open_menu = Some(menu);
            continue;
        }
        if arg == "--sidebar-view" {
            let Some(val) = iter.next() else {
                return Cli::Fail("--sidebar-view is sessions or files");
            };
            shot_sidebar_files = match val.as_ref().to_string_lossy().as_ref() {
                "files" => true,
                "sessions" => false,
                _ => return Cli::Fail("--sidebar-view is sessions or files"),
            };
            continue;
        }
        if arg == "--demo-tabs" {
            let Some(val) = iter.next() else {
                return Cli::Fail("--demo-tabs needs a count");
            };
            let n: u8 = match val.as_ref().to_string_lossy().parse() {
                Ok(n) if n > 0 => n,
                _ => return Cli::Fail("--demo-tabs needs a positive count"),
            };
            shot_demo_tabs = Some(n);
            continue;
        }
        if arg == "--sidebar-projects" {
            let Some(val) = iter.next() else {
                return Cli::Fail("--sidebar-projects is expanded or collapsed");
            };
            shot_sidebar_projects_expanded = match val.as_ref().to_string_lossy().as_ref() {
                "expanded" => true,
                "collapsed" => false,
                _ => return Cli::Fail("--sidebar-projects is expanded or collapsed"),
            };
            continue;
        }
        if arg == "--sidebar-hover-project" {
            shot_hover_project_row = true;
            continue;
        }
        if arg == "--scroll" {
            let Some(val) = iter.next() else {
                return Cli::Fail("--scroll needs a pixel offset");
            };
            let y: f32 = match val.as_ref().to_string_lossy().parse() {
                Ok(y) if y >= 0.0 => y,
                _ => return Cli::Fail("--scroll needs a non-negative pixel offset"),
            };
            shot_scroll_y = y;
            continue;
        }
        if let Some(rest) = text.strip_prefix("--window-size=") {
            window_size = parse_wh(rest);
            continue;
        }
        if arg == "--window-size" {
            if let Some(val) = iter.next() {
                window_size = parse_wh(&val.as_ref().to_string_lossy());
            }
            continue;
        }
        if arg == "--path-add" || arg == "--path-remove" {
            let adding = arg == "--path-add";
            let Some(dir) = iter.next() else {
                return Cli::Fail(if adding {
                    "--path-add needs a directory"
                } else {
                    "--path-remove needs a directory"
                });
            };
            let dir = sanitize_cli_path(dir.as_ref()).to_string_lossy().into_owned();
            if dir.is_empty() {
                return Cli::Fail("directory is empty");
            }
            return if adding {
                Cli::PathAdd(dir)
            } else {
                Cli::PathRemove(dir)
            };
        }
        if arg == "--" {
            if let Some(val) = iter.next() {
                if dir.is_none() && shot_out.is_none() {
                    dir = Some(sanitize_cli_path(val.as_ref()));
                }
            }
            break;
        }
        if text.starts_with('-') {
            continue;
        }
        if dir.is_none() && shot_out.is_none() {
            dir = Some(sanitize_cli_path(arg));
        }
    }
    if shot_out.is_some() || shot_page.is_some() {
        let Some(out) = shot_out else {
            return Cli::Fail("--screenshot needs a path");
        };
        if out.as_os_str().is_empty() {
            return Cli::Fail("--screenshot needs a path");
        }
        let Some(page) = shot_page else {
            return Cli::Fail("--page needs a name");
        };
        if !shot_page_ok(&page) {
            return Cli::Fail("--page must be home or settings/<section>");
        }
        return Cli::Screenshot {
            out,
            page,
            size: shot_size.unwrap_or([1280.0, 720.0]),
            sidebar: shot_sidebar.unwrap_or(true),
            lang: shot_lang,
            open_menu: shot_open_menu,
            demo_tabs: shot_demo_tabs.unwrap_or(1),
            sidebar_files: shot_sidebar_files,
            scroll_y: shot_scroll_y,
            sidebar_projects_expanded: shot_sidebar_projects_expanded,
            shot_hover_project_row,
        };
    }
    Cli::Run {
        window_size,
        dir,
        demo_tabs: shot_demo_tabs.unwrap_or(0),
    }
}

fn shot_page_ok(page: &str) -> bool {
    page == "home"
        || page == "terminal"
        || page.strip_prefix("settings/").is_some_and(|rest| !rest.is_empty())
}

fn version_text() -> String {
    format!("Ankar {}", env!("CARGO_PKG_VERSION"))
}

fn help_text() -> String {
    format!(
        "{}\n\nUsage: ankar [PATH]\n\n  PATH            Open the initial terminal here (a file uses its parent)\n  --version, -V   Print version and exit\n  --help, -h      Show this help\n",
        version_text()
    )
}

/// Release builds are a GUI subsystem, so they start with no console. `--version` and
/// `--help` attach the parent console (or allocate one if there is no parent) and only
/// then print. A normal launch never calls this.
fn print_and_exit(text: &str) -> ! {
    attach_parent_console();
    println!("{text}");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    std::process::exit(0);
}

#[cfg(not(windows))]
fn attach_parent_console() {}

/// Bind stdout/stderr to the parent console so `println!` is visible from a shell.
/// A redirected pipe or file is left alone. No-op when a console is already attached
/// (debug builds). Does nothing for a normal GUI launch — only `print_and_exit` calls it.
#[cfg(windows)]
fn attach_parent_console() {
    use std::ffi::c_void;

    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const INVALID_HANDLE_VALUE: isize = -1;
    const FILE_TYPE_DISK: u32 = 1;
    const FILE_TYPE_PIPE: u32 = 3;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const OPEN_EXISTING: u32 = 3;

    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dwProcessId: u32) -> i32;
        fn AllocConsole() -> i32;
        fn GetConsoleWindow() -> *mut c_void;
        fn GetStdHandle(nStdHandle: u32) -> *mut c_void;
        fn SetStdHandle(nStdHandle: u32, hHandle: *mut c_void) -> i32;
        fn GetFileType(hFile: *mut c_void) -> u32;
        fn CreateFileW(
            lpFileName: *const u16,
            dwDesiredAccess: u32,
            dwShareMode: u32,
            lpSecurityAttributes: *mut c_void,
            dwCreationDisposition: u32,
            dwFlagsAndAttributes: u32,
            hTemplateFile: *mut c_void,
        ) -> *mut c_void;
    }

    unsafe {
        if !GetConsoleWindow().is_null() {
            return;
        }
        let existing = GetStdHandle(STD_OUTPUT_HANDLE);
        if !existing.is_null() && existing as isize != INVALID_HANDLE_VALUE {
            let kind = GetFileType(existing);
            if kind == FILE_TYPE_DISK || kind == FILE_TYPE_PIPE {
                return;
            }
        }
        let attached = AttachConsole(ATTACH_PARENT_PROCESS) != 0;
        if !attached && AllocConsole() == 0 {
            return;
        }
        let name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
        for slot in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let handle = CreateFileW(
                name.as_ptr(),
                GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if !handle.is_null() && handle as isize != INVALID_HANDLE_VALUE {
                SetStdHandle(slot, handle);
            }
        }
    }
}

/// Cleans Explorer `"%V"` path artifacts (surrounding quotes, trailing `"` from `C:\"`).
fn sanitize_cli_path(raw: &OsStr) -> PathBuf {
    let text = raw.to_string_lossy();
    let trimmed = text.trim();
    let unquoted = trimmed.trim_matches('"').trim();
    let bytes = unquoted.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return PathBuf::from(format!("{}\\", unquoted));
    }
    PathBuf::from(unquoted)
}

/// Drop the `\\?\` verbatim prefix `fs::canonicalize` adds on Windows.
fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let text = path.as_os_str().to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest.to_string());
    }
    path.to_path_buf()
}

/// Join `raw` with `current_dir` when it is relative, then canonicalize.
/// A file becomes its parent. Missing paths yield `None` (caller keeps the default).
fn resolve_launch_dir(raw: &Path, current_dir: &Path) -> Option<PathBuf> {
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        current_dir.join(raw)
    };
    if !joined.exists() {
        return None;
    }
    let dir = if joined.is_file() {
        joined.parent()?.to_path_buf()
    } else if joined.is_dir() {
        joined
    } else {
        return None;
    };
    let canon = std::fs::canonicalize(&dir).unwrap_or(dir);
    let stripped = strip_verbatim_prefix(&canon);
    stripped.is_dir().then_some(stripped)
}

fn launch_dir_from_cli(raw: Option<&Path>) -> Option<PathBuf> {
    let raw = raw?;
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(e) => {
            log::warn!("current directory unavailable ({e}); ignoring launch path");
            return None;
        }
    };
    match resolve_launch_dir(raw, &cwd) {
        Some(dir) => {
            log::info!("launch directory {}", dir.display());
            Some(dir)
        }
        None => {
            log::warn!(
                "launch path {} is not a usable directory; starting as usual",
                raw.display()
            );
            None
        }
    }
}

fn parse_wh(s: &str) -> Option<[f32; 2]> {
    let (w, h) = s.split_once('x').or_else(|| s.split_once('X'))?;
    let w: f32 = w.trim().parse().ok()?;
    let h: f32 = h.trim().parse().ok()?;
    if w >= 320.0 && h >= 240.0 {
        Some([w, h])
    } else {
        None
    }
}

/// Shell icons are shown at 256 px or smaller. The file is 1024² RGBA (~4 MB).
fn window_icon() -> anyhow::Result<std::sync::Arc<egui::IconData>> {
    let image = image::load_from_memory_with_format(
        include_bytes!("../assets/ankar-icon.png"),
        image::ImageFormat::Png,
    )
    .context("decode embedded window icon")?
    .into_rgba8();
    let image = image::imageops::resize(&image, 256, 256, image::imageops::FilterType::Lanczos3);
    let (width, height) = image.dimensions();
    Ok(std::sync::Arc::new(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    }))
}

fn finish_path(result: Result<(), String>) -> ! {
    if let Err(err) = result {
        eprintln!("ankar: {err}");
        std::process::exit(1);
    }
    std::process::exit(0);
}

fn main() -> anyhow::Result<()> {
    notify::register_app_id();
    let cli = parse_cli(std::env::args_os().skip(1));
    let (window_override, raw_dir, shot, demo_tabs) = match cli {
        Cli::Version => print_and_exit(&version_text()),
        Cli::Help => print_and_exit(&help_text()),
        Cli::PathAdd(dir) => finish_path(winpath::add_user_path(&dir)),
        Cli::PathRemove(dir) => finish_path(winpath::remove_user_path(&dir)),
        Cli::Fail(msg) => {
            eprintln!("ankar: {msg}");
            std::process::exit(1);
        }
        Cli::Run {
            window_size,
            dir,
            demo_tabs,
        } => (window_size, dir, None, demo_tabs),
        Cli::Screenshot {
            out,
            page,
            size,
            sidebar,
            lang,
            open_menu,
            demo_tabs,
            sidebar_files,
            scroll_y,
            sidebar_projects_expanded,
            shot_hover_project_row,
        } => (
            Some(size),
            None,
            Some(app::ScreenshotJob {
                path: out,
                page,
                sidebar,
                lang,
                open_menu,
                demo_tabs,
                sidebar_files,
                scroll_y,
                sidebar_projects_expanded,
                shot_hover_project_row,
            }),
            0,
        ),
    };

    std::thread::spawn(terminal::clipboard_image::cleanup);
    if let Err(err) = config::migrate_legacy_dir() {
        eprintln!("legacy config migration failed: {err}");
    }
    let filter = logging::filter(std::env::var("RUST_LOG").ok(), config::Config::log_level_on_disk());
    match config::Config::config_dir().and_then(|dir| logging::init(&dir, &filter)) {
        Ok(path) => {
            eprintln!("ankar log: {}", path.display());
            log::info!("log file {} (filter {filter})", path.display());
        }
        Err(err) => {
            env_logger::Builder::new().parse_filters(&filter).init();
            log::warn!("no log file ({err}); logging to stderr only");
        }
    }
    update::cleanup_stale_downloads();
    procs::arm_child_job();
    if let Ok(path) = config::Config::config_path() {
        log::info!("config {}", path.display());
    }
    #[cfg(debug_assertions)]
    procs::memlog("process start");

    let window_size = match window_override {
        Some(size) => {
            log::info!("window size override: {}x{} logical px", size[0], size[1]);
            size
        }
        None => persist::DEFAULT_WINDOW_POINTS,
    };
    let launch_dir = launch_dir_from_cli(raw_dir.as_deref());

    let version = env!("CARGO_PKG_VERSION");
    let exe = std::env::current_exe().ok();
    match &exe {
        Some(exe) => log::info!("Ankar {version} ({BUILD_MARK}) launching from {}", exe.display()),
        None => log::info!("Ankar {version} ({BUILD_MARK}) launching"),
    }
    let exe_dir = exe.as_deref().and_then(std::path::Path::parent);
    match logging::conpty_dll(exe_dir, std::env::var_os("PATH").as_deref()) {
        Some(dll) => log::info!("ConPTY: {} (OpenConsole.exe expected in x64\\ beside it)", dll.display()),
        None => log::info!("ConPTY: inbox Windows API; no conpty.dll beside ankar.exe or on PATH"),
    }

    let title = format!("Ankar ({BUILD_MARK})");
    #[cfg(debug_assertions)]
    procs::memlog("before icon");
    let window_icon = window_icon()?;
    #[cfg(debug_assertions)]
    procs::memlog("before window");
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(window_size)
            .with_min_inner_size([640.0, 400.0])
            // Chromeless: the app draws its own caption bar (see `draw_tab_bar`).
            .with_decorations(false)
            .with_transparent(false)
            .with_icon(window_icon)
            .with_title(title.clone()),
        // Native monitor DPI (e.g. 1.5 at 150%). Do not set_pixels_per_point.
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    let run = eframe::run_native(
        &title,
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(app::AnkarApp::new(
                cc,
                launch_dir,
                window_override.is_none() && shot.is_none(),
                shot,
                demo_tabs,
            )?))
        }),
    );
    terminal::join_conpty_teardown_workers();
    run.map_err(|e| anyhow::anyhow!("eframe failed: {e}"))
        .context("failed to start Ankar")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_help_flags_exit_before_a_path() {
        assert_eq!(parse_cli(["--version"]), Cli::Version);
        assert_eq!(parse_cli(["-V"]), Cli::Version);
        assert_eq!(parse_cli(["--help"]), Cli::Help);
        assert_eq!(parse_cli(["-h", r"C:\work"]), Cli::Help);
        assert_eq!(version_text(), format!("Ankar {}", env!("CARGO_PKG_VERSION")));
        let help = help_text();
        assert!(help.contains("ankar [PATH]"), "{help}");
        assert!(help.contains("--version"), "{help}");
        assert!(help.contains("--help"), "{help}");
    }

    #[test]
    fn screenshot_flags_parse_and_a_normal_launch_ignores_them() {
        match parse_cli([
            "--screenshot",
            "docs/harness/shots/home.png",
            "--page",
            "settings/keyboard",
            "--size",
            "1280x720",
            "--sidebar",
            "off",
        ]) {
            Cli::Screenshot {
                out,
                page,
                size,
                sidebar,
                lang,
                open_menu,
                demo_tabs,
                sidebar_files,
                scroll_y,
                ..
            } => {
                assert_eq!(out, PathBuf::from("docs/harness/shots/home.png"));
                assert_eq!(page, "settings/keyboard");
                assert_eq!(size, [1280.0, 720.0]);
                assert!(!sidebar);
                assert!(lang.is_none());
                assert!(open_menu.is_none());
                assert_eq!(demo_tabs, 1);
                assert!(!sidebar_files);
                assert_eq!(scroll_y, 0.0);
            }
            other => panic!("unexpected {other:?}"),
        }
        match parse_cli([
            "--screenshot",
            "out.png",
            "--page",
            "home",
            "--lang",
            "es",
            "--open-menu",
            "language",
            "--demo-tabs",
            "3",
            "--scroll",
            "200",
        ]) {
            Cli::Screenshot {
                page,
                sidebar,
                size,
                lang,
                open_menu,
                demo_tabs,
                scroll_y,
                ..
            } => {
                assert_eq!(page, "home");
                assert!(sidebar);
                assert_eq!(size, [1280.0, 720.0]);
                assert_eq!(lang, Some(i18n::Language::Es));
                assert_eq!(open_menu, Some(app::ShotOpenMenu::Language));
                assert_eq!(demo_tabs, 3);
                assert_eq!(scroll_y, 200.0);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(
            parse_cli(["--screenshot", "out.png", "--page", "nope"]),
            Cli::Fail(_)
        ));
        assert!(matches!(
            parse_cli(["--screenshot", "out.png"]),
            Cli::Fail(_)
        ));
        assert!(matches!(
            parse_cli(["--screenshot", "out.png", "--page", "terminal", "--open-menu", "term-search"]),
            Cli::Screenshot {
                open_menu: Some(app::ShotOpenMenu::TermSearch),
                ..
            }
        ));
        assert!(matches!(
            parse_cli(["--screenshot", "out.png", "--page", "terminal", "--open-menu", "viewer"]),
            Cli::Screenshot {
                open_menu: Some(app::ShotOpenMenu::Viewer),
                ..
            }
        ));
        assert!(matches!(
            parse_cli(["--screenshot", "out.png", "--page", "terminal", "--open-menu", "update"]),
            Cli::Screenshot {
                open_menu: Some(app::ShotOpenMenu::Update),
                ..
            }
        ));
        assert!(matches!(
            parse_cli(["--screenshot", "out.png", "--page", "terminal", "--open-menu", "history"]),
            Cli::Screenshot {
                open_menu: Some(app::ShotOpenMenu::History),
                ..
            }
        ));
        assert!(matches!(
            parse_cli(["--screenshot", "out.png", "--page", "terminal", "--open-menu", "usage"]),
            Cli::Screenshot {
                open_menu: Some(app::ShotOpenMenu::Usage),
                ..
            }
        ));
        assert!(matches!(
            parse_cli(["--screenshot", "out.png", "--page", "terminal", "--open-menu", "palette"]),
            Cli::Screenshot {
                open_menu: Some(app::ShotOpenMenu::Palette),
                ..
            }
        ));
        assert_eq!(
            parse_cli([r"C:\work"]),
            Cli::Run {
                window_size: None,
                dir: Some(PathBuf::from(r"C:\work")),
                demo_tabs: 0,
            }
        );
        assert_eq!(
            parse_cli(["--demo-tabs", "3", "--window-size", "1280x800"]),
            Cli::Run {
                window_size: Some([1280.0, 800.0]),
                dir: None,
                demo_tabs: 3,
            }
        );
    }

    #[test]
    fn a_positional_directory_is_kept_and_window_size_still_parses() {
        match parse_cli(["--window-size", "800x600", r"C:\work"]) {
            Cli::Run {
                window_size: Some(size),
                dir: Some(dir),
                demo_tabs,
            } => {
                assert_eq!(demo_tabs, 0);
                assert_eq!(size, [800.0, 600.0]);
                assert_eq!(dir, PathBuf::from(r"C:\work"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn verbatim_prefix_is_stripped_including_unc() {
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\C:\foo\bar")),
            PathBuf::from(r"C:\foo\bar")
        );
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share\dir")),
            PathBuf::from(r"\\server\share\dir")
        );
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"C:\plain")),
            PathBuf::from(r"C:\plain")
        );
    }

    #[test]
    fn resolve_uses_the_directory_or_a_files_parent_without_a_verbatim_prefix() {
        let root = std::env::temp_dir().join(format!("ankar-cli-{}", std::process::id()));
        let sub = root.join("sub");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("note.txt");
        std::fs::write(&file, b"x").unwrap();

        let resolved = resolve_launch_dir(Path::new("sub"), &root).unwrap();
        let expect = strip_verbatim_prefix(&std::fs::canonicalize(&sub).unwrap());
        assert_eq!(resolved, expect);
        assert!(
            !resolved.to_string_lossy().starts_with(r"\\?\"),
            "{resolved:?}"
        );

        let from_file = resolve_launch_dir(&file, &root).unwrap();
        assert_eq!(from_file, expect);

        let relative_file = resolve_launch_dir(Path::new(r"sub\note.txt"), &root).unwrap();
        assert_eq!(relative_file, expect);

        assert!(resolve_launch_dir(Path::new("missing-ankar-dir"), &root).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sanitize_cli_path_handles_spaces_quotes_and_explorer_drive_root() {
        assert_eq!(sanitize_cli_path(OsStr::new(r"C:\Program Files\My App")), PathBuf::from(r"C:\Program Files\My App"));
        assert_eq!(sanitize_cli_path(OsStr::new(r#""C:\My Folder""#)), PathBuf::from(r"C:\My Folder"));
        assert_eq!(sanitize_cli_path(OsStr::new(r#"C:\""#)), PathBuf::from(r"C:\"));
        assert_eq!(sanitize_cli_path(OsStr::new(r#"C:""#)), PathBuf::from(r"C:\"));
        assert_eq!(sanitize_cli_path(OsStr::new(r"C:\")), PathBuf::from(r"C:\"));
        assert_eq!(sanitize_cli_path(OsStr::new(r#"C:\My Folder""#)), PathBuf::from(r"C:\My Folder"));
        assert_eq!(sanitize_cli_path(OsStr::new(r"C:\My Folder\")), PathBuf::from(r"C:\My Folder\"));
        assert_eq!(
            parse_cli(["--", r"-leading-dash-dir"]),
            Cli::Run {
                window_size: None,
                dir: Some(PathBuf::from("-leading-dash-dir")),
                demo_tabs: 0,
            }
        );
    }

    #[test]
    fn positional_png_is_treated_as_launch_path_not_screenshot() {
        assert_eq!(
            parse_cli([r"C:\Users\Matias\image.png"]),
            Cli::Run {
                window_size: None,
                dir: Some(PathBuf::from(r"C:\Users\Matias\image.png")),
                demo_tabs: 0,
            }
        );
        assert_eq!(
            parse_cli(["image.png", "--page", "home"]),
            Cli::Fail("--screenshot needs a path")
        );
        assert!(matches!(
            parse_cli(["--screenshot", "out.png", "--page", "home"]),
            Cli::Screenshot { .. }
        ));

        let root = std::env::temp_dir().join(format!("ankar-png-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let png = root.join("sample.png");
        std::fs::write(&png, b"").unwrap();
        let resolved = resolve_launch_dir(&png, &root).unwrap();
        let expect = strip_verbatim_prefix(&std::fs::canonicalize(&root).unwrap());
        assert_eq!(resolved, expect);
        let _ = std::fs::remove_dir_all(&root);
    }
}
