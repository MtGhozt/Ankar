# Architecture

One process, one window, egui immediate mode. Every frame `AnkarApp::ui` (`src/app.rs`) rebuilds
the UI from state; the tab strip, caption buttons, and edge resize live in `src/tab_bar.rs`.
`main` parses
`ankar [PATH]`, `--version`, and `--help` with `std::env::args_os`. A valid directory is passed
into `AnkarApp::new`: it is the first shell when nothing was saved, or one extra focused tab
after pinned and other saved tabs are restored.

## Threads

| Thread | Owner | Job |
|---|---|---|
| UI | eframe | `AnkarApp::ui`: input, layout, painting; must never block |
| `ankar-pty-<id>` loop | alacritty `EventLoop` | reads ConPTY through `OscTap`, feeds `Term` |
| `ankar-pty-<id>` events | `TerminalSession::spawn` | answers queries (`PtyWrite`, colours, size), flags bell/exit/output |
| file load | `FileViewer::open_path` | read capped file, syntect highlight, send `LoadResult` |
| `ankar-git` | `git_watch::GitWatch` | one thread per open repo: `ReadDirectoryChangesW` on the work tree and `.git`; debounced git status off the UI thread; 60 s focused fallback; repaint only when the result changes |
| `ankar-procs` | `procs::ensure_watcher` | job completion port; one Toolhelp snapshot when a shell child starts or exits |
| `ankar-git-diff` | `ChangesPane::ensure_diffs` | one `git diff HEAD -- <file>` per file while the pane is open |
| `ankar-git-job` | `ChangesPane::start` | commit, push, open PR URL, revert, discard all |
| screenshot callback | egui | colour check read-back, logs and sets a flag |
| `ankar-stats` | `stats::loader` | stats snapshot (`compute` on a background thread) |
| `ankar-restore` | `AnkarApp::pump_deferred_sessions` | spawns deferred restored panes after the first frame |
| `ankar-spawn-<id>` | `Workspace` | asynchronous ConPTY spawn off the UI thread (`SpawnOutcome` boxed `TerminalSession` or error) |
| `dir-picker-list` | `DirPicker` | background directory listing for the footer/sidebar folder picker |
| `wsl-profiles` | `Workspace::poll_profiles` | enumerates WSL distros off the UI thread at startup |
| `ankar-update` | `update::UpdateState` | HTTPS GET of the GitHub latest-release API (10 s); a second thread downloads the installer |
| unnamed | `handoff_conpty_teardown` | ConPTY teardown worker (`conpty_teardown_worker`) |
| unnamed | `stats::panel` | private-bytes sample (`private_bytes_mb`, console-host count) while the stats pane is open |

No host-pid list. `conpty_teardown_worker` sends shutdown, then joins the PTY thread (2 s cap) so that thread's `Pty` drop calls `ClosePseudoConsole` while the output reader is still alive. `procs::arm_child_job` keeps a process job that kills anything left on exit; explorer and the update installer break away so they outlive Ankar.

Shared state between threads is `Arc<Mutex<..>>` / atomics owned by `TerminalSession` (cwd,
agent info, last output time, exit code, clipboard, window size).

## Terminal data flow

```
ConPTY bytes -> OscTap::reader (osc.rs scanner: OSC 7501 agent state, OSC 7 / 9;9 cwd,
             -> alacritty Term   OSC 9/777 notices, OSC 12 log, CSI >q XTVERSION, query log)
Term events  -> event thread -> replies written back to the PTY (logged at debug)
UI frame     -> TerminalView::show -> session.resize -> session.sync (snapshot) -> paint_grid
Shell spawn  -> fresh clean env -> ConPTY lpEnvironment (does not inherit Ankar's parent env)
```

- OSC 7501 keeps `blocked` and its permission/question/auth kind distinct from idle; OSC `9;4`
  preserves busy, stopped, and paused so status can recognize agent waits for input.
- OSC 133 (`A/B/C/D[;exit_code]`) is parsed in `osc.rs` with bounded per-pane command marks (200 cap)
  for `Ctrl+Shift+Up`/`Down` navigation, `Ctrl+K` "Copy last command output", and 2 px left-gutter
  exit-status marks (`view.rs`). Opt-in interactive PowerShell runtime hook (`shell_integration`,
  default on) never touches `$PROFILE` or agent launchers.
- The raw-byte scanner tracks DECSET 9001 beside OSC state and exposes it through the session
  snapshot. Keyboard encoding (`bindings.rs` + patched `vendor/alacritty_terminal`) implements the
  full Kitty keyboard protocol flag stack (`CSI >/</=/? u`, flags 1/2/4/8/16) while preserving
  `win32-input-mode` precedence, real IME `Preedit`/`Commit` with an inline preedit box, Windows
  `AltGr`/dead-key recovery via `ToUnicodeEx`, numpad identity (`DECKPAM`, Kitty, `win32-input-mode`),
  and left/right modifier bits. Clipboard events are single-source and Alt+Tab/focus-transition
  input stays out of the PTY.
- Each shell spawn reads and merges expanded HKLM/HKCU values (System `PATH` before User `PATH`),
  restores essential session variables, and excludes parent-terminal markers. The patched PTY env
  builder passes the complete block rather than merging the parent process back in.
- OSC titles (`TITLE_MAX` 256) and notice bodies (`NOTICE_MAX` 512) pass through
  `terminal/safe.rs` control-character stripping before the sidebar or inbox.
- User paste: `safe.rs` prioritizes text and file paths (optional multiline confirm, C0 filtering).
  `terminal/clipboard_image.rs` saves egui pixels or Win32 DIBs to PNG on a worker; the session
  queues later input behind the path. Other formats fall back to `ctrl_v_bytes` in `bindings.rs`.
  OSC 52 writes are capped (`OSC52_MAX`); clipboard reads from the program are refused.
- Ctrl+Click links & hints: `terminal/links.rs` finds URLs and paths (quoted, `:line[:col]`);
  visible OSC 8 spans are kept separately in `Snapshot`; `terminal/hints.rs` adds IPv4s and git
  hashes and labels the viewport (`Ctrl+Shift+Space`). OSC 8 targets allow only HTTP(S) and local
  files through the existing safe-link routes.
- `sync` copies visible, non-default cells and visible OSC 8 spans into `Snapshot`; hidden tabs
  drop both.
- Scrollback search (`terminal/search.rs`) scans the session's grid in place (literal or
  alacritty `RegexSearch`) and keeps match positions only, scrolling with `scroll_display`.
- Cell metrics: `ui_theme::cell_size_px` = glyph advance x
  `round(ascent + descent)` (line gap is not part of the cell); `glyph_top_offset` puts the
  face ascent on the row top (`ascent - baseline_from_galley_top`); `centered_glyph_top_offset`
  is the old centred formula and the terminal view does not call it; `term_row_top` snaps rows
  to device pixels. Logged at startup and on resize.
- Box drawing, blocks and braille are geometry, not glyphs (view.rs), snapped to whole pixels.

## Resize

1. `TerminalView::show` asks `session.resize(w, h, metrics)` every frame.
2. `ResizeDebouncer` (80 ms) waits for the size to settle; `apply_now` skips the wait after a
   drag release, a panel toggle, the footer appearing, or a zoom.
3. `apply_size` is the only place that changes the size: grid first, then the PTY, so they
   never disagree.
4. If a frame was on screen, `sync` keeps returning it until the app has redrawn (output quiet
   for 30 ms) or 200 ms passed (`resize::hold_frame`), so TUIs never flash blank.
5. `window_watch::WindowWatch` runs first each frame: logs window changes and calls
   `terminal::hold_layout` for minimized or tiny frames, where `session.resize` does nothing.
   A sidebar hide/show also holds layout for the ~200 ms width slide, then `resize_now` once
   at the end, so a growing pane does not resize the PTY on every frame.

## Session status

- `procs::probe` runs when the job port reports a new or exited process that is not Ankar's own
  helper (`git`, OpenConsole): every tab learns `busy_child` (shell has a child other than
  conhost/OpenConsole); the active plain tab learns which agent runs in it (`detected`).
- `StatusTracker::tick` per frame builds `Signals` (exited, OSC 7501 report, `guess_busy`,
  Enter since the last change via `last_submit`) and `next_status(prev, signals)` decides:
  Idle -> Working -> Waiting -> Working…, Finished on exit. Finished and blocked turns both stay
  `Waiting`; `Tab::needs_you` distinguishes needs-input from done for inbox and localized toasts.
  `unseen` and `last_turn` stay in memory (not `sessions.json`); focus clears unseen, and the
  inbox/sidebar display the duration for qualifying turns.

## Layout and panels (top to bottom, left to right)

- Top: full-width tab bar (`tab_bar::draw_tab_bar`, hosted by `Panel::top` in `app`, declared
  before the sidebar, 37 px): dot-matrix ANKAR, tabs, then "± +N -N", inbox,
  stats, caption buttons.
- Left: sidebar (`Panel::left`, flush, width 220..420, persisted): Sessions/Files pill and the
  hide toggle, a New session pill, an underline search field, wrapping filter pills, then the
  session list or the file tree.
  Launcher pills and Archived sit on the bottom.
- Bottom: shell footer (39 px) only when the active tab is a plain shell; the cd picker
  (`dir_picker`) floats above its cwd chip and lists folders on a thread (like the file tree).
- Centre: the tab's split tree (`pane_tree::render_layout`). The one in-memory `FileViewer` is
  hosted by a `(tab id, pane id)` and splits only that terminal leaf (below it under 260 px);
  pane zoom preserves the viewer inside its host.
- `git_watch::GitWatch` follows the active tab's project key (footer, tab-bar button, changes pane).
- `agent_history.rs` loads **Previous** session metadata (OpenCode, Copilot, Junie, Antigravity)
  off-thread, follows live sessions across `/new`/`/clear`/`/resume`, and uses exclusive-claim
  sibling exclusion for multi-tab same-project agents.
- `usage_limits.rs` drives the tab-bar agent quota icons and popover (`agy`, `copilot`).
- Right pane slot (`app::RightPane`): Changes, Stats (`stats/`), or Settings; the latest opener
  replaces the other right-column panel. The viewer is independent and can coexist.
- The viewer can hold a capped, read-only scrollback snapshot in memory; it is never written to a
  temporary file, opens at the end, and is dropped when its host pane closes. Host and snapshot
  are not persisted in `sessions.json`.
- Startup lists built-in shells only; WSL distros arrive from a thread (`Workspace::poll_profiles`).
- Overlays: palette, inbox panel, zoom toast, colour check, 1 px window outline.
- Headless: `layout_guard.rs` panel/galley checks for sidebar (flush column rect, 220/280/340),
  tab bar, settings header (TESTING.md).

## Persistence and files on disk

| File | Writer | Notes |
|---|---|---|
| `%APPDATA%\ankar\config.toml` (release) or `%APPDATA%\Ankar-dev\config.toml` (debug); override with `ANKAR_CONFIG_DIR` | `Config::save` | temp file then rename; parse error keeps the file. `[shortcuts]` is only overridden chords (`shortcuts.rs` keymap); `ctrl_tab_behavior` is `next_previous` or `most_recent` |
| same folder `sessions.json` | `persist::save_workspace` | autosave every 30 s when dirty, on exit; Home is not stored; `expanded_projects` holds open sidebar project groups (`project_group_key`) |
| same folder `window.json` | `persist::save_window` | outer position and inner size in physical pixels, scale, maximized; written on exit |
| same folder `ankar-log.txt` | `logging::init` | renames the prior run to `ankar-log.prev.txt`; panic hook; RUST_LOG else `log_level` |
| same folder `update.json` | `update` | last GitHub check (unix time) and the version hidden by Later |

`config::app_data_folder_name()` picks `ankar` vs `Ankar-dev` from `cfg!(debug_assertions)`.

## Home and i18n

- `home.rs` paints the permanent Home chip (no ConPTY). Prompt submit opens a new default-shell tab
  in the active tab's cwd and optionally sends the line; `sysinfo.rs` loads CPU/RAM/disk on a thread.
- `i18n.rs` resolves `Key` strings from `language` in config (en/es). Charts in agent usage keep some
  English section titles outside the translated cards.
- `dotmatrix.rs` is a 5×7 circle font (A–Z, digits, `:.,-/%+!?`, space): no font file, no texture.
  `paint` / `measure` take a pitch in points. Use them only when the measured height is at least
  16 px; shorter copy stays an uppercase UI label. Sidebar and footer morph between snapped
  grids in column order, splitting or merging surplus dots at the nearest opposite center.

## Updates and PATH

- `update::UpdateState`: when `check_updates` is on, at most one GitHub latest-release GET per day
  (`ankar-update` thread, WinHTTP, 10 s timeout). A newer tag shows the tab-bar pill; download runs on
  `ankar-update-dl`. Release assets: `SHA256SUMS.txt` and `Ankar-Setup-<version>.exe`. The installer
  hash is checked with CNG SHA-256 before run. Progress UI; then `/S /RELAUNCH` on the saved installer
  and quit (shells confirm first). Startup calls `cleanup_stale_downloads` under `%TEMP%\ankar-update`.
  Debug only: `ANKAR_UPDATE_FAKE_VERSION` can pretend a newer semver for UI tests.
- `winpath.rs`: hidden `ankar --path-add <dir>` / `--path-remove <dir>` edits the user PATH without
  NSIS's 1024-character cap; the installer uses these and records `PathComponent` for silent updates.

## Groups

`persist::project_key_for(cwd)`: git root above the cwd (home never counts), else the cwd.
On Windows, grouping normalizes `/` vs `\`, trailing `\`, and ASCII case while preserving
on-disk casing for display.
`sidebar::project_group_key`: last folder of that path, a drive root is `C:`. OSC 7 updates the
cwd of every tab each frame, and the group follows.

## Colours

- Terminal: `TermColors` (theme.rs), background `#000`, foreground `#d4d4d4`, cursor `#7699FE`.
  OSC 4/10/11/12 queries are answered from it with 16-bit channels and the query's terminator.
- Inbox Windows ConPTY swallows OSC 10/11/4 and DA queries. `build.rs` copies the vendored
  `vendor/conpty/conpty.dll` + `x64\OpenConsole.exe` beside `ankar.exe` (debug and release);
  alacritty loads the dll from the exe folder first (`logging::conpty_dll` logs which).

## Memory

See `docs/ram.md` (v0.4.0 baseline on `4d5cd4f`, 2026-12-26: cold 3-tab `129.9 MB` Private / `144.2 MB` WS; warm 3-tab **`75.7 MB`** Private / **`76.5 MB`** WS / `0%` idle CPU). Main costs: egui/glow base, scrollback grids (default 2000
lines), syntect per viewer open (syntax set freed after the coloured lines are kept).
`term_fonts.rs` lists GDI family names (monospace first) and reads bytes only for the selected face into egui. Dev `--screenshot` in `main.rs` (`--page`, `--lang`, `--open-menu`, `--sidebar-view`, `--demo-tabs`) exits after two frames without autosave (`docs/harness/screenshots.md`).
