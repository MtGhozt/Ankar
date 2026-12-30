# Changelog

## [Unreleased]

## 0.4.3 — 2026-12-30

- **Preview & dialogs:** Tightened Quick Peek code card line spacing using a single layout job and switched the external URL confirmation dialog to the standard modal frame and pill buttons.
- **Voice controls:** Moved the Mic and Headset voice buttons from the bottom-right terminal overlay into the top tab bar beside the agent usage icons so they never overlap terminal status lines.
- **Sessions:** Reset agent tab titles and saved resume arguments immediately when submitting `/new` or `/clear`, instead of waiting for background session rechecks.

## 0.4.2 — 2026-12-29

- **Home:** Long project/session card titles and subtitles ellipsize cleanly inside card bounds and clamp card widths in narrow viewports.
- **Sessions:** Command-launched agent tabs keep their saved launch args synced to the active session ID (and upgrade stale `sessions.json` entries on restore) so reopening Ankar resumes the current conversation instead of starting a blank one; live `/new` tracking now clears stale OSC 7501 titles on session switch, detects Kitty and numpad Enter submits, tolerates whole-second DB timestamps, handles extra Enters in multi-tab projects, and extends bounded rechecks (+2 s / +5 s / +12 s) with guarded cancellation.
- **Voice controls:** Discreet bottom-right floating pill on Antigravity (Mic `F5` record prompt + Headset `/voice` voice chat) and Claude Code (Mic `/voice` voice input) panes with mode-aware PTY encoding (legacy VT, Kitty, `win32-input-mode`), localized EN/ES tooltips, preserved terminal focus, and zero extra RAM.
- **Preview (Quick Peek & Image Preview):** Floating non-focus-stealing hover card for file paths (code snippet centered on `:line`) and `.png` files / clipboard `image/png` attachments (downscaled thumbnail, decoded off-thread and freed immediately on unhover; immediate with `Ctrl` or after 300 ms plain hover).

## 0.4.1 — 2026-12-29

- **Sidebar:** Pinned sessions stay inside their project (sorted first, red left accent bar + red pin marker; removed the separate Pinned section and deprecated `show_pinned_section`).
- **Tab bar:** Subtle project subtitle below each tab title (omitted when identical to the title) and a faint 1 px hairline divider between tabs of different projects.
- **File viewer:** Binary file type detection (magic bytes, extension, image dimensions, file size), inline PNG preview (decoded off-thread, 16 MB / 2048 px cap, freed on close), metadata card with Open/Reveal actions for other binaries, and localized viewer menu.
- **Files:** Fixed `Reveal in Explorer` and default-app opening falling back to Documents/OneDrive on forward-slash (`/`) or `\\?\` Windows paths.

## 0.4.0 — 2026-12-26

- **Shell integration (OSC 133):** Parses `OSC 133` `A/B/C/D[;exit_code]` with bounded per-pane command marks (200 cap), opt-in interactive PowerShell runtime hook (preserves `$?`/`$LASTEXITCODE`, never touches `$PROFILE` or agent launchers), `Ctrl+Shift+Up`/`Down` command navigation, `Ctrl+K` "Copy last command output" (disabled on alt-screen), subtle 2 px left-gutter marks (gray for 0/unknown, muted amber for non-zero), and Settings -> Terminal toggle.
- **Keyboard & input:** Complete Kitty keyboard protocol flag stack (`CSI >/</=/? u`, progressive enhancement flags 1/2/4/8/16, fixed vendored `push_keyboard_mode` overflow bug, keeps `win32-input-mode` precedence), real IME `Preedit`/`Commit` handling with minimal inline preedit box, Windows `AltGr`/dead-key recovery via `ToUnicodeEx` (Spanish/LatAm `@`, `ñ`, `á`, `\`, `{}` without triggering shortcuts), numpad identity (`DECKPAM`, Kitty, `win32-input-mode`), and left/right modifier bits. Fixed `Ctrl+Shift+C`/`V` under Kitty mode, non-win32 numpad/`AltGr` double-echo, alt-screen wheel 3× double-scaling, mouse-report leaks on `Ctrl+Wheel`/horizontal wheel, and `*Left`/`*Right` modifier rebinding.
- **Startup, sessions & workspace:** Asynchronous ConPTY spawn off the UI thread (clean placeholder + safe close-while-starting cleanup), async exited-pane Enter restart with live config, live `cursor_shape` sync, exclusive-claim sibling session exclusion for multi-tab `agy`/Junie in the same project, deferred restored `resumed_session_id` propagation, split-pane per-leaf persistence and focus remap, `AfterCurrent` pinned-prefix clamping, `Ctrl+Tab` `MostRecent` tracking by `tab.id`, consistent `new_tab_directory` & `runnable_profile` resolution, CLI path sanitization for Explorer drive roots (`C:\`), positional `.png` launch path parsing, and fallback shell resolution on clean-slate startup.
- **Settings, UI & installer:** Wired `bell` (Off / Visual flash / Sound `MessageBeep`), `startup_directory = LastUsed`, `collapsed_groups` sync, and deprecated `auto_archive_idle`; fixed `Reset section` across all 7 categories, per-frame `config.toml` write on `StartupDirectory::Custom`, corrupt `config.toml` write guards, `viewer_font_size` scaling for highlighted files and scrollback, disabled/hidden launchers across all 5 surfaces (zero dead gap above Archived), auto-closing full-page Settings on tab switch/create, Home guards on terminal shortcuts, portable-mode Updates disablement, custom editor `CREATE_BREAKAWAY_FROM_JOB`, and NSIS `.onInit` premature-kill removal, Desktop/Explorer component persistence, and `Run` uninstall cleanup.
- **Tests:** 551 passing tests (555 total with 4 `#[ignore]` tests), including a full headless E2E interaction suite covering terminal input, wheel/mouse reporting, OSC 133, async spawn teardown, sidebar/viewer/changes panels, idle CPU, multi-tab session tracking, usage popover focus, and config/palette invariants.

## 0.3.0 — 2026-12-25

- **Settings:** Wired terminal (`copy_on_select`, `right_click`, `word_separators`), files/viewer (`show_hidden_files`, `show_line_numbers`, `word_wrap`, `open_files_in` with `files_custom_editor`, dark-only `syntax_theme`), and notification (`in_app_toasts`, `toast_duration_secs`) options; removed dead `auto_archive_idle` and `Ignore pattern` controls and added `new_tab_custom_path` input when `new_tab_directory = custom`.
- **Projects:** Group Windows project paths case-insensitively (normalizing `/` vs `\` and trailing `\`, keeping on-disk casing for display) so lowercase `cd` keeps tabs and Previous history in one project.
- **Sessions:** Follow each agent's current session across `/new`, `/clear`, and `/resume` (OSC 7501, Copilot `inuse.<pid>.lock`, or unambiguous single-tab folder history), persist the active id in `sessions.json`, update tab/row titles live (keeping hand-typed names), reset turn markers, and move old sessions back to **Previous**. Added win32-input-mode Enter submit detection, +2 s/+5 s post-turn re-checks, microsecond/SQLite timestamp parsing, and cleanup for stale pre-prompt-95 resumed `custom_title`.
- **Sidebar:** Open project-tree sessions show their agent logo between the status dot and title; expanded projects add a lazy **Previous** / **Anteriores** list (OpenCode, Copilot, Junie, Antigravity) with 5-then-all expansion and one-click resume using validated ids and explicit `Tab::agent` metadata. Working dots animate with a gentle 1.2 s wave while visible, focused, not minimized, and motion is allowed (0% idle CPU otherwise).
- **Palette:** Fixed Ctrl+K opening tiny/jumping size, aligned search icon and text, made whole rows clickable without text-selection cursors, kept arrow selection scrolled into view, and stopped a still mouse from overriding arrows. Lists every command from `shortcuts.rs` (with user overrides), runs through the shared dispatcher with pane focus restored, dims disabled items, searches words in any order in EN/ES, and labels `Ctrl+Shift+W` as "Close pane" / "Cerrar panel" (matching `split`, `unsplit`, `dividir`) when the active tab is split.
- **Usage:** Moved running-agent limit icons to the right side of the top tab bar (coloured green/yellow/red from `agy usage --json` and `copilot --headless --stdio` `account.getQuota`), with a click popover below showing buckets and local 7-day models.
- **Stats:** Reads local metadata tokens from Antigravity, Copilot CLI, Claude Code, and Junie alongside OpenCode; colours day/model/AGENTS bars per agent with origin logos and a wrapping provider legend; expands model "N more" in place; localizes remaining strings EN/ES; and resets agent report state when the Windows agent PID exits or changes.
- **Terminal:** Fixed `0xc0000008` (`STATUS_INVALID_HANDLE`) during ConPTY teardown by giving `ChildExitWatcher` sole ownership of the child handle and closing the leaked `hThread`.
- **Terminal:** Mouse wheel now scrolls only the pane under the pointer (or actively being dragged for selection), without scrolling from the sidebar/viewer/popovers or stealing focus.
- **Terminal:** OSC 8 hyperlinks open on Ctrl+Click and appear in hint mode (HTTP(S) and local files). Hint mode (`Ctrl+Shift+Space`) labels visible URLs, paths (`path:line[:col]`), git hashes, and IPv4s; ignores numeric/version-like tokens and bare relative word pairs; uses high-contrast labels; and dispatches after egui's input lock is released to prevent UI freezes.
- **Terminal:** Scrollback search (`Ctrl+Shift+F`) adds a regex toggle (`.*`, literal default), aligns controls in a compact 28 px bar, keeps the current match (or nearest) when toggling `Aa` / `.*`, and localizes `"0 matches"` (`"0 resultados"`).
- **Terminal:** The grid starts flush with the top of its pane again (first-row pills stay one cell tall). Ctrl+C no longer sends `^C` after copying; Escape, Tab, and Ctrl keys work in Win32 input-mode TUIs; Alt+Tab stays out of the PTY; lone Ctrl/Alt never clear selection or type `@`; and key releases follow their own press.
- **Viewer:** Fixed file scrolling (stopped pinning scroll offset to 0 every frame). Viewer splits only its focused terminal pane (stacked below when narrow), stays independent of Changes/Stats/Settings, and Ctrl+K scrollback opens at the newest line and returns to the end on reopen.
- **Agents:** Copilot CLI, OpenCode, and Junie blocked on permission, question, or auth show red "Needs you" with a specific EN/ES toast; finished turns show neutral "Done"; Junie's OSC `9;4;4` approval pause counts as needs-you. `Ctrl+Shift+U` and Ctrl+K jump to the next waiting agent; unseen turns stay highlighted and show last-turn duration.
- **Close:** Closing or archiving a running pane/tab, or quitting Ankar with running sessions, asks for confirmation (`confirm_close_running`, `warn_quit_running`) with distinct wording for working/needs-you/unknown agents; reported-idle agents close directly; answers `OSC 7501;?` probe with `AGY_CLI_OSC7501=on`.
- **Update:** Clicking the update pill opens a centered release-notes screen with plain markdown rendering, progress bar, and Install & restart. The pill uses neutral black with a `#262626` border.
- **Launchers:** Antigravity runs and is detected as `agy` (existing configs migrate once).
- **Shortcuts:** Holding a shortcut that opens, closes, splits, or toggles runs it once; tab/pane cycling and font zoom still repeat.
- **Shells:** New tabs read the current System/User Windows registry environment, including PATH, and preserve Windows logon variables so `cargo`/`cl.exe` builds work inside Ankar.

## 0.2.3 — 2026-12-22

- **Terminal:** Supports Windows `win32-input-mode` (DECSET 9001), including modified keys and composed text.
- **Shells:** New shells use the merged System/User Windows registry environment, with parent-terminal variables removed.
- **Terminal:** Paste a screenshot to insert a temporary PNG path, including `/mnt/...` paths in WSL. Text and copied files still take priority. Startup removes clips older than 24 hours.
- **Dot matrix:** Individual dots glide, split and merge when switching Sessions/Files or changing footer status. Reduced animations switches words instantly.
- **Shells:** Clicking WSL in the new-tab menu or command palette opens a WSL tab again (it silently failed to start).
- **Tab bar:** Inline rename widens the tab and edits the name in place, without the dark box that clipped the first letters. The text and caret now sit centred inside the pill.
- **Dot matrix:** Morphs take 550 ms with ease-in-out. Clicking Sessions/Files again mid-morph reverses the dots in place instead of snapping.
- **Notifications:** When an agent finishes while Ankar is in the background, the taskbar button flashes until you return (follows the Windows notifications setting).
- **Portable:** A `portable.txt` next to `ankar.exe` keeps config and sessions in a `data` folder beside it and turns off the update check and Update & Restart. Releases include `Ankar-Portable-<version>.zip`.

## 0.2.2 — 2026-12-20

- **Agents:** Junie and GitHub Copilot CLI show as "Junie" / "Copilot" and post "finished working" (inbox, toast) like OpenCode. Copilot's working state comes from its OSC 9;4 progress; Junie's from its own OSC 7501 state reports.
- **Agents:** Short agent replies in a background tab now toast (the long-job threshold no longer gates "agent waiting"); empty Enters post nothing. Copilot no longer sits in Working after it replies.
- **Settings:** Spanish rows no longer cut off at the right edge (startup / new-tab directory, terminal bell, open logs). Shorter Spanish labels; the bell row is now "Terminal bell" / "Aviso del terminal" with Off / Flash / Sound and says it is not a notification.
- **Stability:** a few rare panics (screenshot capture, syntax theme load, a poisoned log lock) now fail safely.
- **Command Palette:** Enter now runs the highlighted match after typing a filter that shrinks the list (it used to do nothing when the old selection was past the end).
- **Idle CPU:** session ages, the Home clock and the Working spinner no longer repaint while Ankar is unfocused; ages over a minute tick once a minute, and the spinner stays still with reduced motion. The sidebar width cap is now 420 px.
- **Faster startup:** the window no longer waits for `wsl.exe -l -q`; WSL distros join the shell list a moment later. A WSL default shell or restored WSL session still opens as WSL.
- **No more stalls on slow folders:** the footer folder picker and the Files tree list folders in the background and show "…" until the listing lands.
- **Micro-animations:** sidebar Working dots pull into one dot (or split back out) on a status change, and the footer status word morphs between states. The active tab pill slides between Home and tabs; tab, **+** and bar icon hovers fade in over 100 ms. Popups rise into place as one piece, so the border no longer squishes while they open. All of them snap with reduced motion and stop repainting when they finish.

## 0.2.1 — 2026-12-16

- **Sidebar:** Projects tree (folder rows, nested sessions); Sessions/Files title morphs between the two words.
- **Notifications:** inbox popup; agent finished always adds an entry; Windows toasts show as Ankar (installer AUMID).
- **Usage:** range selector starts with **Today** (local midnight).
- **Settings:** separate search boxes for settings and shortcuts; focus and centering fixes.
- **Folder picker:** no flicker while open; **Open here** no longer lights a second row behind the selection.

## 0.2.0 — 2026-12-11

- **Settings header:** Appearance (and every Settings page) keeps title / subtitle / Reset / close **X** in a fixed band; the rows scroll in a clipped rect below (`--scroll` for shots).
- **Updates & About:** same row layout as other pages (toggle, check-now pill + status subtitle, version mono value, config Open / View pills, log level select + Open log folder, red Reset all); select popups use full-width rows with a check mark (no gray selected pill).
- **Tabs:** short titles like **Matias** no longer ellipsize; pills hug content (left-aligned) up to 220 px.
- **Polish 52:** session row context menu (sidebar and Home) is a fixed-width popup at the pointer; Settings closes via Home tab, **X**, or **Esc**; **+** profiles menu anchors under the button and dismisses on outside click or **Esc**; agent tabs revert when the child exits; group/tab close applies on press. Spanish/English settings strings; distinct on/off toggles; smaller nav segments and keyboard key caps; compact searchable terminal font picker (`term_fonts`). Sidebar filters show all labels or all marks together; Sessions/Files title morph; stats badge spacing; cog settings icon. Tab focus ring on keyboard nav only; narrower tabs (96–220 px) with visible monochrome logos on the selected pill; Git Bash profile when installed. RAM 3-tab private under 100 MB with `ANKAR_CONFIG_DIR` (see `docs/ram.md`).
- **Black chrome (prompt 50):** controls at rest are black with a 1 px `#262626` outline; `#181818` only on hover or selection. Settings use shared outline controls (`settings_controls`); context menus and popups match; Home pinned/recent cards and launcher pills follow the grid; short ease-out motion (~120–250 ms) repaints only while animating.
- File viewer: `file:line` jumps scroll the target line to about one-third down the pane.
- Git footer/sidebar facts update when the work tree or `.git` changes instead of polling every five seconds.
- Terminal cursor blinks while the focused pane is active; **Settings → General → Cursor blink** (solid when idle).
- Tab bar shows keyboard focus rings on tabs and chrome controls.
- File viewer receives keyboard focus so scrolling and shortcuts work without an extra click.
- **Sidebar & title bar (prompt 49):** sidebar column is pure black with no divider lines under the SESSIONS/FILES title or above launchers/Archived; measured dot-matrix view title; round panel hide/show toggle; Archived uses an archive icon; filter pills show the same status marks as session rows. When the sidebar is hidden, a matching round **Show sidebar** control sits beside dot-matrix **ANKAR** in the title bar. Tab pills are wider (140–220 px by title).
- **Sidebar (prompt 48):** flush column with Sessions/Files + hide, full-width New session pill and folder picker, ~20 px logos, `2m · working` subtitles, hover pin/archive, launcher pills with names, Archived drawer. Headless layout guard measures the sidebar panel rect (220/280/340). Files-from-Home opens the viewer on the last terminal tab; inbox bell redrawn.
- **Chrome layout (prompt 47):** sidebar filter pills and project headers use normal UI type; measured dot-matrix **SESSIONS** header; coloured launcher logos; centred row hover actions. Title bar: cluster-sized track, larger tabs, ellipsis + marquee, vector settings/stats/inbox icons (16 px, 1.5 px strokes). Settings header stack and visible off-state toggles. Headless `layout_guard` catches panel overflow and overlapping galleys.
- **New look:** Nothing-style tokens across remaining chrome — Settings (outline tab pills, uppercase section labels), command palette (uppercase groups), file viewer header, changes pane (pill Commit, uppercase section title, focus rings on header icons), multiline-paste and update popovers (`#111` cards, 14 px radius, pill actions). Keyboard focus ring is white **1.5 px** (`ui_theme::FOCUS_STROKE`).
- **Chrome polish:** Centered title pills in a `#111` track; dot-matrix title-bar icons; sidebar mockup layout (wrapping filter pills, static working dots, launcher dot-glyphs without badge rings); shell footer dot-matrix status words; agent-usage and stats dotted bars; terminal drag-and-drop overlay shows the pending action. `docs/harness/DESIGN.md` documents pills, sidebar rows, glyphs, and status words.
- Multiline paste no longer asks first: `confirm_multiline_paste` is off by default (Settings → General toggle, EN/ES); the dialog now opens with no focus ring until Tab/arrows.
- Paste: copied Explorer files (no text) paste as quoted full paths; dragging files from Explorer onto a terminal pane pastes the same path list into the pane under the pointer (or the focused pane).

## 0.1.3

QoL and accessibility (0.1.3):

- Home prompt row spacing aligned with the fastfetch block above it.
- Agent usage: vector × close (tooltip **Close (Esc)**); skeleton KPIs, charts, and tables while data loads.
- UI language: agent-usage chart section titles and table headers follow English / Español (not fixed English).
- Terminal font size: **Ctrl+=** / **Ctrl+-** / **Ctrl+0** and **Ctrl+wheel**, 8–32 px Hack, debounced save to `config.toml`.
- Window outer position, inner size, scale, and maximized flag restore from `window.json` on exit; off-screen rects open centered on the primary monitor.
- Icon-only chrome tooltips name the action and chord when one exists (EN/ES). Settings, palette, multiline-paste confirm, and update popover: **Tab** focus ring, **Enter** activates, **Esc** closes; **Tab** in a focused terminal still goes to the shell.
- Sessions sidebar: **Archived** opens a slide-up drawer over the list (150 ms ease-out); header shows the count; chevron or **Esc** closes; restore or delete rows; empty state when none.
- Thin floating scroll bars in the sidebar, settings, and agent-usage panes (4 px, wider on hover, dim when idle); terminal scrollback unchanged.
- Agent usage **When they work** heatmap: square cells scale with pane width (10–26 px) so narrow layouts stay readable.

Performance and terminal links:

- Idle: unfocused or minimized windows use about **0%** CPU (no once-per-second wake for polling).
- Window icon decoded at **256 px** at startup (~**4 MB** less private memory than the 1024 px PNG).
- Ctrl+Click treats quoted paths with spaces as file links.
- File viewer: `file:line` jumps scroll to the line with a subtler gray highlight that fades over ~1.5 s.
- External links: leave-Ankar confirmation only for deceptive hosts (punycode, IP, credentials, non-ASCII); normal `https` opens directly.

## 0.1.2

- Fixed: installer could wipe the user PATH when it was longer than 1024 characters.
- Security: multiline paste confirmation and paste sanitization; OSC 52 read denied and writes capped;
  Ctrl+Click limited to `http`/`https` and existing local files; OSC/window titles sanitized; spawn
  paths and launcher commands quoted so folder names cannot chain shell commands; broken `config.toml`
  left on disk with defaults plus an in-app error toast.
- Updates: optional GitHub latest-release check (daily throttle, **Check for updates now**, Settings
  `check_updates`); **Update & Restart** downloads the release installer and `SHA256SUMS.txt`,
  verifies SHA-256, runs silent `/S /RELAUNCH`, and cleans `%TEMP%\ankar-update` on startup.
- CLI: `ankar`, `ankar .`, and `ankar <path>` open or focus the initial tab in that directory (files
  use the parent; `\\?\` stripped); invalid paths are logged and ignored; pinned tabs untouched.
  `--version`/`-V` and `--help`/`-h` attach the parent console in release builds, print, and exit 0.
- Release profile: `opt-level` 3, thin LTO, single codegen unit, strip symbols, panic abort; LICENSE
  copyright Matias B (MtGhozt).
- Installer: NSIS MUI2 per-user wizard (English / Español) with Welcome, License, Components,
  directory, install, and Finish; optional PATH, desktop shortcut, and Explorer **Open in Ankar**;
  default `$LOCALAPPDATA\Ankar`; silent `/S`; uninstall leaves `%APPDATA%\ankar` data in place.
- `scripts\build-dist.cmd` builds release and writes `dist\Ankar-Setup-<version>.exe` plus
  `dist\SHA256SUMS.txt`.

## 0.1.1

- Home tab: permanent "Home" chip before pinned tabs (no close, drag, or archive); fastfetch-style
  local page top-left (Braille dragon, system rows with memory/disk %, ANSI swatches, ↻ refresh).
  No ConPTY on paint; prompt Enter runs a command in a new default-profile tab or opens an empty tab
  on a blank line. Not in `sessions.json`. Closing the last terminal tab focuses Home; a new
  workspace still starts one shell.
- UI polish: Home prompt baseline lines up with the `user@host:~$` label; 5 px terminal top padding
  uses the plain background (cell colours do not paint into it); agent-usage range pills
  (`All`, 90 days, 30 days, 7 days) stay on one row; vector settings gear in the title bar;
  settings clickable controls show the pointing-hand cursor.
- Settings & shortcuts: title-bar vector gear or Ctrl+,. Shortcuts list plus General (UI language
  English / Español, saved as `language` in config.toml; missing key defaults to Español on Spanish
  Windows locale, else English; default shell, Hack font size, open `%APPDATA%\ankar\config.toml` in
  Explorer or Ankar viewer). Sidebar, tabs, settings, palette, search, files, and most agent-usage
  chrome follow the language; chart section titles (models, tokens by day, heatmap) stay English. Esc
  or click outside closes.
- Command palette: Ctrl+K in addition to Ctrl+Shift+K; both consumed by Ankar (not forwarded as ^K).
  Ctrl+, consumed before the PTY.
- Agent usage (Ctrl+Shift+I or tab-bar chart icon) opens the same right-hand pane on Home, not only
  on terminal tabs.
- Stats: refresh control beside the date-range subtitle; MODELS and AGENTS bars end before the
  numeric columns; agents with no token usage draw no bar.
- Pane zoom: Ctrl+Shift+Z and the palette action do nothing on Home or a single-pane tab; the ZOOM
  chip appears only when the focused tab has more than one pane.
- Installer: NSIS uninstall pages before language selection.
- WSL spawn and footer `cd`: Windows paths like `C:\foo` become `/mnt/c/foo`; PowerShell, cmd,
  and launchers keep the Windows path; UNC and non-drive paths unchanged.
- Scrollback search (Ctrl+Shift+F) on the focused pane; Files sidebar chord is Ctrl+Shift+O.
- Ctrl+Click: open `http(s)` URLs in the browser or existing `file:line` paths in the viewer
  (Ctrl shows pointer and underline; path/URL limits apply).
- Pane zoom (Ctrl+Shift+Z): focused split fills the tab until ZOOM chip, split, focus, or close.
- Tab double-click rename; drag reorder within pinned or unpinned groups; custom titles persist.

## 0.1.0

- Windows terminal on ConPTY and alacritty_terminal: 256/truecolor, box drawing, mouse, resize debounce, zoom, copy/paste, vendored ConPTY for OSC colour queries.
- Tabs with splits, pin/archive, session restore, launcher profiles, status from agents and child processes, notifications inbox.
- Sidebar: sessions by project, search and filters, files tree with spawn actions; file viewer and changes pane with git commit/push/PR.
- Shell footer: cwd picker, branch switch, git change counts; chromeless window, command palette, local usage stats panel.
- No accounts, no telemetry, no network; config and logs under `%APPDATA%\ankar`.