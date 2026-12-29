use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "ankar";
#[cfg(not(debug_assertions))]
const LEGACY_APP_NAME: &str = "nacar";

/// Folder under `%APPDATA%` for config, sessions, logs, and update state.
pub fn app_data_folder_name_for_cfg(debug_build: bool) -> &'static str {
    if debug_build {
        "Ankar-dev"
    } else {
        APP_NAME
    }
}

pub fn app_data_folder_name() -> &'static str {
    app_data_folder_name_for_cfg(cfg!(debug_assertions))
}

/// `portable.txt` beside the exe keeps all state in `data\` next to it.
pub fn portable_data_dir_for(exe: &std::path::Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    dir.join("portable.txt").is_file().then(|| dir.join("data"))
}

pub fn portable_data_dir() -> Option<&'static PathBuf> {
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| portable_data_dir_for(&std::env::current_exe().ok()?)).as_ref()
}

/// Portable copies never auto-check or self-install; the installer would go elsewhere.
pub fn is_portable() -> bool {
    portable_data_dir().is_some()
}

/// Copies config.toml and sessions.json from %APPDATA%\nacar to %APPDATA%\ankar
/// the first time. Never overwrites files that already exist in the new folder
/// and never deletes the old folder.
pub fn migrate_legacy_dir() -> anyhow::Result<()> {
    #[cfg(not(debug_assertions))]
    {
        if is_portable() {
            return Ok(());
        }
        let Some(base) = dirs::config_dir() else {
            return Ok(());
        };
        let old = base.join(LEGACY_APP_NAME);
        let new = base.join(APP_NAME);
        if !old.is_dir() {
            return Ok(());
        }
        fs::create_dir_all(&new)?;
        for name in ["config.toml", "sessions.json"] {
            let src = old.join(name);
            let dst = new.join(name);
            if src.is_file() && !dst.exists() {
                fs::copy(&src, &dst)?; // binary copy: keeps UTF-8 as-is
                log::info!("migrated {} -> {}", src.display(), dst.display());
            }
        }
    }
    Ok(())
}

fn default_scrollback_lines() -> usize {
    2_000
}

fn default_font_size() -> f32 {
    crate::ui_theme::DEFAULT_TERM_FONT
}

fn default_language() -> Language {
    Language::system()
}

fn default_accent() -> String {
    "#EDEDED".into()
}

fn default_sidebar_width() -> f32 {
    300.0
}

fn default_default_sidebar_width() -> f32 {
    300.0
}

fn default_line_height() -> f32 {
    1.2
}

fn default_terminal_padding() -> f32 {
    12.0
}

fn default_window_opacity() -> f32 {
    100.0
}

fn default_terminal_font() -> String {
    "Hack".into()
}

/// Block / bar / underline when the program does not choose a shape (DECSCUSR).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorShapePref {
    #[default]
    Block,
    Bar,
    Underline,
}

impl CursorShapePref {
    pub fn segmented_index(self) -> usize {
        match self {
            Self::Block => 0,
            Self::Bar => 1,
            Self::Underline => 2,
        }
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Bar,
            2 => Self::Underline,
            _ => Self::Block,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiAnimations {
    #[default]
    On,
    Reduced,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowBackdrop {
    #[default]
    None,
    Mica,
    Acrylic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupDirectory {
    #[default]
    LastUsed,
    Home,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewTabDirectory {
    #[default]
    SameAsCurrent,
    Home,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewTabPlacement {
    #[default]
    AfterCurrent,
    AtEnd,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SidebarDefaultView {
    #[default]
    Sessions,
    Files,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoArchiveIdle {
    #[default]
    Never,
    Day1,
    Day7,
    Day30,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BellMode {
    #[default]
    Off,
    Visual,
    Sound,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RightClickMode {
    #[default]
    ContextMenu,
    Paste,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenFilesIn {
    #[default]
    AnkarViewer,
    DefaultApp,
    CustomEditor,
}

fn default_word_separators() -> String {
    ",.│`|:;\"' ()[]{}<>".into()
}

fn default_syntax_theme() -> String {
    "base16-ocean.dark".into()
}

fn default_scroll_speed() -> u8 {
    3
}

fn default_toast_duration() -> u8 {
    5
}

fn default_long_job_threshold() -> u64 {
    30
}

fn default_true() -> bool {
    true
}

fn default_false() -> bool {
    false
}

fn default_icon_bot() -> String {
    "bot".into()
}

fn default_icon_color() -> String {
    "#838383".into()
}

fn default_logo_key() -> String {
    String::new()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub default_shell: String,
    pub waiting_timeout_secs: u64,
    /// Windows toast when an agent finishes a long job while Ankar is in the background.
    #[serde(default)]
    pub notifications: bool,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    /// `en` or `es`. Missing key: Windows locale when it is Spanish, otherwise English.
    #[serde(default = "default_language")]
    pub language: Language,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_terminal_font")]
    pub terminal_font: String,
    /// Row spacing multiplier on the terminal line box (1.0–2.0).
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    #[serde(default)]
    pub cursor_shape: CursorShapePref,
    #[serde(default = "default_terminal_padding")]
    pub terminal_padding: f32,
    /// Width the sidebar opens with (220–420 logical px).
    #[serde(default = "default_default_sidebar_width")]
    pub default_sidebar_width: f32,
    #[serde(default = "default_false")]
    pub focus_pane_on_hover: bool,
    #[serde(default)]
    pub ui_animations: UiAnimations,
    /// Layered-window opacity percent. Applied in a later settings step.
    #[serde(default = "default_window_opacity")]
    pub window_opacity: f32,
    #[serde(default)]
    pub window_backdrop: WindowBackdrop,
    pub pinned_projects: Vec<String>,
    pub pinned_sessions: Vec<String>,
    pub launchers: Vec<Launcher>,
    /// Scrollback lines kept per terminal. Hard-capped at 50_000 in the session.
    #[serde(default = "default_scrollback_lines")]
    pub scrollback_lines: usize,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    /// Dim unfocused split panes with a translucent overlay.
    #[serde(default = "default_true")]
    pub dim_inactive_panes: bool,
    /// Blink the terminal cursor while the window and pane are focused (steady after 10 s idle).
    #[serde(default = "default_true")]
    pub cursor_blink: bool,
    /// Ask before a paste that contains a newline (opt-in). "Don't ask again" sets this false.
    #[serde(default)]
    pub confirm_multiline_paste: bool,
    /// OSC 52 may write the clipboard (capped). Reads from the program are always refused.
    #[serde(default = "default_true")]
    pub osc52_write: bool,
    /// Inject opt-in OSC 133 shell integration hooks for interactive PowerShell tabs.
    #[serde(default = "default_true")]
    pub shell_integration: bool,
    /// HTTPS GET of the GitHub releases API at startup, at most once a day.
    #[serde(default = "default_true")]
    pub check_updates: bool,
    /// Collapsed project group keys in the sidebar.
    #[serde(default)]
    pub collapsed_groups: Vec<String>,
    /// Filter for `ankar-log.txt` (same syntax as `RUST_LOG`, which overrides it).
    pub log_level: String,
    /// One-time migrations already applied. Missing in old files, so it reads as 0.
    #[serde(default)]
    pub config_version: u32,
    #[serde(default)]
    pub startup_directory: StartupDirectory,
    #[serde(default)]
    pub startup_custom_path: String,
    #[serde(default)]
    pub new_tab_directory: NewTabDirectory,
    #[serde(default)]
    pub new_tab_custom_path: String,
    #[serde(default = "default_scroll_speed")]
    pub scroll_speed: u8,
    #[serde(default)]
    pub copy_on_select: bool,
    #[serde(default)]
    pub right_click: RightClickMode,
    #[serde(default = "default_true")]
    pub mouse_reporting: bool,
    #[serde(default = "default_true")]
    pub alternate_scroll: bool,
    #[serde(default = "default_word_separators")]
    pub word_separators: String,
    #[serde(default)]
    pub bell: BellMode,
    #[serde(default = "default_true")]
    pub confirm_close_running: bool,
    #[serde(default = "default_true")]
    pub warn_quit_running: bool,
    #[serde(default = "default_true")]
    pub restore_sessions_on_start: bool,
    #[serde(default)]
    pub new_tab_placement: NewTabPlacement,
    #[serde(default)]
    pub sidebar_default_view: SidebarDefaultView,
    #[serde(default = "default_true")]
    pub group_sessions_by_project: bool,
    /// Deprecated/ignored: kept only so older config.toml files still parse cleanly.
    #[allow(dead_code)]
    #[serde(default, skip_serializing)]
    pub show_pinned_section: bool,
    #[serde(default = "default_true")]
    pub show_launchers: bool,
    #[serde(default = "default_true")]
    pub show_status_glyphs: bool,
    /// Deprecated/ignored: kept only so older config.toml files still parse cleanly.
    #[allow(dead_code)]
    #[serde(default, skip_serializing)]
    pub auto_archive_idle: AutoArchiveIdle,
    #[serde(default = "default_true")]
    pub show_home_tab: bool,
    #[serde(default = "default_true")]
    pub in_app_toasts: bool,
    #[serde(default = "default_toast_duration")]
    pub toast_duration_secs: u8,
    #[serde(default = "default_true")]
    pub notify_only_unfocused: bool,
    #[serde(default = "default_true")]
    pub notify_agent_waiting: bool,
    #[serde(default = "default_true")]
    pub notify_long_job_finished: bool,
    #[serde(default = "default_long_job_threshold")]
    pub long_job_threshold_secs: u64,
    #[serde(default)]
    pub open_files_in: OpenFilesIn,
    #[serde(default = "default_syntax_theme")]
    pub syntax_theme: String,
    #[serde(default = "default_true")]
    pub show_hidden_files: bool,
    #[serde(default = "default_true")]
    pub show_line_numbers: bool,
    #[serde(default)]
    pub word_wrap: bool,
    /// 0 = same as terminal font size.
    #[serde(default)]
    pub viewer_font_size: f32,
    #[serde(default)]
    pub files_custom_editor: String,
    /// Action id → chord strings. Missing id keeps the built-in default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shortcuts: BTreeMap<String, Vec<String>>,
    /// Ctrl+Tab / Ctrl+Shift+Tab. Default walks the tab strip.
    #[serde(default, skip_serializing_if = "ctrl_tab_is_default")]
    pub ctrl_tab_behavior: CtrlTabBehavior,
}

fn ctrl_tab_is_default(v: &CtrlTabBehavior) -> bool {
    *v == CtrlTabBehavior::NextPrevious
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CtrlTabBehavior {
    #[default]
    NextPrevious,
    MostRecent,
}

/// 1: the 13 px font default of earlier builds becomes 12 px.
/// 2: appearance fields (default sidebar width, accents default white for new installs).
/// 3: the default Antigravity launcher runs `agy` instead of `antigravity`.
const CONFIG_VERSION: u32 = 3;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Launcher {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    /// Lucide icon name (fallback when no logo file).
    #[serde(default = "default_icon_bot")]
    pub icon: String,
    /// Hex color for the Lucide fallback.
    #[serde(default = "default_icon_color")]
    pub color: String,
    /// Key under `assets/logos/` (e.g. `opencode`, `openai`). Empty → derive from name.
    #[serde(default = "default_logo_key")]
    pub logo: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            default_shell: "powershell".into(),
            waiting_timeout_secs: 30,
            notifications: false,
            font_size: default_font_size(),
            language: default_language(),
            accent: default_accent(),
            terminal_font: default_terminal_font(),
            line_height: default_line_height(),
            cursor_shape: CursorShapePref::default(),
            terminal_padding: default_terminal_padding(),
            default_sidebar_width: default_default_sidebar_width(),
            focus_pane_on_hover: false,
            ui_animations: UiAnimations::default(),
            window_opacity: default_window_opacity(),
            window_backdrop: WindowBackdrop::default(),
            pinned_projects: Vec::new(),
            pinned_sessions: Vec::new(),
            launchers: default_launchers(),
            scrollback_lines: default_scrollback_lines(),
            sidebar_width: default_sidebar_width(),
            dim_inactive_panes: true,
            cursor_blink: true,
            confirm_multiline_paste: false,
            osc52_write: true,
            shell_integration: true,
            check_updates: true,
            collapsed_groups: Vec::new(),
            log_level: "info".into(),
            config_version: CONFIG_VERSION,
            startup_directory: StartupDirectory::LastUsed,
            startup_custom_path: String::new(),
            new_tab_directory: NewTabDirectory::SameAsCurrent,
            new_tab_custom_path: String::new(),
            scroll_speed: default_scroll_speed(),
            copy_on_select: false,
            right_click: RightClickMode::ContextMenu,
            mouse_reporting: true,
            alternate_scroll: true,
            word_separators: default_word_separators(),
            bell: BellMode::Off,
            confirm_close_running: true,
            warn_quit_running: true,
            restore_sessions_on_start: true,
            new_tab_placement: NewTabPlacement::AfterCurrent,
            sidebar_default_view: SidebarDefaultView::Sessions,
            group_sessions_by_project: true,
            show_pinned_section: true,
            show_launchers: true,
            show_status_glyphs: true,
            auto_archive_idle: AutoArchiveIdle::Never,
            show_home_tab: true,
            in_app_toasts: true,
            toast_duration_secs: default_toast_duration(),
            notify_only_unfocused: true,
            notify_agent_waiting: true,
            notify_long_job_finished: true,
            long_job_threshold_secs: default_long_job_threshold(),
            open_files_in: OpenFilesIn::AnkarViewer,
            syntax_theme: default_syntax_theme(),
            show_hidden_files: true,
            show_line_numbers: true,
            word_wrap: false,
            viewer_font_size: 0.0,
            files_custom_editor: String::new(),
            shortcuts: BTreeMap::new(),
            ctrl_tab_behavior: CtrlTabBehavior::NextPrevious,
        }
    }
}

impl Default for Launcher {
    fn default() -> Self {
        Self {
            name: String::new(),
            command: String::new(),
            args: Vec::new(),
            icon: default_icon_bot(),
            color: default_icon_color(),
            logo: String::new(),
            enabled: true,
        }
    }
}

fn default_launchers() -> Vec<Launcher> {
    vec![
        Launcher {
            name: "opencode".into(),
            command: "opencode".into(),
            args: vec![],
            icon: "sparkles".into(),
            color: "#D97757".into(),
            logo: "opencode".into(),
            enabled: true,
        },
        Launcher {
            name: "cursor-agent".into(),
            command: "cursor-agent".into(),
            args: vec![],
            icon: "bot".into(),
            color: "#5AA0F2".into(),
            logo: "cursor".into(),
            enabled: true,
        },
        Launcher {
            name: "claude".into(),
            command: "claude".into(),
            args: vec![],
            icon: "sparkles".into(),
            color: "#D97757".into(),
            logo: "claude".into(),
            enabled: true,
        },
        Launcher {
            name: "codex".into(),
            command: "codex".into(),
            args: vec![],
            icon: "bot".into(),
            color: "#10A37F".into(),
            logo: "openai".into(),
            enabled: true,
        },
        Launcher {
            name: "grok".into(),
            command: "grok".into(),
            args: vec![],
            icon: "bot".into(),
            color: "#F0F0F0".into(),
            logo: "grok".into(),
            enabled: true,
        },
        Launcher {
            name: "antigravity".into(),
            command: "agy".into(),
            args: vec![],
            icon: "bot".into(),
            color: "#5AA0F2".into(),
            logo: "antigravity".into(),
            enabled: true,
        },
        Launcher {
            name: "copilot".into(),
            command: "gh".into(),
            args: vec!["copilot".into()],
            icon: "bot".into(),
            color: "#F0F0F0".into(),
            logo: "copilot".into(),
            enabled: true,
        },
        Launcher {
            name: "junie".into(),
            command: "junie".into(),
            args: vec![],
            icon: "bot".into(),
            color: "#F0F0F0".into(),
            logo: "junie".into(),
            enabled: true,
        },
    ]
}

impl Launcher {
    pub fn logo_key(&self) -> &str {
        if self.logo.is_empty() {
            self.name.as_str()
        } else {
            self.logo.as_str()
        }
    }
}

#[derive(Clone, Debug)]
pub struct TermSpawnOpts {
    pub scrollback_lines: usize,
    pub cursor_shape: CursorShapePref,
    pub cursor_blink: bool,
    pub accent: String,
    pub shell_integration: bool,
}

impl From<&Config> for TermSpawnOpts {
    fn from(c: &Config) -> Self {
        Self {
            scrollback_lines: c.scrollback_lines,
            cursor_shape: c.cursor_shape,
            cursor_blink: c.cursor_blink,
            accent: c.accent.clone(),
            shell_integration: c.shell_integration,
        }
    }
}

impl Config {
    /// Sidebar width in logical px.
    pub fn clamp_sidebar_width(width: f32) -> f32 {
        width.clamp(220.0, 420.0)
    }

    pub fn clamp_line_height(h: f32) -> f32 {
        h.clamp(1.0, 2.0)
    }

    pub fn clamp_terminal_padding(px: f32) -> f32 {
        px.clamp(0.0, 24.0)
    }

    pub fn clamp_window_opacity(pct: f32) -> f32 {
        pct.clamp(70.0, 100.0)
    }

    pub fn sanitize_accent(&mut self) {
        self.accent = crate::term_fonts::normalize_accent(&self.accent).to_string();
    }

    pub fn config_dir() -> anyhow::Result<PathBuf> {
        // Known-folder roaming ignores the APPDATA env var, so a RAM run sets this.
        if let Some(dir) = std::env::var_os("ANKAR_CONFIG_DIR") {
            if !dir.is_empty() {
                return Ok(PathBuf::from(dir));
            }
        }
        if let Some(dir) = portable_data_dir() {
            return Ok(dir.clone());
        }
        let base = dirs::config_dir().ok_or_else(|| anyhow::anyhow!("no config dir"))?;
        Ok(base.join(app_data_folder_name()))
    }

    pub fn config_path() -> anyhow::Result<PathBuf> {
        Ok(Self::config_dir()?.join("config.toml"))
    }

    /// `log_level` from config.toml, read before the logger exists (so nothing here may log).
    pub fn log_level_on_disk() -> Option<String> {
        let text = fs::read_to_string(Self::config_path().ok()?).ok()?;
        toml::from_str::<Config>(&text).ok().map(|c| c.log_level)
    }

    pub fn sessions_path() -> anyhow::Result<PathBuf> {
        Ok(Self::config_dir()?.join("sessions.json"))
    }

    /// First non-empty line of a parse error, capped so a toast can show it.
    pub fn parse_error_line(err: &str) -> String {
        let line = err
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or(err);
        let mut out: String = line.chars().take(180).collect();
        if line.chars().count() > 180 {
            out.push('…');
        }
        out
    }

    /// Returns `(config, parse_error)`. `Some` means the file was left untouched and
    /// defaults are in use — callers must not overwrite it on exit.
    pub fn load_or_create() -> anyhow::Result<(Self, Option<String>)> {
        Self::load_or_create_at(&Self::config_path()?)
    }

    fn load_or_create_at(path: &Path) -> anyhow::Result<(Self, Option<String>)> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        if path.exists() {
            let text = fs::read_to_string(path)?;
            match toml::from_str::<Config>(&text) {
                Ok(mut cfg) => {
                    cfg.sidebar_width = Self::clamp_sidebar_width(cfg.sidebar_width);
                    cfg.default_sidebar_width =
                        Self::clamp_sidebar_width(cfg.default_sidebar_width.max(0.0));
                    cfg.line_height = Self::clamp_line_height(cfg.line_height);
                    cfg.terminal_padding = Self::clamp_terminal_padding(cfg.terminal_padding);
                    cfg.window_opacity = Self::clamp_window_opacity(cfg.window_opacity);
                    cfg.sanitize_accent();
                    cfg.merge_default_launchers();
                    if cfg.migrate() {
                        log::info!("config migrated to version {CONFIG_VERSION} (font_size {})", cfg.font_size);
                        if let Err(e) = cfg.save_to(path) {
                            log::warn!("could not save migrated config: {e}");
                        }
                    }
                    Ok((cfg, None))
                }
                Err(e) => {
                    log::warn!("config.toml parse failed: {e}");
                    let bad = path.with_extension("toml.bad");
                    if let Err(copy_err) = fs::copy(path, &bad) {
                        log::warn!("could not back up broken config.toml: {copy_err}");
                    } else {
                        log::warn!("broken config copied to {}", bad.display());
                    }
                    Ok((Config::default(), Some(Self::parse_error_line(&e.to_string()))))
                }
            }
        } else {
            let cfg = Config::default();
            cfg.write_default_file(path)?;
            Ok((cfg, None))
        }
    }

    /// Applies each migration once; true when something changed and should be saved.
    fn migrate(&mut self) -> bool {
        if self.config_version >= CONFIG_VERSION {
            return false;
        }
        let from = self.config_version;
        if from < 1 && self.font_size == 13.0 {
            self.font_size = default_font_size();
        }
        if from < 2 && self.default_sidebar_width <= 0.0 {
            self.default_sidebar_width = Self::clamp_sidebar_width(if self.sidebar_width > 0.0 {
                self.sidebar_width
            } else {
                default_default_sidebar_width()
            });
        }
        if from < 3 {
            for l in &mut self.launchers {
                if l.name.eq_ignore_ascii_case("antigravity")
                    && l.command == "antigravity"
                    && l.args.is_empty()
                {
                    l.command = "agy".into();
                }
            }
        }
        self.config_version = CONFIG_VERSION;
        true
    }

    /// Append any built-in launchers the user doesn't already have (by name).
    fn merge_default_launchers(&mut self) {
        for builtin in default_launchers() {
            let exists = self
                .launchers
                .iter()
                .any(|l| l.name.eq_ignore_ascii_case(&builtin.name));
            if !exists {
                self.launchers.push(builtin);
            } else {
                // Fill empty logo keys from builtins.
                if let Some(existing) = self
                    .launchers
                    .iter_mut()
                    .find(|l| l.name.eq_ignore_ascii_case(&builtin.name))
                {
                    if existing.logo.is_empty() && !builtin.logo.is_empty() {
                        existing.logo = builtin.logo;
                    }
                }
            }
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        self.save_to(&Self::config_path()?)
    }

    fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        let text = toml::to_string_pretty(self)?;
        crate::persist::atomic_write(path, &text)
    }

    fn write_default_file(&self, path: &Path) -> anyhow::Result<()> {
        let body = format!(
            r##"# Ankar configuration
# Location: %APPDATA%\ankar\config.toml

# Default shell profile id: powershell | cmd | git-bash | wsl | wsl:<distro>
default_shell = "{default_shell}"

# Seconds without PTY output before a live session is "waiting"
waiting_timeout_secs = {waiting_timeout_secs}

# Windows toasts (default false). When true, you only get one if Ankar is not the focused
# window and an agent (OpenCode) goes from working to idle after working for over 30 seconds.
notifications = {notifications}

# Terminal font size (px, Hack). Row height is the font's own line box. Ctrl+= / Ctrl+- / Ctrl+0 zoom.
font_size = {font_size}

# UI language: en | es. Omitted on older files: Spanish Windows locale, otherwise English.
language = "{language}"

# One-time migrations already applied (do not edit)
config_version = {config_version}

# Scrollback lines per terminal (default 2000; hard cap 50000)
scrollback_lines = {scrollback_lines}

# Sidebar width in logical px (180–420) — drag the edge to resize (shared by Sessions and Files)
sidebar_width = {sidebar_width}

# Dim unfocused split panes
dim_inactive_panes = {dim_inactive_panes}

# Blink the terminal cursor while focused (steady after 10 s without input)
cursor_blink = {cursor_blink}

# Ask before pasting text that contains a newline (opt-in, off by default)
confirm_multiline_paste = {confirm_multiline_paste}

# OSC 52 clipboard write from the program (reads are always refused), capped at 1 MB
osc52_write = {osc52_write}

# Check GitHub for a newer release at most once a day (no telemetry)
check_updates = {check_updates}

# Log filter for %APPDATA%\ankar\ankar-log.txt (RUST_LOG overrides): error | warn | info | debug | ankar=debug
log_level = "{log_level}"

# Pinned project folders (absolute paths)
pinned_projects = []

# Pinned session ids (stable names)
pinned_sessions = []

# Collapsed project group keys in the sidebar
collapsed_groups = []

# Launchers — icon is a Lucide name; color is hex
[[launchers]]
name = "opencode"
command = "opencode"
args = []
icon = "sparkles"
color = "#D97757"

[[launchers]]
name = "cursor-agent"
command = "cursor-agent"
args = []
icon = "bot"
color = "#8A8A8A"
"##,
            default_shell = self.default_shell,
            waiting_timeout_secs = self.waiting_timeout_secs,
            notifications = self.notifications,
            font_size = self.font_size,
            language = self.language.code(),
            scrollback_lines = self.scrollback_lines,
            sidebar_width = self.sidebar_width,
            dim_inactive_panes = self.dim_inactive_panes,
            cursor_blink = self.cursor_blink,
            confirm_multiline_paste = self.confirm_multiline_paste,
            osc52_write = self.osc52_write,
            check_updates = self.check_updates,
            log_level = self.log_level,
            config_version = self.config_version,
        );
        crate::persist::atomic_write(path, &body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_data_folder_name_is_ankar_dev_in_debug_release_uses_production_name() {
        assert_eq!(app_data_folder_name_for_cfg(true), "Ankar-dev");
        assert_eq!(app_data_folder_name_for_cfg(false), APP_NAME);
    }

    #[test]
    fn portable_marker_moves_data_beside_the_exe() {
        let dir = std::env::temp_dir().join(format!("ankar-portable-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("ankar.exe");
        assert_eq!(portable_data_dir_for(&exe), None, "installed copy uses %APPDATA%");
        fs::write(dir.join("portable.txt"), "").unwrap();
        assert_eq!(portable_data_dir_for(&exe), Some(dir.join("data")));
        assert!(!is_portable(), "the test runner has no marker, so updates stay on");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn multiline_paste_confirm_is_off_by_default_and_an_explicit_true_sticks() {
        assert!(!Config::default().confirm_multiline_paste);
        let missing: Config = toml::from_str("font_size = 14.0\n").unwrap();
        assert!(!missing.confirm_multiline_paste);
        let kept: Config = toml::from_str("confirm_multiline_paste = true\n").unwrap();
        assert!(kept.confirm_multiline_paste);
    }

    #[test]
    fn language_round_trip_and_missing_key_uses_system() {
        for (code, lang) in [("en", Language::En), ("es", Language::Es)] {
            let cfg: Config = toml::from_str(&format!("language = \"{code}\"\n")).unwrap();
            assert_eq!(cfg.language, lang);
            let again: Config = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
            assert_eq!(again.language, lang);
        }
        let missing: Config = toml::from_str("font_size = 14.0\n").unwrap();
        assert_eq!(missing.language, Language::system());
    }

    #[test]
    fn stale_titlebar_keys_parse_but_are_not_saved() {
        let cfg: Config = toml::from_str(
            "custom_titlebar = true\npane_status_bar = true\nfont_size = 14.0\n",
        )
        .unwrap();
        assert_eq!(cfg.font_size, 14.0);
        let saved = toml::to_string(&cfg).unwrap();
        assert!(!saved.contains("custom_titlebar"));
        assert!(!saved.contains("pane_status_bar"));
    }

    #[test]
    fn sidebar_width_is_clamped_to_220_420() {
        assert_eq!(Config::clamp_sidebar_width(50.0), 220.0);
        assert_eq!(Config::clamp_sidebar_width(300.0), 300.0);
        assert_eq!(Config::clamp_sidebar_width(900.0), 420.0);
    }

    #[test]
    fn accent_sanitize_rejects_red_and_maps_unknown_to_white() {
        for (input, want) in [
            ("#E5312B", "#EDEDED"),
            ("#EDEDED", "#EDEDED"),
            ("#0F8CEC", "#0F8CEC"),
            ("#ABCDEF", "#EDEDED"),
        ] {
            let mut cfg = Config {
                accent: input.into(),
                ..Config::default()
            };
            cfg.sanitize_accent();
            assert_eq!(cfg.accent, want, "{input}");
        }
    }

    #[test]
    fn an_old_13_px_font_becomes_12_once_and_later_zooms_stick() {
        let mut old: Config = toml::from_str("font_size = 13.0\n").unwrap();
        assert_eq!(old.config_version, 0, "a file without the field is unmigrated");
        assert!(old.migrate());
        assert_eq!(old.font_size, 12.0);
        old.font_size = 13.0; // Matias zooms back up afterwards
        let mut reread: Config = toml::from_str(&toml::to_string(&old).unwrap()).unwrap();
        assert!(!reread.migrate(), "only once");
        assert_eq!(reread.font_size, 13.0);
        let mut custom: Config = toml::from_str("font_size = 15.0\n").unwrap();
        assert!(custom.migrate());
        assert_eq!(custom.font_size, 15.0, "other sizes are the user's choice");
        assert!(!Config::default().migrate(), "new configs start migrated");
    }

    #[test]
    fn atomic_save_round_trip_leaves_no_tmp_or_bak() {
        let dir = std::env::temp_dir().join(format!("ankar-cfg-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let cfg = Config { font_size: 17.5, ..Config::default() };
        cfg.save_to(&path).unwrap();
        let loaded: Config = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded.font_size, 17.5);
        assert!(!path.with_extension("toml.tmp").exists());
        assert!(!path.with_extension("toml.bak").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unparseable_config_is_left_byte_for_byte() {
        let dir = std::env::temp_dir().join(format!("ankar-cfg-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let original = b"this is not toml [[[";
        fs::write(&path, original).unwrap();
        let (_cfg, failed) = Config::load_or_create_at(&path).unwrap();
        let line = failed.expect("parse error");
        assert!(line.contains("line"), "{line}");
        assert_eq!(fs::read(&path).unwrap(), original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn junie_is_added_to_an_existing_config_and_has_a_logo() {
        let mut old = Config { launchers: Vec::new(), ..Config::default() };
        old.merge_default_launchers();
        let junie = old.launchers.iter().find(|l| l.name == "junie").expect("junie launcher");
        assert_eq!(junie.command, "junie");
        assert_eq!(junie.logo_key(), "junie");
        assert!(crate::logos::embedded_logo(junie.logo_key()).is_some());
    }

    #[test]
    fn antigravity_launcher_moves_to_agy_once_and_keeps_custom_commands() {
        let launcher = |name: &str, command: &str, args: &[&str]| Launcher {
            name: name.into(),
            command: command.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            enabled: false,
            ..Config::default().launchers[0].clone()
        };
        let mut old = Config {
            config_version: 2,
            launchers: vec![
                launcher("Antigravity", "antigravity", &[]),
                launcher("antigravity", "antigravity", &["--fast"]),
                launcher("antigravity", "my-agy.cmd", &[]),
            ],
            ..Config::default()
        };
        assert!(old.migrate());
        let cmds: Vec<_> = old.launchers.iter().map(|l| l.command.as_str()).collect();
        assert_eq!(cmds, ["agy", "antigravity", "my-agy.cmd"]);
        assert!(!old.launchers[0].enabled, "enabled is the user's choice");
        old.launchers[0].command = "antigravity".into();
        assert!(!old.migrate(), "only once");
        assert_eq!(old.launchers[0].command, "antigravity");
    }

    #[test]
    fn terminal_settings_round_trip_and_default_when_missing() {
        let missing: Config = toml::from_str("").unwrap();
        assert!(!missing.copy_on_select);
        assert_eq!(missing.right_click, RightClickMode::ContextMenu);
        assert_eq!(missing.word_separators, default_word_separators());

        let custom = Config {
            copy_on_select: true,
            right_click: RightClickMode::Paste,
            word_separators: "-/ ".into(),
            ..Config::default()
        };
        let encoded = toml::to_string(&custom).unwrap();
        let decoded: Config = toml::from_str(&encoded).unwrap();
        assert!(decoded.copy_on_select);
        assert_eq!(decoded.right_click, RightClickMode::Paste);
        assert_eq!(decoded.word_separators, "-/ ");
    }

    #[test]
    fn old_auto_archive_idle_loads_and_custom_new_tab_path_round_trips() {
        let old: Config = toml::from_str("auto_archive_idle = \"day7\"\n").unwrap();
        assert_eq!(old.auto_archive_idle, AutoArchiveIdle::Day7);

        let custom = Config {
            new_tab_directory: NewTabDirectory::Custom,
            new_tab_custom_path: r"C:\Projects".into(),
            ..Config::default()
        };
        let encoded = toml::to_string(&custom).unwrap();
        let decoded: Config = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.new_tab_directory, NewTabDirectory::Custom);
        assert_eq!(decoded.new_tab_custom_path, r"C:\Projects");
    }

    #[test]
    fn shell_integration_defaults_true_and_round_trips() {
        assert!(Config::default().shell_integration);
        let missing: Config = toml::from_str("").unwrap();
        assert!(missing.shell_integration);

        let disabled = Config {
            shell_integration: false,
            ..Config::default()
        };
        let encoded = toml::to_string(&disabled).unwrap();
        let decoded: Config = toml::from_str(&encoded).unwrap();
        assert!(!decoded.shell_integration);
    }

    #[test]
    fn clean_slate_load_or_create_creates_nested_dir_and_default_config() {
        let root = std::env::temp_dir().join(format!("ankar-clean-slate-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cfg_path = root.join("nested").join("config.toml");
        let (cfg, err) = Config::load_or_create_at(&cfg_path).unwrap();
        assert!(err.is_none());
        assert!(cfg_path.is_file());
        assert!(cfg.shell_integration);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn e2e_corrupt_config_file_stays_byte_for_byte_untouched_on_reset_and_paste_guard() {
        let root = std::env::temp_dir().join(format!("ankar-corrupt-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let cfg_path = root.join("config.toml");
        let corrupt_bytes = b"font_size = [broken\n";
        fs::write(&cfg_path, corrupt_bytes).unwrap();

        let (mut cfg, err) = Config::load_or_create_at(&cfg_path).unwrap();
        let load_failed = err.is_some();
        assert!(load_failed, "corrupt config must report a load error");

        // Mirror ResetAllSettings guard in app.rs.
        cfg = crate::settings_logic::reset_all_settings(std::mem::take(&mut cfg));
        if !load_failed {
            let _ = fs::write(&cfg_path, toml::to_string(&cfg).unwrap());
        }
        assert_eq!(fs::read(&cfg_path).unwrap(), corrupt_bytes);

        // Mirror multiline-paste "Don't ask again" guard.
        cfg.confirm_multiline_paste = true;
        if !load_failed {
            let _ = fs::write(&cfg_path, toml::to_string(&cfg).unwrap());
        }
        assert_eq!(fs::read(&cfg_path).unwrap(), corrupt_bytes);

        let _ = fs::remove_dir_all(&root);
    }
}
