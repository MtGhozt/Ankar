# Ankar RAM measurements

Metric: Working Set (WS) and Private Bytes via `Get-AnkarMem` (ankar.exe alone vs full process tree).

Windows Task Manager can show many "Console Window and PTY Host" entries (~1.6 MB each, tree
~2 GB) so ankar.exe is easy to miss; those hosts are OpenConsole.exe from ConPTY. As of aa631a9,
closing a tab or quitting kills that session's host. The stats footer now shows `Ankar: N MB private · M console hosts` (`PrivateUsage`, direct `OpenConsole.exe` children only), refreshed at most every 2s while the panel is open (`5aac787`).
Host count alone is possible via ToolHelp (`src/procs.rs`).

Scenarios:

- **A**: 1 PowerShell tab, ~10–12 s idle
- **B**: 3 PowerShell tabs idle
- **C**: 3 tabs each filled past the scrollback cap (`1..N | ForEach-Object { ("linea $_ ") * 8 }` with N ≫ scrollback), then idle (~10 s after fills finish)

## Before (pre-change release)

| Scenario | ankar WS | ankar Private | tree WS | tree Private |
|---|---:|---:|---:|---:|
| A | 84.8 | 85.8 | 180.4 | 145.4 |
| B | — | — | — | — |
| C | — | — | — | — |

Notes:

- Before B/C were not re-measured with `Get-AnkarMem` (Task Manager previously reported ~87 MB / ~148 MB for 1 / 3 tabs; that figure includes the process tree).
- Before A tree included **two** `conhost.exe` (app console + ConPTY).

## After (P1–P6, scrollback default 3000)

| Scenario | ankar WS | ankar Private | tree WS | tree Private |
|---|---:|---:|---:|---:|
| A | 78.2 | 78.4 | 162.9 | 136.3 |
| B | 87.9 | 97.7 | 342.2 | 271.4 |
| C | 111.0 | 104.4 | 111.0 | 104.4 |

Notes:

- After A tree has **one** `conhost` (no extra console; `windows_subsystem = "windows"`).
- Scenario C tree shrinks because the fill commands exit; remaining Private is mostly ankar (3× ~3000-line grids + egui/glow base).
- Goal was ankar Private **&lt; 100 MB** on C: measured **104.4 MB** (≈4 MB over). Dominant cost is egui/glow base (~78 MB idle) plus three full scrollback grids.

## After (scrollback default 2000)

`scrollback_lines` in `%APPDATA%\ankar\config.toml` (default **2000**, hard cap 50_000). Measured with default 2000, three fill tabs (`1..5000` each), idle after fills exited.

| Scenario | ankar WS | ankar Private | tree WS | tree Private |
|---|---:|---:|---:|---:|
| C | 93.7 | 91.9 | 93.7 | 91.9 |

Notes:

- C Private **91.9 MB** (was 104.4 at 3000) — about **12.5 MB** less; under the **&lt; 100 MB** goal.
- Tree equals ankar alone because the `-Command` fill shells exited; grids stay in process memory.

## Experiments (P7)

| Change | Effect on C Private |
|---|---|
| Disable eframe `accesskit` | ~104.1 MB (no meaningful win); **reverted** to keep accessibility |
| `mimalloc` | not tried (needs explicit OK; new C dep) |
| Scrollback default 3000 → 2000 | C Private 104.4 → **91.9 MB** |

## What moved the needle

- Viewport snapshot instead of per-frame full `Grid` clone (P1)
- Scrollback default 3000, then **2000** (P2 / follow-up); configurable via `scrollback_lines`
- Coalesced / visibility-gated repaints (P3)
- Row `LayoutJob` text (P4) — CPU / transient
- Lazy syntect + capped file read + dir cache (P5)
- No release console window (P6)

## After stabilization (07)

Metric: `ankar.exe` alone (not the process tree), Private Bytes and Working Set in MB, read with:

```powershell
Get-Process ankar | Select-Object @{n='PrivateMB';e={[math]::Round($_.PrivateMemorySize64/1MB,1)}}, @{n='WSMB';e={[math]::Round($_.WorkingSet64/1MB,1)}}
```

`cargo build --release`, ~10 s idle before each reading. "Before" is the ≈140 MB Matias saw in Task Manager on `main` at 4f0f2ab.

| Scenario | Before | ankar Private | ankar WS |
|---|---:|---:|---:|
| A: 1 PowerShell tab | ≈140 | 104.4 | 109.8 |
| B: 3 PowerShell tabs | ≈140 | pending | pending |
| C: 3 tabs, scrollback full (`1..5000 \| % { ("linea $_ ") * 8 }`) | — | pending | pending |
| D: B + file viewer with `Cargo.lock` open | — | pending | pending |
| D: B + file viewer closed again | — | pending | pending |
| E: 1 PowerShell + 1 OpenCode tab | — | pending | pending |

Notes:

- A was read 15 s after launch; 15 s later it was 105.1 Private / 116.7 WS. Idle CPU over 10 s was 0.01 s (the 10 fps filter-bar repaint is gone).
- B–E need tabs opened and commands typed inside Ankar; they were not measured in the stabilization session.
- Goal: B < 100 MB Private (ideally C too). A alone is already ≈4.4 MB over it, so B will not meet the goal without further work. The stats panel is not the cause: its loader only runs when the panel is opened.

## Snapshot (estabilizacion, release)

Metric: `ankar.exe` Private MB only (same `Get-Process` line as above). `cargo build --release`, default session, **~10 s idle** before each read. Values below are **release** unless noted.

| Scenario | ankar Private |
|---|---:|
| 1 tab idle | 89.7 |
| 3 tabs idle | not measured |
| 10 tabs idle | not measured |
| Stats panel open | not measured |

Notes:

- 3-tab, 10-tab, and stats-open were not measured in this session (no GUI drive).
- Hidden tabs keep the last screen plus **200** history lines (`b025bc9`; `HIDDEN_SCROLLBACK_TAIL`); older lines stay dropped.
- Debug `ANKAR_MEMLOG=1` (`6a36bbd`): first-frame private **81 → 72** MB after font fallback on demand and a **2048**-px font atlas cap (`2477b35`), `pixels_per_point` 1 — not a release figure.

## Stats page (08)

Metric: same `Get-Process ankar` Private MB line as above. Gate release build; measured 2026-11-25.

| Scenario | ankar Private |
|---|---:|
| Stats closed (5 tabs: junie, copilot, opencode launchers + 2 PowerShell; Matias's restored session) | 116.0 |
| Stats open, range 30 days | not measured |
| Stats closed again | not measured |

Notes:

- Not comparable to the <100 MB goal or section 07's 3-tab method (here: 5 tabs, not 3 PowerShell).
- Open and closed-again were not measured in the stabilization session (GUI driving was blocked in the Cursor sandbox).
- Matias should run the 3-tab method: closed → open 30 days → closed again (~10 s idle before each read). Target: closed-again within 3–5 MB of the first closed reading; closed < 100 MB Private.

## Baseline 2026-12-06 (prompt 42)

Ankar **0.1.2** (build mark **r15**). Release `ankar.exe` only (`PrivateMemorySize64` / `WorkingSet64`), not the process tree. `cargo build --release`, window `--window-size=1280x800` (client 1280×800, `pixels_per_point` 1). Installed config for the run: font 13 px, scrollback 2000, sidebar 311. `check_updates` was set false so this process did not call GitHub, then the file was restored. Tab scenarios used a non-git temp directory. ~30 s idle after the shell count matched, then one reading. Child `powershell.exe` / `OpenConsole.exe` were counted and are not in these numbers.

| Scenario | ankar Private | ankar WS | shells |
|---|---:|---:|---:|
| Home only (no PTY; the auto shell's tab was closed) | 80.5 | 82.7 | 0 |
| 1 PowerShell tab | 83.6 | 79.9 | 1 |
| 3 PowerShell tabs | 96.3 | 85.4 | 3 |
| 10 PowerShell tabs | 141.2 | 100.6 | 10 |
| 3 tabs + Agent usage | 105.4 | 93.2 | 3 |
| 3 tabs + Files + `large.rs` in the viewer | 110.9 | 99.3 | 3 |

Notes:

- 3 tabs are under 100 MB Private. 10 tabs are not (141.2 Private; WS 100.6, so a lot of that private memory was not resident).
- Agent usage: the chart icon was clicked (logical 1097,18). Private went 95.3 → 106.0 at once, then 105.4 after the idle. About +9 MB vs 3 tabs idle. Not verified by eye.
- Files: the Files icon was clicked, then a sidebar row. Private jumped +15.1 MB (96.6 → 111.7) and settled at 110.9. `large.rs` is 294,786 bytes; the viewer reads at most 256 KiB. The jump matches syntect plus the file text. Not verified by eye. Files sidebar before that click was 96.6, the same band as 3 tabs idle.
- Idle CPU is `TotalProcessorTime` over 10 s, on a 16-logical-processor machine. Percent of one core, then of the whole machine: Home focused 0.8% / 0.05% (an earlier Home sample was 6.4% / 0.4% and did not repeat). Home with Ankar not in the foreground: 1.3% / 0.08%. 1 tab focused 0.8% / 0.05% (same on a second sample). 1 tab not in the foreground: 0.6% / 0.04%. That is not a 60 fps spin. Not verified by eye.
- Repaint, from code, not from a frame counter (the log only records focus/size/DPI changes): every frame schedules another after 1 s (`app.rs`). Home adds a 300 ms poll while it is open. The cursor style is `blinking: false`. A visible row requests 100 ms only while that session is Active; an idle prompt is Waiting, so the spinner stays stopped. Stats requests 100 ms only while its loader is still loading.

Binary and crates (same build):

| Item | Value |
|---|---|
| `ankar.exe` | 12,688,384 bytes (12.1 MiB) |
| Installer | not in the repo or the build output |

`cargo tree -e normal --depth 1`: alacritty_terminal 0.26.0, anyhow 1.0.104, dirs 6.0.0, eframe 0.37.0, egui 0.37.0, env_logger 0.11.12, image 0.25.10, jiff 1.0.2, log 0.4.35, notify-rust 4.19.0, polling 3.11.0, rusqlite 0.37.0, serde 1.0.229, serde_json 1.0.154, syntect 5.3.0, toml 0.8.23, windows-sys 0.61.2.

Enabled features (`cargo tree -e features`). Ankar's `Cargo.toml` asks for syntect `default-fancy`, image `png`, notify-rust defaults, and the Win32 features listed there. The unified tree also turns on:

- syntect 5.3.0: bincode, default-fancy, default-syntaxes, default-themes, dump-create, dump-load, fancy-regex, flate2, fnv, html, parsing, plist, plist-load, regex-fancy, regex-syntax, yaml-load, yaml-rust
- image 0.25.10: png, and bmp (not requested in Ankar's `Cargo.toml`)
- notify-rust 4.19.0: default, async, serde, z, zbus
- windows-sys 0.61.2: default, Wdk (Foundation, Storage, FileSystem), and Win32 Foundation, Globalization, Gdi, Dwm, WinHttp, WinSock, Cryptography, FileSystem, Com, Console, DataExchange, ToolHelp, IO, JobObjects, LibraryLoader, Memory, Ole, Pipes, Power, ProcessStatus, Registry, SystemInformation, Threading, WindowsProgramming, HiDpi, Input, KeyboardAndMouse, Shell, WindowsAndMessaging

## After (syntax set dropped once the file is coloured)

Same method as the 2026-12-06 baseline (`--window-size=1280x800`, ~30 s idle, `ankar.exe` Private / WS). The syntax set and theme are loaded on the highlight thread and freed before the coloured lines are kept. `ankar.exe` is still 12,688,384 bytes. Not verified by eye.

| Scenario | Before Private | After Private | After WS |
|---|---:|---:|---:|
| Home only | 80.5 | 80.3 | 83.3 |
| 1 PowerShell tab | 83.6 | 83.4 | 80.0 |
| 3 PowerShell tabs | 96.3 | 95.5 | 83.2 |
| 3 tabs + Files + `large.rs` | 110.9 | 106.4 | 95.4 |

Notes:

- Viewer settled about **4.5 MB** lower (110.9 → 106.4; a first pass was 107.1). Same-run jump was 95.1 → 106.4 (+11.3) versus 96.6 → 110.9 (+14.3) before. A one-tab reading of 91.3 did not repeat (next sample 83.4).
- Home and idle tabs are unchanged. Each file open loads the syntax set again (it is no longer kept for the next file).

## Idle CPU 2026-12-06 (prompt 43)

Same counter as the baseline: `Get-Process` `TotalProcessorTime` over 10 s, 16 logical processors. Percent of one core, then of the machine. Restored session (one PowerShell in this repo), `--window-size=1280x800`. Before is `target\release\ankar.exe` from before this change. After is the release build that waits on the job port. Not verified by eye.

| State | Before | After |
|---|---|---|
| Focused | 0.94% / 0.059% | 1.41% / 0.088% |
| Unfocused | 1.41% / 0.088% | 0% / 0% |
| Minimized | 0% / 0% | 0% / 0% |

The focused after sample was held in the foreground for 14 of 20 half-second checks (141 ms of CPU). That is the git refresh, which still runs every 5 s while the window is focused. Unfocused and minimized were under one scheduler quantum in 10 s (reported 0 ms). A debug build logged 76 frames in the first 10 s (startup tooltips) and 0 frames in the next 10 s. The terminal cursor style is still `blinking: false`, so a focused idle terminal does not pay a blink timer.

## Startup checkpoints 2026-12-06 (prompt 43)

Where the Home-only ~80 MB goes. Debug `ANKAR_MEMLOG=1`, `--window-size=1280x800`. Private MB from `PrivateUsage` (integer). GPU: NVIDIA GeForce RTX 4060. Ankar-dev restored a shell (`first pty` before app init), so this is not the Home-only protocol. "Before" is the full-size window icon; "After" decodes it at 256 px.

| Checkpoint | Before | After |
|---|---:|---:|
| process start | 2 | 2 |
| before icon | 2 | 2 |
| before window | 6 | 2 |
| window / GL context | 70 | 66 |
| fonts loaded | 70 | 66 |
| Home sysinfo | 70 | 66 |
| app init | 74 | 69 |
| first frame | 81 | 77 |
| idle 30 s | 80 | 76 |

Suspects, after the first frame:

| Suspect | Measured |
|---|---|
| Font atlas | 2048×32, fill 0.01, **0.25 MB**. Faces: AnkarIcons, AnkarSymbols, Hack, Inter, InterMedium, egui-icons. No Ubuntu-Light, no emoji. Segoe fallback not loaded. |
| egui textures | 9 textures, **0.26 MB** (the atlas plus eight 18×18 logos) |
| syntect / stats | not loaded |
| Home sysinfo | same private MB as "fonts loaded" |
| Window icon | `ankar-icon.png` is 1024×1024. RGBA is 4 MB, kept on the window icon. |
| Threads | 14 threads at the GL checkpoint, 21 at idle. The 64 MB step is not stacks. |
| Embedded files | fonts and PNGs on disk are under 1 MB together, except the two 1024² PNGs (icon 76 KB, `ankar.png` not decoded at startup) |

The step from "before window" (2 MB) to "GL context" (66 MB) is the glow window on this NVIDIA driver: about **64 MB**. Turning accesskit off was already tried (Experiments, above) and did not move private bytes. No further cut there.

Decoding the window icon at 256 px (shell icons are not shown larger) drops about **4 MB**. Debug idle 80 → 76. Release, same restored session and window size, ~8 s: **87.6 → 83.9** private (WS 81.1 → 77.2). Home-only and 3-tab were not driven again; the icon cost is in the process either way. Not verified by eye. Release `ankar.exe` is 12,701,696 bytes.

## Visual redesign polish (2026-12-08, prompt 45 step 6)

Same `Get-Process` Private / WS line and `TotalProcessorTime` over 10 s (16 logical processors → % of one core, then of the machine) as § baseline 2026-12-06. Binary: release `ankar.exe` under `CARGO_TARGET_DIR` when set (else `target\release`), **12,749,312** bytes for this build. Launched with `--window-size=1280x800`; **not** the controlled Home-only / three fresh PowerShell tabs protocol (restored session, tab count unknown). Not verified by eye.

| Scenario | ankar Private | ankar WS | Idle CPU (10 s) |
|---|---:|---:|---|
| Home only | not measured | not measured | not measured |
| 3 PowerShell tabs idle | not measured | not measured | not measured |
| Restored session (~15 s idle after launch) | 91.4 | 87.7 | 0% / 0% |

Notes:

- Agent could not drive Home-only or open exactly three shells inside Ankar; one opportunistic reading after startup is listed above (comparable band to § baseline **96.3** private for 3 tabs, but not a valid A/B).
- Focused vs unfocused CPU for the 3-tab case was not split.

## Visual redesign polish (2026-12-08, prompt 46 step 6)

Same counters as § baseline 2026-12-06: `Get-Process ankar` Private / WS; idle CPU is `TotalProcessorTime` over **10 s** (16 logical processors → % of one core, then of the machine). `cargo build --release`, `target\release\ankar.exe` **12,727,296** bytes. Isolated `%TEMP%\ankar-*\ankar` config (`check_updates = false`), `--window-size=1280x800`, ~30 s idle before each read. **Ctrl+Shift+W** once after launch for Home-only (0 PTY); fresh profile plus **Ctrl+Shift+T** twice on top of the default shell for three PowerShell tabs. Driving was SendKeys with the window foregrounded; shell counts were not double-checked in Task Manager. Not verified by eye.

| Scenario | ankar Private | ankar WS | Idle CPU (10 s) |
|---|---:|---:|---|
| Home only | 90.5 | 79.5 | 0% / 0% |
| 3 PowerShell tabs idle | 94.5 | 83.4 | 0.62% / 0.039% |

Notes:

- Vs § baseline 2026-12-06: Home **80.5** → **90.5** private (+10 MB band; extra chrome/state vs strict Home protocol). 3 tabs **96.3** → **94.5** (−1.8 MB). Vs prompt 45 step 6 opportunistic reading (**91.4** private, 0% CPU): three-tab private is in the same band.
- Focused vs unfocused CPU was not split for this pass.

## Sidebar rebuild (2026-12-09, prompt 48 step 6)

Same counters as § baseline 2026-12-06: `Get-Process ankar` Private / WS. `cargo build --release`, `target\release\ankar.exe` **12,727,296** bytes. Isolated `%TEMP%\ankar-p48-ram\Roaming\ankar` config (`check_updates = false` via `$env:APPDATA`), `--window-size=1280x800`, **~30 s** idle before each read. Three PowerShell tabs: default shell plus **Ctrl+Shift+T** twice (SendKeys with the window foregrounded; shell count not verified in Task Manager). Not verified by eye.

| Scenario | ankar Private | ankar WS |
|---|---:|---:|
| 3 PowerShell tabs idle | 91.1 | 79.9 |

Notes:

- Under the **&lt; 100 MB** Private goal for 3 tabs (vs § baseline **96.3** and prompt 46 **94.5**).
- Home-only and split focused/unfocused CPU were not re-measured in this pass.

## Prompt 50 (2026-12-09, step 7)

Reported **113.0** Private / **93.0** WS as "1 tab". That run set `APPDATA` to a temp folder. `dirs::config_dir` uses the roaming known folder and ignores `APPDATA`, so the process loaded the real `sessions.json`. Not a 1-tab figure. See § Prompt 52. Three tabs were not measured (`SendKeys` denied).

## Idle CPU 2026-12-09 (prompt 44)

Same counter as § Idle CPU 2026-12-06: `Get-Process` `TotalProcessorTime` over 10 s, 16 logical processors, percent of one core then of the machine. Release `ankar.exe`, `--window-size=1280x800`, isolated APPDATA (`check_updates = false`), one shell in this repo. After: the window was the foreground window (`GetForegroundWindow`). Before is the prompt 43 focused sample (the 5 s poll); that binary was replaced by this build, so it was not sampled again. Not verified by eye.

| State | Before (5 s poll) | After (directory watch) |
|---|---|---|
| Focused | 1.41% / 0.088% | 0.16% / 0.01% |

After was 15.625 ms in 10 s (0.16% of one core), under the 0.3% target. A focused sample before the watcher dropped `git status`'s own index rewrite was about 30% of one core (one extra status in the window).

## Prompt 51 (2026-12-10, step 9)

No isolated 3-tab reading (`SendKeys` unverified). The **131.8** Private / **98.5** WS sample was the same known-folder session as § Prompt 50, not a fresh shell. Superseded by § Prompt 52.

## Prompt 52 (2026-12-10, step 7)

`Get-Process ankar` Private / WS, `ankar.exe` only. Release binary **13,221,376** bytes under `CARGO_TARGET_DIR`. `ANKAR_CONFIG_DIR` = a temp `ankar` folder (`check_updates = false`, no `sessions.json`; migration set font **12** px, scrollback 2000). `--window-size=1280x800`, `pixels_per_point` 1, non-git cwd. `--demo-tabs N` opens N PowerShell tabs and does not restore or save sessions. ~32 s after launch, one read. Child `powershell.exe` / `OpenConsole.exe` matched N and are not in these numbers. Not verified by eye. Idle CPU not sampled.

| Scenario | ankar Private | ankar WS | shells |
|---|---:|---:|---:|
| 1 PowerShell tab | 83.3 | 79.3 | 1 |
| 3 PowerShell tabs idle | 92.3 | 82.1 | 3 |

Notes:

- Under the **&lt; 100 MB** Private goal (prompt 48 was **91.1** / **79.9** at font 13). 1 tab matches § baseline **83.6**.
- Idle path does not hold the suspects: font bytes stay names-only unless the face is not Hack; settings preview, keymap, and syntect load when that UI or a file opens; screenshot pixels exist only for `--screenshot`; motion is scalars. No separate disable-build: 1-tab private is within 0.3 MB of the December 6 baseline, so nothing in that list is a resident +20 MB.
- A same-binary launch without `ANKAR_CONFIG_DIR` restored the real session (many shells) and read about **131** Private. That is the prompt 50/51 band.

## Prompt 57 (2026-12-16, step 3)

Same counters and method as § Prompt 52: `Get-Process -Id <pid>` Private / WS of `ankar.exe` only. Release `target\release\ankar.exe` **13,250,048** bytes (build mark r15). Fresh `ANKAR_CONFIG_DIR` temp folder (`check_updates = false`; migration set font 12, scrollback 2000), `--window-size=1280x800`, `--demo-tabs N`, ~32 s after launch (10 s later for a second read). Child `powershell.exe` / `OpenConsole.exe` counts matched N and are not in these numbers. Not verified by eye.

| Scenario | ankar Private | ankar WS | shells |
|---|---:|---:|---:|
| 1 PowerShell tab idle | 83.1 | 79.0 | 1 |
| 3 PowerShell tabs idle (t+32 s) | 93.9 | 82.4 | 3 |
| 3 PowerShell tabs idle (t+42 s) | 96.0 | 84.4 | 3 |

Notes:

- 3 tabs **93.9 MB** Private at t+32 s (96.0 at t+42 s), under the **100 MB** goal; 1 tab 83.1 matches § Prompt 52's 83.3. No refactor needed.
- One earlier reading on a reused config dir showed 134.9 MB with 1 shell; it did not repeat (same dir 82.5 at t+32 s, 84.2 at t+42 s; fresh dir 83.1). Treated as a first-run outlier, cause not found.
- Idle CPU and suspects not re-measured; nothing over the goal to explain.

## v0.3.0 (2026-12-25, prompt 99)

No ~50 MB Rust-side regression exists. Prompt 98's **141.9 MB** Private (and Prompt 57's **134.9 MB** "first-run outlier") are **NVIDIA's OpenGL shader compiler (`nvgpucomp64.dll`)** retaining ~50 MB of private heap on a cold shader-cache miss (first launch of a new build/path, or a fresh sandbox session whose `%LOCALAPPDATA%` starts empty). Controlled isolated portable runs (`portable.txt`, `check_updates = false`, `config_version = 3`, identical 69 loaded modules):

| Scenario | ankar Private | ankar WS | Idle CPU |
|---|---:|---:|---:|
| Cold launch #1 (1 tab) | 129.4–131.2 | 134.7–134.9 | 0% |
| Cold launch #1 (3 tabs) | 145.4 | 142.3 | 0% |
| Warm launch #2 (1 tab) | 80.0–80.4 | 80.4–80.6 | 0% |
| Warm launch #3 (3 tabs) | **91.6** | **84.0** | **0%** |

Warm 3-tab Private (**91.6 MB**) is **8.4 MB under the `<100 MB` target**, matching Prompt 48 (`91.1 MB`) and Prompt 52 (`92.3 MB`).

## v0.4.0 (2026-12-26, prompt 104)

Isolated portable 3-tab run on `4d5cd4f` (10 s settle + 5 s idle):

| Scenario | ankar Private | ankar WS | Idle CPU (5 s) |
|---|---:|---:|---:|
| Cold 3-tab launch #1 | 129.9 | 144.2 | 0% (`0.000s` delta) |
| Warm 3-tab launch #2 | **75.7** | **76.5** | **0% (`0.000s` delta)** |
