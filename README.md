# Ankar

A clean desktop terminal for Windows. Fast, local-only, no accounts, no telemetry, no AI.

Built for running and organizing terminal agents (OpenCode, Junie, Copilot CLI, Antigravity (`agy`), Claude Code, cursor-agent, …) per project.

## Features

- Tabs and split panes (horizontal / vertical)
- Shell profiles: PowerShell, cmd, Git Bash (when installed), WSL (distros via `wsl -l -q`)
- Session sidebar grouped by project folder, with pins and archives
- Session restore from `%APPDATA%\ankar\sessions.json`
- New-session folder picker: Enter or click to browse; **Open here** or Ctrl+Enter to start; header and row menus match the Files tree
- Status detection: active / waiting / finished + Windows toasts when unfocused
- Pure-black Nothing-inspired UI, project-grouped session sidebar (case-insensitive on Windows), lazy Previous session history (OpenCode, Copilot, Junie, Antigravity) with one-click resume and multi-tab sibling exclusion
- Shell integration (OSC 133): opt-in interactive PowerShell prompt/command marks, `Ctrl+Shift+Up`/`Down` navigation, `Ctrl+K` "Copy last command output", and 2 px left-gutter exit-status marks
- Keyboard & input: full Kitty keyboard protocol flag stack + Windows `win32-input-mode`, IME preedit/commit, Windows `AltGr`/dead-key fidelity, numpad identity, and left/right modifier bits
- Hyperlinks & hints: OSC 8 hyperlinks, Ctrl+Click URLs/paths, keyboard hint mode (`Ctrl+Shift+Space`), and regex scrollback search (`Ctrl+Shift+F`)
- Asynchronous ConPTY startup off the UI thread, tab-bar agent usage limit icons (`agy`, `copilot`), local read-only Usage stats (`Ctrl+Shift+I`), and portable mode (`portable.txt`)
- Configurable launchers (sidebar icon row + palette; Lucide icon + color per launcher)
- Command palette (`Ctrl+K` or `Ctrl+Shift+K`); settings modal (title-bar gear or `Ctrl+,`)
- Read-only project file viewer with syntect highlighting; Files tree right-click (New terminal here, Open per launcher, Reveal, Copy path; files also Open) — WSL default profiles get `/mnt/<drive>/…`; PowerShell, cmd, and launchers keep the Windows path
- Tab bar: double-click to rename; drag to reorder within pinned or unpinned groups
- Safe paste: optional multiline-paste confirmation (off by default); control characters stripped before the shell sees text
- Optional **Update & Restart** when a newer release is on GitHub (SHA-256–verified installer; Settings can disable update checks)
- Fonts: Inter (UI) + Lucide subset (icons) — see `assets/fonts/LICENSES.md`

## Agents

Coding agents working on this repo start at [`AGENTS.md`](AGENTS.md).

## Install

Download `Ankar-Setup-0.4.1.exe` from [GitHub Releases](https://github.com/MtGhozt/ankar/releases) and run it. Windows SmartScreen may warn because the installer is unsigned—choose **More info** → **Run anyway**. With **Check for updates** on in Settings (default), Ankar can notice a newer release and install it via **Update & Restart** from the tab-bar pill; you can still install from Releases anytime.

The setup wizard (English or Español) installs per-user to `%LOCALAPPDATA%\Ankar` by default. **Core** is required (`ankar.exe`, bundled ConPTY, Start menu shortcut). Optional components: add the install folder to your user **PATH**, a **desktop** shortcut, and an Explorer folder and drive-root context entry **Open in Ankar** (`Drive\shell\Ankar`). Finish can launch Ankar. Silent install: `Ankar-Setup-<version>.exe /S`. Uninstall removes the install folder only; settings and sessions under `%APPDATA%\ankar` are kept.

### Command line

```text
ankar              # default launch (restored tabs, if any)
ankar .            # initial tab in the current directory
ankar C:\Projects  # initial tab in that folder (a file opens its parent)
ankar --version    # print version and exit (release attaches a console to print)
ankar --help       # usage and exit
```

Pinned and saved tabs are not cleared when you pass a path. A bad path is logged and ignored.

## Install / build

Requirements:

- Rust stable (MSVC toolchain)
- Visual Studio Build Tools with C++ workload

```powershell
git clone https://github.com/MtGhozt/ankar.git
cd ankar
cargo build --release
.\target\release\ankar.exe
```

### Bundled ConPTY

The ConPTY built into Windows swallows terminal queries (OSC 10/11 background colour, DA), so
TUIs such as Junie fall back to a light theme and Copilot cannot read the palette. Ankar
vendors `conpty.dll` and `x64\OpenConsole.exe` (MIT, `Microsoft.Windows.Console.ConPTY`
NuGet package) in `vendor/conpty/`, and `build.rs` copies them beside the built exe:

```
ankar.exe
conpty.dll
x64\OpenConsole.exe
```

Ship those two files with `ankar.exe`. Ankar logs which ConPTY it uses at startup
(`ConPTY: ...` in `%APPDATA%\ankar\ankar-log.txt`).

### Local installer build

With [NSIS](https://nsis.sourceforge.io/) installed (`makensis` on PATH):

```powershell
scripts\build-dist.cmd
```

This runs a release build and writes `dist\Ankar-Setup-<version>.exe` and `dist\SHA256SUMS.txt`.

## Dev

After a prompt, Matias runs only `scripts\dev-install.cmd`.

## Migrating from nacar

On first launch, Ankar copies `config.toml` and `sessions.json` from `%APPDATA%\nacar` to `%APPDATA%\ankar` if those files do not already exist in the new folder. The old `%APPDATA%\nacar` folder is left in place so you can delete it yourself after confirming the migration.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+Shift+T` | New tab (default shell) |
| `Ctrl+Shift+W` | Close focused pane (or tab); labelled "Close pane" when split |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Alt+←` `↑` `↓` `→` | Focus previous / next pane |
| `Ctrl+Shift+D` | Split vertical |
| `Ctrl+Shift+E` | Split horizontal |
| `Ctrl+K` / `Ctrl+Shift+K` | Command palette (consumed by Ankar; also provides "Copy last command output", rebindable in Settings → Keyboard) |
| `Ctrl+,` | Settings & shortcuts (title-bar gear) |
| `Ctrl+Shift+B` | Toggle sessions sidebar |
| `Ctrl+Shift+F` | Search scrollback in the focused pane |
| `Ctrl+Shift+Up` / `Ctrl+Shift+Down` | Previous / next command (OSC 133) |
| `Ctrl+Shift+Space` | Keyboard hint mode (type label to copy, `Shift`+label to open) |
| `Ctrl+Shift+O` | Show Files sidebar |
| `Ctrl+Shift+Z` | Toggle pane zoom (focused split fills tab) |
| `Ctrl+Shift+U` | Jump to the next waiting agent |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Terminal font size up / down / reset (12 px); also `Ctrl` + mouse wheel |
| `Ctrl+Click` | Open link URL in browser or `file:line` in viewer (hold Ctrl first) |
| `Ctrl+Shift+I` | Agent usage stats (local-only) |
| `Ctrl+Shift+L` | Focus session search in sidebar |
| `Ctrl+Shift+P` | Pin / unpin active session |
| `Ctrl+Shift+N` | Profile picker |
| `Ctrl+1`…`9` | Switch tab |
| `Ctrl+Shift+S` | Save session layout now |
| `Ctrl+Shift+C` / `V` | Copy / paste in terminal |
| `Ctrl+C` | Copy selection, or interrupt (0x03) if none |
| `Ctrl+X` | Send 0x18 (cancel) to the shell |

## Configuration

On first run Ankar creates:

`%APPDATA%\ankar\config.toml`

Example:

```toml
# Default shell profile id: powershell | cmd | wsl | wsl:<distro>
default_shell = "powershell"

# Seconds without PTY output before a live session is "waiting"
waiting_timeout_secs = 30

font_size = 12.0
accent = "#EDEDED"

# Scrollback lines per terminal (default 2000; hard cap 50000)
scrollback_lines = 2000

# Opt-in interactive PowerShell OSC 133 shell integration
shell_integration = true

sidebar_width = 300.0
dim_inactive_panes = true

pinned_projects = []
pinned_sessions = []
collapsed_groups = []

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
```

Session layout is stored in `%APPDATA%\ankar\sessions.json` (tabs, panes, folders, commands — not scrollback).

Bundled fonts under `assets/fonts/` — Inter (OFL-1.1) and Lucide icon subset (ISC). Details in [`assets/fonts/LICENSES.md`](assets/fonts/LICENSES.md).

## Colored paths in the prompt

Ankar wraps the shell prompt only to report the working directory. The text you see still comes from your prompt engine:

### oh-my-posh (PowerShell)

```powershell
winget install JanDeDobbeleer.OhMyPosh
oh-my-posh init pwsh --config "$env:POSH_THEMES_PATH\tanuki.omp.json" | Invoke-Expression
```

Add that line to your `$PROFILE`.

### starship

```powershell
winget install Starship.Starship
# In $PROFILE:
Invoke-Expression (&starship init powershell)
```

Pick a theme that colors the cwd segment; alacritty_terminal already renders the ANSI colors Ankar receives.

## Shell integration

PowerShell, Command Prompt, and WSL bash report the directory on each prompt (OSC 7, OSC 9;9, and the window title). The tab, sidebar, and footer follow `cd` without a `$PROFILE` edit. A `$PROFILE` that also sets `WindowTitle` still works; Ankar wraps that prompt instead of replacing it.

## Privacy

- No telemetry, analytics, accounts, or cloud sync
- The only network use is an **optional** GitHub update check (`check_updates` in Settings, default on): at most one HTTPS request per day to the latest-release API, plus **Check for updates now** and the HTTPS downloads when you choose **Update & Restart**. Turn it off for fully offline use.
- Paste, OSC 52 clipboard writes, Ctrl+Click links, and spawn quoting are constrained; see [`SECURITY.md`](SECURITY.md).
- Notifications are local Windows toasts only

## License

MIT
