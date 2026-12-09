//! Compile-time English / Español strings. No runtime catalog.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Es,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
        }
    }

    /// User locale when it is Spanish; otherwise English.
    /// Called for a config that has no `language` key, including first launch.
    pub fn system() -> Self {
        #[cfg(windows)]
        {
            if windows_locale_is_spanish() {
                return Self::Es;
            }
        }
        Self::En
    }
}

/// Name shown in the language selector, in that language.
pub fn endonym(lang: Language) -> &'static str {
    match lang {
        Language::En => "English",
        Language::Es => "Español",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    HideSidebarChord,
    ShowSidebarChord,
    Sessions,
    FilesChord,
    NewSessionInFolder,
    NewSession,
    SearchAgents,
    Archived,
    NoArchivedSessions,
    Yes,
    No,
    DeleteAsk,
    Delete,
    Restore,
    All,
    Waiting,
    Working,
    Rename,
    Unpin,
    Pin,
    Archive,
    Close,
    Idle,
    #[allow(dead_code)]
    Done,
    Exited,
    ExitedCode,
    Pinned,
    MissingName,
    Home,
    Refresh,
    #[allow(dead_code)]
    Terminal,
    NewTabChord,
    Maximize,
    Minimize,
    SettingsChord,
    AgentUsageChord,
    Notifications,
    Profiles,
    Launchers,
    NewTabIn,
    SettingsTitle,
    Shortcuts,
    General,
    BlinkingCursor,
    BlinkingCursorHint,
    FilterShortcuts,
    DefaultProfile,
    TerminalFont,
    BundledMono,
    FontSize,
    ConfigFile,
    OpenNamed,
    ViewInAnkar,
    Language,
    GroupTabs,
    GroupNav,
    GroupViews,
    GroupOther,
    CloseTab,
    SplitVertical,
    SplitHorizontal,
    TogglePaneZoom,
    RenameTab,
    ReorderTabs,
    NextTab,
    PrevTab,
    JumpTab,
    CommandPalette,
    ScrollbackSearch,
    FilesSidebar,
    OpenLink,
    ToggleSidebar,
    FocusSessionSearch,
    NextPane,
    PrevPane,
    AgentUsageStats,
    Settings,
    PinActive,
    NewTabMenu,
    SaveWorkspace,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    ZoomWheel,
    DoubleClickTitle,
    DragTab,
    SearchPlaceholder,
    NewTab,
    ToggleFiles,
    AgentUsage,
    OpenLogFolder,
    DebugColors,
    Actions,
    NextMatch,
    PrevMatch,
    MatchCase,
    Find,
    NoHomeFolder,
    Parent,
    CurrentTabFolder,
    Open,
    NewTerminalHere,
    OpenNameHere,
    RevealExplorer,
    CopyPath,
    SearchDirs,
    OpenHere,
    DirHint,
    Days90,
    Days30,
    Days7,
    InputTokens,
    OutputTokens,
    Tasks,
    AgentTime,
    Privacy,
    AllTime,
    Today,
    ClearFilter,
    PasteLines,
    Paste,
    Cancel,
    DontAskAgain,
    UpdatedAgo,
    ConfigParse,
    CheckUpdatesStartup,
    CheckUpdatesNow,
    UpdateChecking,
    UpdateUpToDate,
    UpdateAvailable,
    UpdatePill,
    ReleaseNotes,
    UpdateRestart,
    Later,
    UpdateCloseTerminals,
    UpdateDownloading,
    UpdateVerifying,
    UpdateHashMismatch,
    UpdateBadHost,
    UpdateFailed,
    UpdateCheckFailed,
    CloseEsc,
    StatsTokensByDay,
    StatsWhenTheyWork,
    StatsModels,
    StatsAgents,
    StatsAgentsHint,
    StatsModelsCount,
    StatsTokensDaySummary,
    StatsMostActive,
    StatsLess,
    StatsMore,
    StatsColInput,
    StatsColOutput,
    StatsColTasks,
    #[allow(dead_code)]
    StatsColTime,
    StatsLoading,
    ConfirmMultilinePaste,
    HomeRecent,
    HomeGoodMorning,
    HomeGoodAfternoon,
    HomeGoodEvening,
    HomeSessions,
}

#[cfg(test)]
const ALL: &[Key] = &[
    Key::HideSidebarChord,
    Key::ShowSidebarChord,
    Key::Sessions,
    Key::FilesChord,
    Key::NewSessionInFolder,
    Key::NewSession,
    Key::SearchAgents,
    Key::Archived,
    Key::NoArchivedSessions,
    Key::Yes,
    Key::No,
    Key::DeleteAsk,
    Key::Delete,
    Key::Restore,
    Key::All,
    Key::Waiting,
    Key::Working,
    Key::Rename,
    Key::Unpin,
    Key::Pin,
    Key::Archive,
    Key::Close,
    Key::Idle,
    Key::Done,
    Key::Exited,
    Key::ExitedCode,
    Key::Pinned,
    Key::MissingName,
    Key::Home,
    Key::Refresh,
    Key::Terminal,
    Key::NewTabChord,
    Key::Maximize,
    Key::Minimize,
    Key::SettingsChord,
    Key::AgentUsageChord,
    Key::Notifications,
    Key::Profiles,
    Key::Launchers,
    Key::NewTabIn,
    Key::SettingsTitle,
    Key::Shortcuts,
    Key::General,
    Key::BlinkingCursor,
    Key::BlinkingCursorHint,
    Key::FilterShortcuts,
    Key::DefaultProfile,
    Key::TerminalFont,
    Key::BundledMono,
    Key::FontSize,
    Key::ConfigFile,
    Key::OpenNamed,
    Key::ViewInAnkar,
    Key::Language,
    Key::GroupTabs,
    Key::GroupNav,
    Key::GroupViews,
    Key::GroupOther,
    Key::CloseTab,
    Key::SplitVertical,
    Key::SplitHorizontal,
    Key::TogglePaneZoom,
    Key::RenameTab,
    Key::ReorderTabs,
    Key::NextTab,
    Key::PrevTab,
    Key::JumpTab,
    Key::CommandPalette,
    Key::ScrollbackSearch,
    Key::FilesSidebar,
    Key::OpenLink,
    Key::ToggleSidebar,
    Key::FocusSessionSearch,
    Key::NextPane,
    Key::PrevPane,
    Key::AgentUsageStats,
    Key::Settings,
    Key::PinActive,
    Key::NewTabMenu,
    Key::SaveWorkspace,
    Key::ZoomIn,
    Key::ZoomOut,
    Key::ResetZoom,
    Key::ZoomWheel,
    Key::DoubleClickTitle,
    Key::DragTab,
    Key::SearchPlaceholder,
    Key::NewTab,
    Key::ToggleFiles,
    Key::AgentUsage,
    Key::OpenLogFolder,
    Key::DebugColors,
    Key::Actions,
    Key::NextMatch,
    Key::PrevMatch,
    Key::MatchCase,
    Key::Find,
    Key::NoHomeFolder,
    Key::Parent,
    Key::CurrentTabFolder,
    Key::Open,
    Key::NewTerminalHere,
    Key::OpenNameHere,
    Key::RevealExplorer,
    Key::CopyPath,
    Key::SearchDirs,
    Key::OpenHere,
    Key::DirHint,
    Key::Days90,
    Key::Days30,
    Key::Days7,
    Key::InputTokens,
    Key::OutputTokens,
    Key::Tasks,
    Key::AgentTime,
    Key::Privacy,
    Key::AllTime,
    Key::Today,
    Key::ClearFilter,
    Key::PasteLines,
    Key::Paste,
    Key::Cancel,
    Key::DontAskAgain,
    Key::UpdatedAgo,
    Key::ConfigParse,
    Key::CheckUpdatesStartup,
    Key::CheckUpdatesNow,
    Key::UpdateChecking,
    Key::UpdateUpToDate,
    Key::UpdateAvailable,
    Key::UpdatePill,
    Key::ReleaseNotes,
    Key::UpdateRestart,
    Key::Later,
    Key::UpdateCloseTerminals,
    Key::UpdateDownloading,
    Key::UpdateVerifying,
    Key::UpdateHashMismatch,
    Key::UpdateBadHost,
    Key::UpdateFailed,
    Key::UpdateCheckFailed,
    Key::CloseEsc,
    Key::StatsTokensByDay,
    Key::StatsWhenTheyWork,
    Key::StatsModels,
    Key::StatsAgents,
    Key::StatsAgentsHint,
    Key::StatsModelsCount,
    Key::StatsTokensDaySummary,
    Key::StatsMostActive,
    Key::StatsLess,
    Key::StatsMore,
    Key::StatsColInput,
    Key::StatsColOutput,
    Key::StatsColTasks,
    Key::StatsColTime,
    Key::StatsLoading,
    Key::ConfirmMultilinePaste,
    Key::HomeRecent,
    Key::HomeGoodMorning,
    Key::HomeGoodAfternoon,
    Key::HomeGoodEvening,
    Key::HomeSessions,
];

impl Key {
    #[cfg(test)]
    fn all() -> &'static [Key] {
        ALL
    }
}

pub fn t(lang: Language, key: Key) -> &'static str {
    let (en, es) = row(key);
    match lang {
        Language::En => en,
        Language::Es => es,
    }
}

/// One `{token}` replacement. The template stays in the string table.
pub fn fill(lang: Language, key: Key, token: &str, value: &str) -> String {
    t(lang, key).replace(token, value)
}

/// Fill several `{name}` placeholders in one string (order does not matter).
pub fn fill_many(lang: Language, key: Key, pairs: &[(&str, &str)]) -> String {
    let mut s = t(lang, key).to_string();
    for (token, value) in pairs {
        s = s.replace(token, value);
    }
    s
}

/// Mon..Sun short name for stats heatmap copy.
pub fn weekday_short(lang: Language, mon0: usize) -> &'static str {
    const EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const ES: [&str; 7] = ["Lun", "Mar", "Mié", "Jue", "Vie", "Sáb", "Dom"];
    let i = mon0.min(6);
    match lang {
        Language::En => EN[i],
        Language::Es => ES[i],
    }
}

#[allow(clippy::too_many_lines)]
fn row(key: Key) -> (&'static str, &'static str) {
    match key {
        Key::HideSidebarChord => (
            "Hide sidebar (Ctrl+Shift+B)",
            "Ocultar barra lateral (Ctrl+Shift+B)",
        ),
        Key::ShowSidebarChord => (
            "Show sidebar (Ctrl+Shift+B)",
            "Mostrar barra lateral (Ctrl+Shift+B)",
        ),
        Key::Sessions => ("Sessions", "Sesiones"),
        Key::FilesChord => ("Files (Ctrl+Shift+O)", "Archivos (Ctrl+Shift+O)"),
        Key::NewSessionInFolder => ("New session in folder…", "Nueva sesión en una carpeta…"),
        Key::NewSession => ("New session", "Nueva sesión"),
        Key::SearchAgents => ("Search agents", "Buscar agentes"),
        Key::Archived => ("Archived", "Archivadas"),
        Key::NoArchivedSessions => ("No archived sessions", "No hay sesiones archivadas"),
        Key::Yes => ("Yes", "Sí"),
        Key::No => ("No", "No"),
        Key::DeleteAsk => ("Delete?", "¿Eliminar?"),
        Key::Delete => ("Delete", "Eliminar"),
        Key::Restore => ("Restore", "Restaurar"),
        Key::All => ("All", "Todas"),
        Key::Waiting => ("Waiting", "En espera"),
        Key::Working => ("Working", "Trabajando"),
        Key::Rename => ("Rename", "Renombrar"),
        Key::Unpin => ("Unpin", "Desfijar"),
        Key::Pin => ("Pin", "Fijar"),
        Key::Archive => ("Archive", "Archivar"),
        Key::Close => ("Close", "Cerrar"),
        Key::Idle => ("Idle", "Inactiva"),
        Key::Done => ("Done", "Listo"),
        Key::Exited => ("Exited", "Salió"),
        Key::ExitedCode => ("Exited (code {code})", "Salió (código {code})"),
        Key::Pinned => ("Pinned", "Fijadas"),
        Key::MissingName => ("{name} (missing)", "{name} (no instalado)"),
        Key::Home => ("Home", "Inicio"),
        Key::Refresh => ("Refresh", "Actualizar"),
        Key::Terminal => ("Terminal", "Terminal"),
        Key::NewTabChord => ("New tab (Ctrl+Shift+T)", "Nueva pestaña (Ctrl+Shift+T)"),
        Key::Maximize => ("Maximize", "Maximizar"),
        Key::Minimize => ("Minimize", "Minimizar"),
        Key::SettingsChord => ("Settings (Ctrl+,)", "Ajustes (Ctrl+,)"),
        Key::AgentUsageChord => (
            "Agent usage (Ctrl+Shift+I)",
            "Uso de agentes (Ctrl+Shift+I)",
        ),
        Key::Notifications => ("Notifications", "Notificaciones"),
        Key::Profiles => ("Profiles", "Perfiles"),
        Key::Launchers => ("Launchers", "Lanzadores"),
        Key::NewTabIn => ("New tab in", "Nueva pestaña en"),
        Key::SettingsTitle => ("Settings & shortcuts", "Ajustes y atajos"),
        Key::Shortcuts => ("Shortcuts", "Atajos"),
        Key::General => ("General", "General"),
        Key::BlinkingCursor => ("Blinking cursor", "Cursor parpadeante"),
        Key::BlinkingCursorHint => (
            "Blink only while the window is focused.",
            "Parpadea solo con la ventana activa.",
        ),
        Key::FilterShortcuts => ("Filter shortcuts…", "Filtrar atajos…"),
        Key::DefaultProfile => (
            "Default shell profile (new tabs)",
            "Perfil de shell predeterminado (pestañas nuevas)",
        ),
        Key::TerminalFont => ("Terminal font", "Fuente del terminal"),
        Key::BundledMono => ("(bundled monospace)", "(monoespaciada incluida)"),
        Key::FontSize => ("Size (px)", "Tamaño (px)"),
        Key::ConfigFile => ("Config file", "Archivo de configuración"),
        Key::OpenNamed => ("Open {name}", "Abrir {name}"),
        Key::ViewInAnkar => ("View in Ankar", "Ver en Ankar"),
        Key::Language => ("Language", "Idioma"),
        Key::GroupTabs => ("Tabs & splits", "Pestañas y divisiones"),
        Key::GroupNav => ("Navigation & search", "Navegación y búsqueda"),
        Key::GroupViews => ("Views", "Vistas"),
        Key::GroupOther => ("Other", "Otros"),
        Key::CloseTab => ("Close tab", "Cerrar pestaña"),
        Key::SplitVertical => ("Split vertical", "Dividir en vertical"),
        Key::SplitHorizontal => ("Split horizontal", "Dividir en horizontal"),
        Key::TogglePaneZoom => ("Toggle pane zoom", "Alternar zoom del panel"),
        Key::RenameTab => ("Rename tab", "Renombrar pestaña"),
        Key::ReorderTabs => ("Reorder tabs", "Reordenar pestañas"),
        Key::NextTab => ("Next tab", "Pestaña siguiente"),
        Key::PrevTab => ("Previous tab", "Pestaña anterior"),
        Key::JumpTab => ("Jump to tab 1–9", "Ir a la pestaña 1–9"),
        Key::CommandPalette => ("Command palette", "Paleta de comandos"),
        Key::ScrollbackSearch => ("Scrollback search", "Buscar en el historial"),
        Key::FilesSidebar => ("Files sidebar", "Barra de archivos"),
        Key::OpenLink => ("Open link or file:line", "Abrir enlace o archivo:línea"),
        Key::ToggleSidebar => ("Toggle sidebar", "Alternar barra lateral"),
        Key::FocusSessionSearch => ("Focus session search", "Enfocar búsqueda de sesiones"),
        Key::NextPane => ("Next pane", "Panel siguiente"),
        Key::PrevPane => ("Previous pane", "Panel anterior"),
        Key::AgentUsageStats => ("Agent usage stats", "Estadísticas de uso de agentes"),
        Key::Settings => ("Settings", "Ajustes"),
        Key::PinActive => ("Pin active session", "Fijar sesión activa"),
        Key::NewTabMenu => ("New tab menu", "Menú de pestaña nueva"),
        Key::SaveWorkspace => ("Save workspace", "Guardar espacio de trabajo"),
        Key::ZoomIn => ("Zoom in (terminal font)", "Acercar (fuente terminal)"),
        Key::ZoomOut => ("Zoom out (terminal font)", "Alejar (fuente terminal)"),
        Key::ResetZoom => ("Reset terminal font zoom", "Restablecer zoom de fuente"),
        Key::ZoomWheel => ("Zoom terminal font", "Zoom de fuente terminal"),
        Key::DoubleClickTitle => ("Double-click tab title", "Doble clic en el título"),
        Key::DragTab => ("Drag tab", "Arrastrar la pestaña"),
        Key::SearchPlaceholder => ("Search…", "Buscar…"),
        Key::NewTab => ("New tab", "Nueva pestaña"),
        Key::ToggleFiles => ("Toggle files", "Alternar archivos"),
        Key::AgentUsage => ("Agent usage", "Uso de agentes"),
        Key::OpenLogFolder => ("Open log folder", "Abrir carpeta de registros"),
        Key::DebugColors => (
            "Debug: check colors (log)",
            "Depurar: comprobar colores (registro)",
        ),
        Key::Actions => ("Actions", "Acciones"),
        Key::NextMatch => ("Next match", "Coincidencia siguiente"),
        Key::PrevMatch => ("Previous match", "Coincidencia anterior"),
        Key::MatchCase => ("Match case", "Distinguir mayúsculas"),
        Key::Find => ("Find", "Buscar"),
        Key::NoHomeFolder => ("No home folder.", "No hay carpeta de inicio."),
        Key::Parent => ("Parent", "Carpeta superior"),
        Key::CurrentTabFolder => ("Current tab folder", "Carpeta de la pestaña actual"),
        Key::Open => ("Open", "Abrir"),
        Key::NewTerminalHere => ("New terminal here", "Nueva terminal aquí"),
        Key::OpenNameHere => ("Open {name} here", "Abrir {name} aquí"),
        Key::RevealExplorer => ("Reveal in Explorer", "Mostrar en el Explorador"),
        Key::CopyPath => ("Copy path", "Copiar ruta"),
        Key::SearchDirs => ("Search directories...", "Buscar carpetas..."),
        Key::OpenHere => ("Open here", "Abrir aquí"),
        Key::DirHint => (
            "Enter: open folder \u{00b7} Ctrl+Enter: new terminal here \u{00b7} Right-click: more",
            "Enter: abrir carpeta \u{00b7} Ctrl+Enter: nueva terminal aquí \u{00b7} Clic derecho: más",
        ),
        Key::Days90 => ("90 days", "90 días"),
        Key::Days30 => ("30 days", "30 días"),
        Key::Days7 => ("7 days", "7 días"),
        Key::InputTokens => ("INPUT TOKENS", "TOKENS DE ENTRADA"),
        Key::OutputTokens => ("OUTPUT TOKENS", "TOKENS DE SALIDA"),
        Key::Tasks => ("TASKS", "TAREAS"),
        Key::AgentTime => ("AGENT TIME", "TIEMPO DE AGENTE"),
        Key::Privacy => (
            "Everything is read locally. Ankar sends nothing anywhere.",
            "Todo se lee en local. Ankar no envía nada a ningún sitio.",
        ),
        Key::AllTime => ("all time", "todo el tiempo"),
        Key::Today => ("today", "hoy"),
        Key::ClearFilter => ("clear filter", "quitar filtro"),
        Key::PasteLines => ("Paste {n} lines?", "¿Pegar {n} líneas?"),
        Key::Paste => ("Paste", "Pegar"),
        Key::Cancel => ("Cancel", "Cancelar"),
        Key::DontAskAgain => ("Don't ask again", "No volver a preguntar"),
        Key::UpdatedAgo => ("Updated {n}s ago", "Actualizado hace {n} s"),
        Key::ConfigParse => (
            "Could not read config.toml: {line}",
            "No se pudo leer config.toml: {line}",
        ),
        Key::CheckUpdatesStartup => (
            "Check for updates on startup (contacts GitHub only)",
            "Buscar actualizaciones al iniciar (solo contacta a GitHub)",
        ),
        Key::CheckUpdatesNow => ("Check for updates now", "Buscar actualizaciones ahora"),
        Key::UpdateChecking => ("Checking…", "Buscando…"),
        Key::UpdateUpToDate => ("You're up to date", "Estás al día"),
        Key::UpdateAvailable => (
            "Update available: v{version}",
            "Actualización disponible: v{version}",
        ),
        Key::UpdatePill => ("Update v{version}", "Actualización v{version}"),
        Key::ReleaseNotes => ("Release notes", "Notas de la versión"),
        Key::UpdateRestart => ("Update & Restart", "Actualizar y reiniciar"),
        Key::Later => ("Later", "Más tarde"),
        Key::UpdateCloseTerminals => (
            "Ankar will close {n} terminals and reopen them after updating.",
            "Ankar cerrará {n} terminales y las volverá a abrir después de actualizar.",
        ),
        Key::UpdateDownloading => ("Downloading…", "Descargando…"),
        Key::UpdateVerifying => ("Checking the download…", "Comprobando la descarga…"),
        Key::UpdateHashMismatch => (
            "The installer did not match SHA256SUMS. It was deleted and will not run.",
            "El instalador no coincide con SHA256SUMS. Se eliminó y no se ejecutará.",
        ),
        Key::UpdateBadHost => (
            "The download was redirected to a host that is not allowed.",
            "La descarga se redirigió a un servidor que no está permitido.",
        ),
        Key::UpdateFailed => (
            "Update failed: {detail}",
            "La actualización falló: {detail}",
        ),
        Key::UpdateCheckFailed => (
            "Could not check for updates: {detail}",
            "No se pudo buscar actualizaciones: {detail}",
        ),
        Key::CloseEsc => ("Close (Esc)", "Cerrar (Esc)"),
        Key::StatsTokensByDay => ("TOKENS BY DAY", "TOKENS POR DÍA"),
        Key::StatsWhenTheyWork => ("WHEN THEY WORK", "CUÁNDO TRABAJAN"),
        Key::StatsModels => ("MODELS", "MODELOS"),
        Key::StatsAgents => ("BY AGENT", "POR AGENTE"),
        Key::StatsAgentsHint => (
            "click one to see only its usage",
            "pulsa uno para ver solo su uso",
        ),
        Key::StatsModelsCount => ("{n} models", "{n} modelos"),
        Key::StatsTokensDaySummary => (
            "{active} of {total} days with agents · {avg}/day",
            "{active} de {total} días con agentes · {avg}/día",
        ),
        Key::StatsMostActive => ("most active {day} {hour} h", "más activo {day} {hour} h"),
        Key::StatsLess => ("less", "menos"),
        Key::StatsMore => ("more", "más"),
        Key::StatsColInput => ("input", "entrada"),
        Key::StatsColOutput => ("output", "salida"),
        Key::StatsColTasks => ("tasks", "tareas"),
        Key::StatsColTime => ("time", "tiempo"),
        Key::StatsLoading => ("loading…", "cargando…"),
        Key::ConfirmMultilinePaste => (
            "Confirm multiline paste",
            "Confirmar al pegar varias líneas",
        ),
        Key::HomeRecent => ("Recent", "Recientes"),
        Key::HomeGoodMorning => (
            "GOOD MORNING, {name}",
            "BUENOS DÍAS, {name}",
        ),
        Key::HomeGoodAfternoon => (
            "GOOD AFTERNOON, {name}",
            "BUENAS TARDES, {name}",
        ),
        Key::HomeGoodEvening => (
            "GOOD EVENING, {name}",
            "BUENAS NOCHES, {name}",
        ),
        Key::HomeSessions => ("{count} sessions", "{count} sesiones"),
    }
}

#[cfg(windows)]
fn windows_locale_is_spanish() -> bool {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    // SAFETY: buf holds 85 wchar slots (LOCALE_NAME_MAX_LENGTH).
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 1 {
        return false;
    }
    let end = (n as usize - 1).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..end]).to_ascii_lowercase();
    text == "es" || text.starts_with("es-") || text.starts_with("es_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_serde_round_trip() {
        #[derive(Serialize, Deserialize)]
        struct Doc {
            language: Language,
        }
        for (code, lang) in [("en", Language::En), ("es", Language::Es)] {
            let doc: Doc = toml::from_str(&format!("language = \"{code}\"\n")).unwrap();
            assert_eq!(doc.language, lang);
            let again: Doc = toml::from_str(&toml::to_string(&doc).unwrap()).unwrap();
            assert_eq!(again.language, lang);
        }
    }

    #[test]
    fn every_key_has_en_and_es() {
        assert_eq!(
            Key::HomeSessions as usize + 1,
            Key::all().len(),
            "Key::all must list every variant"
        );
        let mut seen = vec![false; Key::all().len()];
        for key in Key::all() {
            let i = *key as usize;
            assert!(!seen[i], "duplicate key in Key::all");
            seen[i] = true;
            assert!(!t(Language::En, *key).is_empty(), "{key:?} en");
            assert!(!t(Language::Es, *key).is_empty(), "{key:?} es");
        }
        assert!(seen.iter().all(|hit| *hit));
    }
}
