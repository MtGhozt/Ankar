use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellKind {
    PowerShell,
    Cmd,
    GitBash,
    Wsl { distro: Option<String> },
}

impl ShellKind {
    /// PowerShell single-quoted literal, including the surrounding `'`.
    pub fn quote_powershell_literal(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('\'');
        for ch in s.chars() {
            if ch == '\'' {
                out.push_str("''");
            } else {
                out.push(ch);
            }
        }
        out.push('\'');
        out
    }

    /// cmd.exe literal for one `cd` argument. `%` expands even inside quotes, so each
    /// percent is caret-escaped outside the quotes (`"a"^%"b"`).
    pub fn quote_cmd_literal(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        let mut buf = String::new();
        let flush = |out: &mut String, buf: &mut String| {
            if buf.is_empty() {
                return;
            }
            out.push('"');
            for ch in buf.chars() {
                if ch == '"' {
                    out.push_str("\"\"");
                } else {
                    out.push(ch);
                }
            }
            out.push('"');
            buf.clear();
        };
        for ch in s.chars() {
            if ch == '%' {
                flush(&mut out, &mut buf);
                out.push_str("^%");
            } else {
                buf.push(ch);
            }
        }
        flush(&mut out, &mut buf);
        if out.is_empty() {
            out.push_str("\"\"");
        }
        out
    }

    /// bash single-quoted literal, including the surrounding `'`.
    pub fn quote_bash_literal(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('\'');
        for ch in s.chars() {
            if ch == '\'' {
                out.push_str("'\\''");
            } else {
                out.push(ch);
            }
        }
        out.push('\'');
        out
    }
}

#[derive(Clone, Debug)]
pub struct ShellProfile {
    pub id: String,
    pub name: String,
    pub kind: ShellKind,
    pub program: String,
    pub args: Vec<String>,
}

/// One argv after `-Command`. No embedded `"` or newline, so Windows argv quoting and
/// Windows PowerShell 5.1's quote strip leave `$` and the OSC bytes intact.
const POWERSHELL_CWD_HOOK: &str = "$global:__ankarPrompt=$function:prompt; function global:prompt { $text = if ($global:__ankarPrompt) { & $global:__ankarPrompt }; $loc = $executionContext.SessionState.Path.CurrentLocation; if ($loc.Provider.Name -eq 'FileSystem') { $p = $loc.ProviderPath; $e = [char]27; $g = [char]7; $u = ([uri]$p).AbsoluteUri; try { [Console]::Write(('{0}]9;9;{1}{2}{0}]7;{3}{2}' -f $e, $p, $g, $u)); $Host.UI.RawUI.WindowTitle = $p } catch { } }; $text }";

/// Opt-in OSC 133 + CWD wrapper for interactive PowerShell. Same quoting rule: no `"` or `\n`.
/// Preserves `$?` and `$LASTEXITCODE`, and skips OSC 133 if the user prompt already emits it.
const POWERSHELL_INTEGRATION_HOOK: &str = "$global:__ankarRan=$false; $global:__ankarNative133=$false; $global:__ankarPrompt=$function:prompt; function global:prompt { $__ok=$?; $__ec=$global:LASTEXITCODE; $e=[char]27; $g=[char]7; $loc=$executionContext.SessionState.Path.CurrentLocation; if ($loc.Provider.Name -eq 'FileSystem') { $p=$loc.ProviderPath; $u=([uri]$p).AbsoluteUri; try { [Console]::Write(('{0}]9;9;{1}{2}{0}]7;{3}{2}' -f $e,$p,$g,$u)); $Host.UI.RawUI.WindowTitle=$p } catch { } }; $global:LASTEXITCODE=$__ec; if (-not $__ok) { $null=Get-Variable -Name __ankarNoSuch -ErrorAction Ignore }; $text=if ($global:__ankarPrompt) { & $global:__ankarPrompt }; $s=if ($null -eq $text) { '' } else { [string]$text }; if ($s.Contains(($e+']133;')) -or ($global:__ankarPrompt -and $global:__ankarPrompt.ToString().Contains(']133;'))) { $global:__ankarNative133=$true } else { $global:__ankarNative133=$false; $pre=''; if ($global:__ankarRan) { $global:__ankarRan=$false; $code=if ($__ok) { 0 } elseif ($null -ne $__ec -and $__ec -ne 0) { $__ec } else { 1 }; $pre='{0}]133;D;{1}{2}' -f $e,$code,$g }; $s='{0}{1}]133;A{2}{3}{1}]133;B{2}' -f $pre,$e,$g,$s }; $global:LASTEXITCODE=$__ec; $s }; if ($function:PSConsoleHostReadLine -and -not $global:__ankarReadLine -and -not $function:PSConsoleHostReadLine.ToString().Contains(']133;')) { $global:__ankarReadLine=$function:PSConsoleHostReadLine; function global:PSConsoleHostReadLine { $line=& $global:__ankarReadLine; if (-not $global:__ankarNative133 -and -not [string]::IsNullOrWhiteSpace($line)) { $global:__ankarRan=$true; try { [Console]::Write(('{0}]133;C{1}' -f [char]27,[char]7)) } catch { } }; $line } }";

/// Bash runs this before each prompt. `printf` interprets `\033` in the format string.
const WSL_CWD_HOOK: &str = r#"printf '\033]9;9;%s\007' "$PWD"; printf '\033]0;%s\007' "$PWD""#;

const KEPT_ENVIRONMENT: &[&str] = &[
    "USERPROFILE", "HOMEDRIVE", "HOMEPATH", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP",
    "SYSTEMROOT", "COMSPEC", "USERNAME", "COMPUTERNAME", "TERM", "COLORTERM",
    // Set by Windows at logon, not stored in the Environment registry keys.
    "PROGRAMDATA", "ALLUSERSPROFILE", "PUBLIC", "SYSTEMDRIVE", "WINDIR", "OS", "PATHEXT",
    "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "COMMONPROGRAMFILES",
    "COMMONPROGRAMFILES(X86)", "COMMONPROGRAMW6432", "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE", "PROCESSOR_IDENTIFIER", "PROCESSOR_LEVEL", "PROCESSOR_REVISION",
    "USERDOMAIN", "USERDOMAIN_ROAMINGPROFILE", "LOGONSERVER", "SESSIONNAME",
];

fn child_environment_from_registry(
    read_registry: impl FnOnce() -> Option<HashMap<String, String>>,
) -> HashMap<String, String> {
    read_registry().unwrap_or_else(|| {
        log::warn!(
            "could not read Windows registry shell environment; using filtered process environment"
        );
        fallback_child_environment()
    })
}

pub fn child_environment() -> HashMap<String, String> {
    child_environment_from_registry(read_registry_environment)
}

pub fn environment_value<'a>(
    environment: &'a HashMap<String, String>,
    name: &str,
) -> Option<&'a str> {
    environment.get(&name.to_ascii_uppercase()).map(String::as_str)
}

fn case_insensitive_value<'a>(
    environment: &'a HashMap<String, String>,
    name: &str,
) -> Option<&'a str> {
    environment
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

pub fn build_child_environment(
    system: &HashMap<String, String>,
    user: &HashMap<String, String>,
    inherited: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut environment = normalize_environment(system);
    for (name, value) in normalize_environment(user) {
        if name != "PATH" {
            environment.insert(name, value);
        }
    }
    let path = [
        case_insensitive_value(system, "PATH"),
        case_insensitive_value(user, "PATH"),
    ]
    .into_iter()
    .flatten()
    .filter(|path| !path.is_empty())
    .map(str::to_owned)
    .collect::<Vec<_>>()
    .join(";");
    if !path.is_empty() {
        environment.insert("PATH".into(), path);
    }
    let fallback = normalize_environment(inherited);
    for name in KEPT_ENVIRONMENT {
        // The system key often holds USERNAME=SYSTEM; the logged-on user's value wins.
        if !environment.contains_key(*name) || *name == "USERNAME" {
            if let Some(value) = fallback.get(*name) {
                environment.insert((*name).into(), value.clone());
            }
        }
    }
    environment.insert("JUNIE_PROGRAM_STATUS".into(), "on".into());
    if !environment.contains_key("AGY_CLI_OSC7501") {
        let val = fallback
            .get("AGY_CLI_OSC7501")
            .cloned()
            .unwrap_or_else(|| "on".into());
        environment.insert("AGY_CLI_OSC7501".into(), val);
    }
    let mut expansion_variables = fallback;
    expansion_variables.extend(environment.clone());
    for value in environment.values_mut() {
        *value = expand_environment_variables(value, &expansion_variables);
    }
    environment
}

fn normalize_environment(environment: &HashMap<String, String>) -> HashMap<String, String> {
    environment
        .iter()
        .filter(|(name, _)| !is_leaked_environment_variable(name))
        .map(|(name, value)| (name.to_ascii_uppercase(), value.clone()))
        .collect()
}

fn is_leaked_environment_variable(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    matches!(
        name.as_str(),
        "NO_COLOR" | "FORCE_COLOR" | "CLICOLOR" | "TERM_PROGRAM" | "TERM_PROGRAM_VERSION" | "SHLVL"
    ) || name.starts_with("VSCODE_")
        || name.starts_with("CURSOR_")
}

fn expand_environment_variables(value: &str, environment: &HashMap<String, String>) -> String {
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        output.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        let Some(end) = after_start.find('%') else {
            output.push_str(&rest[start..]);
            return output;
        };
        let name = &after_start[..end];
        if let Some(replacement) = environment.get(&name.to_ascii_uppercase()) {
            output.push_str(replacement);
        } else {
            output.push_str(&rest[start..=start + end + 1]);
        }
        rest = &after_start[end + 1..];
    }
    output.push_str(rest);
    output
}

fn fallback_child_environment() -> HashMap<String, String> {
    let inherited = std::env::vars().collect();
    clean_fallback_environment(&inherited)
}

fn clean_fallback_environment(inherited: &HashMap<String, String>) -> HashMap<String, String> {
    let mut environment = normalize_environment(inherited);
    environment.insert("JUNIE_PROGRAM_STATUS".into(), "on".into());
    environment
        .entry("AGY_CLI_OSC7501".into())
        .or_insert_with(|| "on".into());
    environment
}

#[cfg(windows)]
fn read_registry_environment() -> Option<HashMap<String, String>> {
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ, REG_EXPAND_SZ, REG_SZ,
    };

    struct RegistryKey(HKEY);
    impl Drop for RegistryKey {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { RegCloseKey(self.0) };
            }
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_key(root: HKEY, path: &str) -> Option<HashMap<String, String>> {
        let path = wide(path);
        let mut handle = std::ptr::null_mut();
        let status = unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &mut handle) };
        if status != ERROR_SUCCESS || handle.is_null() {
            return None;
        }
        let key = RegistryKey(handle);
        let mut values = HashMap::new();
        for index in 0.. {
            let mut name_capacity = 128u32;
            let mut data_capacity = 512u32;
            loop {
                let mut name = vec![0u16; name_capacity as usize];
                let mut data = vec![0u8; data_capacity as usize];
                let mut name_len = name_capacity;
                let mut data_len = data_capacity;
                let mut kind = 0u32;
                let status = unsafe {
                    RegEnumValueW(
                        key.0,
                        index,
                        name.as_mut_ptr(),
                        &mut name_len,
                        std::ptr::null(),
                        &mut kind,
                        data.as_mut_ptr(),
                        &mut data_len,
                    )
                };
                if status == ERROR_NO_MORE_ITEMS {
                    return Some(values);
                }
                if status == ERROR_MORE_DATA {
                    if name_capacity >= 32_768 || data_capacity >= 65_536 {
                        return None;
                    }
                    name_capacity = name_capacity.saturating_mul(2).max(name_len + 1);
                    data_capacity = data_capacity.saturating_mul(2).max(data_len + 2);
                    continue;
                }
                if status != ERROR_SUCCESS {
                    return None;
                }
                if kind == REG_SZ || kind == REG_EXPAND_SZ {
                    let chars = data[..data_len as usize]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| u16::from_le_bytes(*pair))
                        .take_while(|ch| *ch != 0)
                        .collect::<Vec<_>>();
                    let name = String::from_utf16(&name[..name_len as usize]).ok()?;
                    let value = String::from_utf16(&chars).ok()?;
                    values.insert(name, value);
                }
                break;
            }
        }
        None
    }

    let system = read_key(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
    )?;
    let user = read_key(HKEY_CURRENT_USER, "Environment")?;
    let inherited = std::env::vars().collect();
    Some(build_child_environment(&system, &user, &inherited))
}

#[cfg(not(windows))]
fn read_registry_environment() -> Option<HashMap<String, String>> {
    None
}

pub fn powershell_args() -> Vec<String> {
    vec![
        "-NoLogo".into(),
        "-NoExit".into(),
        "-Command".into(),
        POWERSHELL_CWD_HOOK.into(),
    ]
}

pub fn powershell_integration_args() -> Vec<String> {
    vec![
        "-NoLogo".into(),
        "-NoExit".into(),
        "-Command".into(),
        POWERSHELL_INTEGRATION_HOOK.into(),
    ]
}

pub fn is_powershell_program(program: &str) -> bool {
    program.rsplit(['\\', '/']).next().is_some_and(|name| {
        name.eq_ignore_ascii_case("pwsh.exe")
            || name.eq_ignore_ascii_case("pwsh")
            || name.eq_ignore_ascii_case("powershell.exe")
            || name.eq_ignore_ascii_case("powershell")
    })
}

/// True only for interactive PowerShell shells with no custom command or file invocation.
pub fn is_interactive_powershell(program: &str, args: &[String]) -> bool {
    if !is_powershell_program(program) {
        return false;
    }
    args.is_empty()
        || (args.len() == 1 && args[0].eq_ignore_ascii_case("-NoLogo"))
        || args == powershell_args()
        || args == powershell_integration_args()
}

/// Applies the opt-in OSC 133 hook only to interactive PowerShell spawns.
pub fn resolve_spawn_args(program: &str, args: &[String], shell_integration: bool) -> Vec<String> {
    if is_interactive_powershell(program, args) {
        if shell_integration {
            powershell_integration_args()
        } else {
            powershell_args()
        }
    } else {
        args.to_vec()
    }
}

/// cmd `PROMPT` value. `$E` is ESC; `$P` is the cwd. Prepended so a custom prompt still shows.
pub fn cmd_prompt(existing: Option<&str>) -> String {
    let base = existing.unwrap_or("").trim();
    if base.contains("]9;9;") {
        return base.to_string();
    }
    let base = if base.is_empty() { "$P$G" } else { base };
    format!("$E]9;9;$P$E\\$E]0;$P$E\\{base}")
}

/// Keeps a distro's login shell. `WSLENV` is what lets the variable cross into Linux.
/// shortcut: a bashrc that assigns `PROMPT_COMMAND` wins; wrap after rc if that shows up.
pub fn wsl_prompt_command(existing: Option<&str>) -> String {
    let base = existing.unwrap_or("").trim();
    if base.contains("]9;9;") {
        return base.to_string();
    }
    if base.is_empty() {
        WSL_CWD_HOOK.to_string()
    } else {
        format!("{WSL_CWD_HOOK}; {base}")
    }
}

pub fn wslenv_with_prompt(existing: Option<&str>) -> String {
    let mut out = existing.unwrap_or("").to_string();
    for var in ["PROMPT_COMMAND", "JUNIE_PROGRAM_STATUS", "AGY_CLI_OSC7501"] {
        let listed = out
            .split(':')
            .any(|entry| entry.split('/').next() == Some(var));
        if !listed {
            if !out.is_empty() {
                out.push(':');
            }
            out.push_str(var);
        }
    }
    out
}

impl ShellProfile {
    pub fn powershell() -> Self {
        let candidates = [
            r"C:\Program Files\PowerShell\7\pwsh.exe",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        ];
        let program = candidates
            .iter()
            .find(|p| PathBuf::from(p).exists())
            .unwrap_or(&"powershell.exe")
            .to_string();
        Self {
            id: "powershell".into(),
            name: "PowerShell".into(),
            kind: ShellKind::PowerShell,
            program,
            args: powershell_args(),
        }
    }

    pub fn cmd() -> Self {
        Self {
            id: "cmd".into(),
            name: "Command Prompt".into(),
            kind: ShellKind::Cmd,
            program: r"C:\Windows\System32\cmd.exe".into(),
            args: vec![],
        }
    }

    pub fn git_bash(program: String) -> Self {
        Self {
            id: "git-bash".into(),
            name: "Git Bash".into(),
            kind: ShellKind::GitBash,
            program,
            args: vec!["--login".into(), "-i".into()],
        }
    }

    pub fn wsl(distro: Option<String>) -> Self {
        let (id, name, args) = match &distro {
            Some(d) => (
                format!("wsl:{d}"),
                format!("WSL ({d})"),
                vec!["-d".into(), d.clone()],
            ),
            None => ("wsl".into(), "WSL".into(), vec![]),
        };
        Self {
            id,
            name,
            kind: ShellKind::Wsl { distro },
            program: "wsl.exe".into(),
            args,
        }
    }
}

/// Built-in profiles that need no process spawn. WSL distros come later from `wsl_profiles`.
pub fn list_profiles() -> Vec<ShellProfile> {
    let mut profiles = vec![ShellProfile::powershell(), ShellProfile::cmd()];
    if let Some(path) = git_bash_exe() {
        profiles.push(ShellProfile::git_bash(path.to_string_lossy().into_owned()));
    }
    profiles
}

/// WSL profiles, one per distro. Runs `wsl.exe -l -q`, so call it off the UI thread.
pub fn wsl_profiles() -> Vec<ShellProfile> {
    if !PathBuf::from(r"C:\Windows\System32\wsl.exe").exists() {
        return Vec::new();
    }
    let distros = list_wsl_distros();
    if distros.is_empty() {
        return vec![ShellProfile::wsl(None)];
    }
    distros.into_iter().map(|d| ShellProfile::wsl(Some(d))).collect()
}

/// Profile `id` from `profiles`. A WSL id (`wsl`, `wsl:<distro>`) still resolves before
/// discovery finishes; anything else unknown falls back to the default shell.
pub fn profile_for_id(profiles: &[ShellProfile], id: &str) -> ShellProfile {
    if let Some(p) = profiles.iter().find(|p| p.id == id) {
        return p.clone();
    }
    match id.strip_prefix("wsl") {
        Some("") => ShellProfile::wsl(None),
        Some(rest) => match rest.strip_prefix(':').filter(|d| !d.is_empty()) {
            Some(distro) => ShellProfile::wsl(Some(distro.to_string())),
            None => default_profile(),
        },
        None => default_profile(),
    }
}

pub fn default_profile() -> ShellProfile {
    ShellProfile::powershell()
}

/// Checks whether a shell executable exists on disk or on `PATH`.
pub fn program_exists(program: &str) -> bool {
    let p = std::path::Path::new(program);
    if program.contains(['/', '\\']) {
        return p.is_file();
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(program);
            if candidate.is_file() {
                return true;
            }
            #[cfg(windows)]
            if p.extension().is_none() && dir.join(format!("{program}.exe")).is_file() {
                return true;
            }
        }
    }
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        let sys32 = PathBuf::from(root).join("System32");
        if sys32.join(program).is_file()
            || (p.extension().is_none() && sys32.join(format!("{program}.exe")).is_file())
        {
            return true;
        }
    }
    false
}

/// Resolves a profile for startup, falling back to PowerShell or cmd.exe if its binary is missing.
pub fn resolve_runnable_profile(
    profiles: &[ShellProfile],
    id: &str,
    exists: impl Fn(&str) -> bool,
) -> ShellProfile {
    let chosen = profile_for_id(profiles, id);
    if exists(&chosen.program) {
        return chosen;
    }
    let ps = ShellProfile::powershell();
    if exists(&ps.program) {
        return ps;
    }
    let mut cmd = ShellProfile::cmd();
    if let Some(comspec) = std::env::var_os("COMSPEC").map(PathBuf::from) {
        let comspec_s = comspec.to_string_lossy().into_owned();
        if exists(&comspec_s) {
            cmd.program = comspec_s;
        }
    }
    cmd
}

/// `C:\foo` or `C:/foo` → `/mnt/c/foo`. UNC and non-drive paths return `None`.
pub fn win_path_to_wsl(path: &str) -> Option<String> {
    let path = path.trim();
    if path.starts_with(r"\\") || path.starts_with("//") {
        return None;
    }
    let bytes = path.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    let drive = (bytes[0] as char).to_ascii_lowercase();
    let rest = path.get(2..).unwrap_or("");
    let rest = rest.strip_prefix(['\\', '/']).unwrap_or(rest);
    let mut out = String::with_capacity(6 + rest.len());
    out.push_str("/mnt/");
    out.push(drive);
    out.push('/');
    for ch in rest.chars() {
        out.push(if ch == '\\' { '/' } else { ch });
    }
    Some(out)
}

pub fn is_wsl_program(program: &str) -> bool {
    program
        .rsplit(['\\', '/'])
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("wsl.exe") || name.eq_ignore_ascii_case("wsl"))
}

pub fn is_cmd_program(program: &str) -> bool {
    program.rsplit(['\\', '/']).next().is_some_and(|name| {
        name.eq_ignore_ascii_case("cmd.exe") || name.eq_ignore_ascii_case("cmd")
    })
}

pub fn is_git_bash_program(program: &str) -> bool {
    program.rsplit(['\\', '/']).next().is_some_and(|name| {
        name.eq_ignore_ascii_case("bash.exe") || name.eq_ignore_ascii_case("bash")
    })
}

/// `bash.exe` from Git for Windows when installed.
pub fn git_bash_exe() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(root) = read_git_for_windows_install_path() {
            let candidate = root.join("bin").join("bash.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let fallback = PathBuf::from(r"C:\Program Files\Git\bin\bash.exe");
        if fallback.is_file() {
            Some(fallback)
        } else {
            None
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn read_git_for_windows_install_path() -> Option<PathBuf> {
    use std::ptr;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY,
        REG_SZ,
    };

    struct RegKey(windows_sys::Win32::System::Registry::HKEY);
    impl Drop for RegKey {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { RegCloseKey(self.0) };
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let sub = wide(r"SOFTWARE\GitForWindows");
    let mut handle = ptr::null_mut();
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            sub.as_ptr(),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut handle,
        )
    };
    if rc != ERROR_SUCCESS || handle.is_null() {
        return None;
    }
    let key = RegKey(handle);
    let name = wide("InstallPath");
    let mut buf = [0u16; 512];
    let mut len = (buf.len() * 2) as u32;
    let mut kind = 0u32;
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            ptr::null(),
            &mut kind,
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if rc != ERROR_SUCCESS || kind != REG_SZ {
        return None;
    }
    let chars = (len as usize / 2).min(buf.len());
    let end = buf[..chars].iter().position(|&c| c == 0).unwrap_or(chars);
    let text = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(PathBuf::from(text))
    }
}

/// `wsl -l -q` returns UTF-16LE on Windows.
pub fn list_wsl_distros() -> Vec<String> {
    let mut cmd = Command::new("wsl.exe");
    cmd.args(["-l", "-q"]);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = match cmd.output() {
        Ok(o) if o.status.success() => o.stdout,
        _ => return Vec::new(),
    };

    let text = decode_wsl_list(&output);
    text.lines()
        .map(|l| l.trim().trim_start_matches('\u{feff}').to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn decode_wsl_list(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes.len().is_multiple_of(2) {
        // Likely UTF-16LE (with or without BOM).
        let u16s: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let s = String::from_utf16_lossy(&u16s);
        if s.chars().any(|c| c == '\n' || c.is_alphanumeric()) {
            return s;
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::{default_profile, list_profiles, profile_for_id, ShellKind, ShellProfile};
    use std::collections::HashMap;

    fn vars(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries.iter().map(|(key, value)| ((*key).into(), (*value).into())).collect()
    }

    fn value<'a>(env: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
        env.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)).map(|(_, value)| value.as_str())
    }

    #[test]
    fn child_environment_merges_system_and_user_path() {
        let system = vars(&[("Path", "C:\\Windows\\System32"), ("ANSWER", "system")]);
        let user = vars(&[("PATH", "C:\\Users\\me\\bin"), ("Answer", "user")]);
        let env = super::build_child_environment(&system, &user, &HashMap::new());
        assert_eq!(value(&env, "PATH"), Some("C:\\Windows\\System32;C:\\Users\\me\\bin"));
        assert_eq!(value(&env, "ANSWER"), Some("user"));
    }

    #[test]
    fn child_environment_reads_updated_user_path_on_each_spawn() {
        let system = vars(&[("Path", "C:\\Windows\\System32")]);
        let inherited = HashMap::new();
        let mut user_path = String::from("C:\\Users\\me\\old-bin");
        let first = super::child_environment_from_registry(|| {
            Some(super::build_child_environment(
                &system,
                &vars(&[("Path", user_path.as_str())]),
                &inherited,
            ))
        });
        assert_eq!(
            value(&first, "PATH"),
            Some("C:\\Windows\\System32;C:\\Users\\me\\old-bin")
        );

        user_path = String::from("C:\\Users\\me\\agy\\bin");
        let second = super::child_environment_from_registry(|| {
            Some(super::build_child_environment(
                &system,
                &vars(&[("Path", user_path.as_str())]),
                &inherited,
            ))
        });
        assert_eq!(
            value(&second, "PATH"),
            Some("C:\\Windows\\System32;C:\\Users\\me\\agy\\bin")
        );
    }

    #[test]
    fn child_environment_expands_registry_variables() {
        let system = vars(&[("SystemRoot", "C:\\Windows")]);
        let user = vars(&[
            ("USERPROFILE", "C:\\Users\\me"),
            ("Path", "%SystemRoot%\\Tools;%USERPROFILE%\\bin"),
        ]);
        let env = super::build_child_environment(&system, &user, &HashMap::new());
        assert_eq!(value(&env, "PATH"), Some("C:\\Windows\\Tools;C:\\Users\\me\\bin"));
    }

    #[test]
    fn child_environment_expands_process_variables_without_inheriting_them() {
        let system = vars(&[("Path", "%SystemDrive%\\Tools")]);
        let inherited = vars(&[("SystemDrive", "D:"), ("EDITOR_PARENT_ONLY", "secret")]);
        let env = super::build_child_environment(&system, &HashMap::new(), &inherited);
        assert_eq!(value(&env, "PATH"), Some("D:\\Tools"));
        assert!(value(&env, "EDITOR_PARENT_ONLY").is_none());
    }

    #[test]
    fn child_environment_keeps_junie_program_status_enabled() {
        let env = super::build_child_environment(
            &HashMap::new(),
            &HashMap::new(),
            &vars(&[("JUNIE_PROGRAM_STATUS", "off")]),
        );
        assert_eq!(value(&env, "JUNIE_PROGRAM_STATUS"), Some("on"));
    }

    #[test]
    fn child_environment_sets_agy_osc7501_without_overriding_user_value() {
        let default_env = super::build_child_environment(&HashMap::new(), &HashMap::new(), &HashMap::new());
        assert_eq!(value(&default_env, "AGY_CLI_OSC7501"), Some("on"));

        let user_env = super::build_child_environment(
            &HashMap::new(),
            &vars(&[("AGY_CLI_OSC7501", "off")]),
            &HashMap::new(),
        );
        assert_eq!(value(&user_env, "AGY_CLI_OSC7501"), Some("off"));

        let inherited_env = super::build_child_environment(
            &HashMap::new(),
            &HashMap::new(),
            &vars(&[("AGY_CLI_OSC7501", "off")]),
        );
        assert_eq!(value(&inherited_env, "AGY_CLI_OSC7501"), Some("off"));
    }

    #[test]
    fn child_environment_strips_leaked_parent_terminal_variables() {
        let inherited = vars(&[
            ("NO_COLOR", "1"), ("FORCE_COLOR", "1"), ("CLICOLOR", "1"),
            ("VSCODE_PID", "42"), ("CURSOR_SESSION", "42"), ("TERM_PROGRAM", "parent"),
            ("TERM_PROGRAM_VERSION", "parent"), ("SHLVL", "4"),
            ("USERPROFILE", "C:\\Users\\me"), ("TEMP", "C:\\Temp"),
        ]);
        let env = super::build_child_environment(&HashMap::new(), &HashMap::new(), &inherited);
        for name in [
            "NO_COLOR", "FORCE_COLOR", "CLICOLOR", "VSCODE_PID", "CURSOR_SESSION",
            "TERM_PROGRAM", "TERM_PROGRAM_VERSION", "SHLVL",
        ] {
            assert!(value(&env, name).is_none(), "{name} leaked");
        }
        assert_eq!(value(&env, "USERPROFILE"), Some("C:\\Users\\me"));
        assert_eq!(value(&env, "TEMP"), Some("C:\\Temp"));
    }

    #[test]
    fn child_environment_keeps_windows_logon_variables_and_inherited_username() {
        let system = vars(&[("Path", "C:\\Windows\\System32"), ("USERNAME", "SYSTEM")]);
        let mut inherited: HashMap<String, String> = super::KEPT_ENVIRONMENT
            .iter()
            .filter(|name| **name != "USERNAME")
            .map(|name| ((*name).to_ascii_lowercase(), format!("from-parent-{name}")))
            .collect();
        inherited.insert("Path".into(), "C:\\stale".into());
        inherited.insert("USERNAME".into(), "Matias".into());
        inherited.insert("CURSOR_AGENT".into(), "1".into());
        let env = super::build_child_environment(&system, &HashMap::new(), &inherited);
        for name in super::KEPT_ENVIRONMENT.iter().filter(|name| **name != "USERNAME") {
            assert_eq!(
                value(&env, name),
                Some(format!("from-parent-{name}").as_str()),
                "{name} lost"
            );
        }
        assert_eq!(value(&env, "USERNAME"), Some("Matias"));
        assert_eq!(value(&env, "PATH"), Some("C:\\Windows\\System32"));
        assert!(value(&env, "CURSOR_AGENT").is_none());
    }

    #[test]
    fn fallback_environment_keeps_other_process_variables_but_strips_leaks() {
        let inherited = vars(&[("NO_COLOR", "1"), ("VSCODE_PID", "42"), ("CUSTOM", "kept")]);
        let env = super::clean_fallback_environment(&inherited);
        assert_eq!(value(&env, "CUSTOM"), Some("kept"));
        assert_eq!(value(&env, "JUNIE_PROGRAM_STATUS"), Some("on"));
        assert!(value(&env, "NO_COLOR").is_none());
        assert!(value(&env, "VSCODE_PID").is_none());
    }

    #[test]
    fn quote_powershell_literal_escapes_single_quotes() {
        let s = "a b'&;$x";
        assert_eq!(
            ShellKind::quote_powershell_literal(s),
            "'a b''&;$x'"
        );
    }

    #[test]
    fn wsl_ids_resolve_before_discovery_and_unknown_ids_fall_back() {
        let builtins = list_profiles();
        assert_eq!(profile_for_id(&builtins, "cmd").id, "cmd");
        let ubuntu = profile_for_id(&builtins, "wsl:Ubuntu");
        assert_eq!(ubuntu.args, vec!["-d".to_string(), "Ubuntu".to_string()]);
        assert_eq!(profile_for_id(&builtins, "wsl").id, "wsl");
        assert_eq!(profile_for_id(&builtins, "wslx").id, default_profile().id);
        assert_eq!(profile_for_id(&builtins, "nope").id, default_profile().id);
    }

    #[test]
    fn quote_cmd_literal_escapes_double_quotes() {
        let s = r#"a b"&;$x"#;
        assert_eq!(ShellKind::quote_cmd_literal(s), r#""a b""&;$x""#);
    }

    #[test]
    fn quote_cmd_literal_caret_escapes_percent_outside_quotes() {
        assert_eq!(ShellKind::quote_cmd_literal("a%b"), r#""a"^%"b""#);
        assert_eq!(ShellKind::quote_cmd_literal("%PATH%"), r#"^%"PATH"^%"#);
        assert_eq!(ShellKind::quote_cmd_literal("%%"), r#"^%^%"#);
        let nasty = "a b&|;^%\"$;";
        let quoted = ShellKind::quote_cmd_literal(nasty);
        assert!(cmd_quoted_has_no_bare_meta(&quoted), "{quoted}");
    }

    /// `& | ; %` and raw newlines must not sit outside quotes, and `%` must not sit inside them.
    fn cmd_quoted_has_no_bare_meta(quoted: &str) -> bool {
        let mut in_quote = false;
        let mut chars = quoted.chars().peekable();
        let mut opened = false;
        while let Some(c) = chars.next() {
            if c == '"' {
                if in_quote && chars.peek() == Some(&'"') {
                    chars.next();
                    continue;
                }
                in_quote = !in_quote;
                opened |= in_quote;
                continue;
            }
            if in_quote {
                if c == '%' || c == '\r' || c == '\n' {
                    return false;
                }
            } else if c == '^' {
                if !matches!(chars.next(), Some('%')) {
                    return false;
                }
            } else if matches!(c, '&' | '|' | ';' | '%' | '<' | '>' | '\r' | '\n') {
                return false;
            }
        }
        !in_quote && (opened || !quoted.contains('"'))
    }

    #[test]
    fn wsl_distro_is_its_own_argument() {
        let nasty = r#"Ubuntu &|;"^% ;"#;
        let profile = ShellProfile::wsl(Some(nasty.into()));
        assert_eq!(profile.program, "wsl.exe");
        assert_eq!(profile.args, vec!["-d".to_string(), nasty.to_string()]);
    }

    #[test]
    fn wsl_prompt_command_keeps_pwd_and_does_not_touch_distro_args() {
        let hook = super::wsl_prompt_command(None);
        assert!(hook.contains(r"'\033]9;9;%s\007'"), "{hook}");
        assert!(hook.contains(r#""$PWD""#), "{hook}");
        assert!(!hook.contains('^'));
        assert_eq!(super::wsl_prompt_command(Some("date")), format!("{hook}; date"));
        assert_eq!(super::wsl_prompt_command(Some(&hook)), hook);
        assert_eq!(
            super::wslenv_with_prompt(None),
            "PROMPT_COMMAND:JUNIE_PROGRAM_STATUS:AGY_CLI_OSC7501"
        );
        assert_eq!(
            super::wslenv_with_prompt(Some("USERPROFILE/up")),
            "USERPROFILE/up:PROMPT_COMMAND:JUNIE_PROGRAM_STATUS:AGY_CLI_OSC7501"
        );
        assert_eq!(
            super::wslenv_with_prompt(Some("PROMPT_COMMAND/u:JUNIE_PROGRAM_STATUS")),
            "PROMPT_COMMAND/u:JUNIE_PROGRAM_STATUS:AGY_CLI_OSC7501"
        );
    }

    #[test]
    fn powershell_cwd_hook_keeps_dollar_and_osc_bytes() {
        let args = ShellProfile::powershell().args;
        assert_eq!(&args[..3], ["-NoLogo", "-NoExit", "-Command"]);
        let script = &args[3];
        // No `"` and no `\`: Rust's Windows argv quoter only adds one pair of quotes,
        // and PowerShell 5.1 strips that pair. `$` is not escaped.
        assert!(!script.contains(['"', '\\']), "{script}");
        assert!(!script.contains('\n'), "{script}");
        assert!(script.contains("$p"), "{script}");
        assert!(script.contains("]9;9;"), "{script}");
        assert!(script.contains("]7;"), "{script}");
        assert!(!script.starts_with('\''), "single-quoting the -Command text would not run it");
        let quoted = format!("\"{script}\"");
        assert!(quoted.contains("$p") && quoted.contains("]9;9;") && quoted.contains("]7;"));
        assert_eq!(&quoted[1..quoted.len() - 1], script);
        assert_ne!(script, &ShellKind::quote_powershell_literal(script));
    }

    #[test]
    fn cmd_prompt_emits_osc_without_cmd_quoting() {
        let prompt = super::cmd_prompt(None);
        assert_eq!(prompt, "$E]9;9;$P$E\\$E]0;$P$E\\$P$G");
        assert!(!prompt.contains('"') && !prompt.contains('^'));
        assert_eq!(super::cmd_prompt(Some("$P]_")), "$E]9;9;$P$E\\$E]0;$P$E\\$P]_");
        assert_eq!(super::cmd_prompt(Some(&prompt)), prompt);
        assert_ne!(prompt, ShellKind::quote_cmd_literal(&prompt));
    }

    #[test]
    fn quote_bash_literal_escapes_single_quotes() {
        let s = "a b'&;$x";
        assert_eq!(ShellKind::quote_bash_literal(s), r"'a b'\''&;$x'");
    }

    use super::win_path_to_wsl;

    #[test]
    fn win_path_to_wsl_normal_and_root() {
        assert_eq!(
            win_path_to_wsl(r"C:\foo\bar"),
            Some("/mnt/c/foo/bar".into())
        );
        assert_eq!(win_path_to_wsl("C:/foo/bar"), Some("/mnt/c/foo/bar".into()));
        assert_eq!(win_path_to_wsl(r"C:\"), Some("/mnt/c/".into()));
    }

    #[test]
    fn win_path_to_wsl_spaces_and_lowercase_drive() {
        assert_eq!(
            win_path_to_wsl(r"C:\Program Files\x"),
            Some("/mnt/c/Program Files/x".into())
        );
        assert_eq!(
            win_path_to_wsl(r"c:\Users\me"),
            Some("/mnt/c/Users/me".into())
        );
    }

    #[test]
    fn win_path_to_wsl_rejects_unc() {
        assert_eq!(win_path_to_wsl(r"\\server\share\dir"), None);
    }

    #[test]
    fn powershell_integration_hook_is_argv_safe_and_guards_double_wrap() {
        let args = super::powershell_integration_args();
        assert_eq!(&args[..3], ["-NoLogo", "-NoExit", "-Command"]);
        let script = &args[3];
        assert!(!script.contains(['"', '\\', '\r', '\n']), "{script}");
        for needle in ["133;A", "133;B", "133;C", "133;D", "$global:LASTEXITCODE", "$?", "]133;"] {
            assert!(script.contains(needle), "missing {needle}");
        }
    }

    #[test]
    fn resolve_spawn_args_wraps_only_interactive_powershell() {
        let plain = super::powershell_args();
        let integrated = super::powershell_integration_args();
        assert_eq!(super::resolve_spawn_args("pwsh.exe", &plain, true), integrated);
        assert_eq!(
            super::resolve_spawn_args(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", &[], true),
            integrated
        );
        assert_eq!(
            super::resolve_spawn_args("pwsh", &["-NoLogo".into()], true),
            integrated
        );
        assert_eq!(super::resolve_spawn_args("pwsh.exe", &integrated, false), plain);

        let agent = vec!["-NoLogo".into(), "-Command".into(), "& 'claude'".into()];
        assert_eq!(super::resolve_spawn_args("pwsh.exe", &agent, true), agent);
        let msg = vec!["-NoLogo".into(), "-NoExit".into(), "-Command".into(), "Write-Host hi".into()];
        assert_eq!(super::resolve_spawn_args("pwsh.exe", &msg, true), msg);
        let file = vec!["-File".into(), "script.ps1".into()];
        assert_eq!(super::resolve_spawn_args("powershell.exe", &file, true), file);
        assert_eq!(super::resolve_spawn_args("cmd.exe", &[], true), Vec::<String>::new());
        assert_eq!(super::resolve_spawn_args("wsl.exe", &[], true), Vec::<String>::new());
        assert_eq!(super::resolve_spawn_args("bash.exe", &[], true), Vec::<String>::new());
    }

    #[test]
    fn resolve_runnable_profile_falls_back_when_default_shell_is_missing() {
        let builtins = list_profiles();
        let fallback_ps = super::resolve_runnable_profile(&builtins, "wsl:Missing", |p| {
            p.to_ascii_lowercase().contains("powershell") || p.to_ascii_lowercase().contains("pwsh")
        });
        assert_eq!(fallback_ps.id, "powershell");

        let fallback_cmd = super::resolve_runnable_profile(&builtins, "wsl:Missing", |p| {
            p.to_ascii_lowercase().contains("cmd.exe")
        });
        assert_eq!(fallback_cmd.id, "cmd");
    }
}
