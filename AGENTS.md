# Ankar: agent guide

Ankar is a Windows desktop terminal written in Rust: eframe/egui 0.37 (glow), alacritty_terminal
0.26, ConPTY. No accounts, no telemetry, no in-app AI. At runtime it may do one optional GitHub
update check (Settings toggle).

## Before starting

1. Grep `docs/harness/LESSONS.md` and `docs/harness/ERRORS.md` for the symptom or area you will
   touch. Read this file next.
2. Skim `docs/harness/ARCHITECTURE.md` for the modules you will touch.
3. Check `docs/harness/FEATURES.md` so you do not rebuild or break something that exists.
4. Read `docs/harness/TESTING.md`: the gate, headless egui tests, what cannot be tested.
5. `git status` and `git log --oneline -15`: know the branch and what is uncommitted.

## Repo map

| Path | What lives there |
|---|---|
| `src/main.rs` | entry point, logging setup, window options, build mark |
| `src/agent_history.rs` | Previous agent session readers (OpenCode, Copilot, Junie, Antigravity), live tracking, multi-tab sibling exclusion |
| `src/app.rs` | `AnkarApp`: frame loop, panels, shortcuts, zoom; `RightPane` (viewer/changes/stats/settings slot) |
| `src/changes.rs` | diff parsing and changes pane (commit/push/PR/revert/discard) |
| `src/close_confirm.rs` | running pane/tab/quit confirmation gate and dialog copy |
| `src/dotmatrix.rs` | 5×7 circle bitmap font and dot-matrix morphs |
| `src/git_watch.rs` | `ReadDirectoryChangesW` git status watcher off the UI thread |
| `src/layout_guard.rs` | headless egui bounds/overlap layout tests |
| `src/pane_tree.rs` | split-tree painting: panes, zoom chip, dividers, file-drop highlight |
| `src/tab_bar.rs` | tab strip, caption buttons, chromeless edge resize |
| `src/sidebar/` | `mod.rs`: sidebar chrome, filters, search, launchers, Sessions/Files switch; `rows.rs`: project/session/archived rows, rename, context menu |
| `src/motion.rs` | easing plus shared egui animation helpers (`open_amount`, `seg_pos`, `thumb_rect`) |
| `src/files.rs` | file tree (browse only) and the read-only viewer pane |
| `src/footer.rs`, `src/gitinfo.rs` | shell footer chips; git branch, changed files, +/- counts |
| `src/dir_picker.rs` | in-app cd picker above the footer's cwd chip |
| `src/changes.rs` | diff parsing and changes pane (commit/push/PR/revert/discard) |
| `src/inbox.rs` | notifications inbox panel |
| `src/window_watch.rs` | window focus/DPI/size log; holds terminal resizes on bogus frames |
| `src/folder_pick.rs` | native folder dialog on a worker thread |
| `src/layout.rs` | `Workspace`, `Tab`, split tree, where a new session starts |
| `src/status.rs`, `src/procs.rs` | Working/Waiting/Finished; process snapshot (agents, busy shells) |
| `src/persist.rs` | `sessions.json`, project keys (git root else cwd) |
| `src/config.rs` | `config.toml` under `%APPDATA%\ankar` (release) or `Ankar-dev` (debug) |
| `src/logging.rs` | `ankar-log.txt` in that folder; ConPTY dll lookup |
| `src/settings.rs`, `src/settings_controls.rs`, `src/settings_logic.rs`, `src/settings_pages.rs`, `src/shortcuts.rs` | full-page Settings (Ctrl+,), control kit, helpers, category pages; rebindable shortcut table (29 rows) |
| `src/shell.rs`, `src/launchers.rs` | shell profiles, spawn quoting; sidebar launcher row |
| `src/home.rs`, `src/sysinfo.rs` | Home tab surface; cached CPU/RAM/disk for Home |
| `src/i18n.rs` | UI strings (English / Español) |
| `src/update.rs`, `src/winpath.rs` | optional GitHub update check and installer; installer `--path-add` / `--path-remove` |
| `src/notify.rs` | Windows toasts when unfocused |
| `src/logos.rs` | branding glyphs in chrome |
| `src/palette.rs` | command palette (Ctrl+Shift+K) |
| `src/color_check.rs` | framebuffer read-back of known colours (palette debug command) |
| `src/term_fonts.rs` | GDI font enumeration and on-demand terminal face loading |
| `src/usage_limits.rs` | tab-bar agent quota icons and popover (agy, copilot) |
| `src/win_effect.rs`, `src/win_startup.rs` | layered opacity / DWM Mica & Acrylic; HKCU Run startup toggle |
| `src/terminal/backend.rs` | `TerminalSession`: async ConPTY spawn, PTY/event threads, query replies, OSC 133 marks, snapshot |
| `src/terminal/osc.rs` | raw-byte scanner: OSC 133/7501/7/12/8, DECSET 9001, XTVERSION, query logging |
| `src/terminal/clipboard_image.rs`, `src/terminal/cursor_blink.rs`, `src/terminal/hints.rs` | clipboard image PNG paste; focus-aware cursor blink; Ctrl+Shift+Space hint mode |
| `src/terminal/safe.rs` | paste sanitizer, OSC title/notice caps, link allowlists |
| `src/terminal/links.rs` | URL/file link detection in the grid |
| `src/terminal/search.rs` | in-pane scrollback search |
| `src/terminal/bindings.rs` | key/modifier routing (win32-input-mode, Kitty flag stack, AltGr, numpad, L/R modifiers) |
| `src/terminal/view.rs` | grid painting, OSC 133 gutter marks, IME preedit box, cursor, keyboard & mouse input |
| `src/terminal/box_drawing.rs` | box/block/braille glyph geometry, pixel-snapped |
| `src/terminal/resize.rs` | resize debounce and the held frame after a resize |
| `src/terminal/theme.rs`, `src/ui_theme.rs` | terminal palette; UI colours, fonts, icons |
| `src/stats/` | local usage stats panel (read-only metadata) |
| `build.rs`, `vendor/conpty/`, `vendor/alacritty_terminal/` | Microsoft ConPTY copied beside `ankar.exe`; patched Kitty stack & ConPTY env |
| `docs/ram.md` | RAM measurements and method |
| `docs/harness/` | this harness |

## Hard rules

- The stack is fixed: eframe/egui 0.37 with glow, alacritty_terminal 0.26, ConPTY. Ask Matias
  before adding a crate.
- Runtime may do one optional GitHub update check (Settings). Agents must not use network while
  working or add telemetry, extra network calls, or in-app AI.
- Warp (github.com/warpdotdev/warp) is AGPL: copy ideas, never code.
- RAM: `ankar.exe` stays under 100 MB Private Bytes with 3 tabs (`docs/ram.md`). Heavy state
  (syntect, file text, hidden tabs' cells) is dropped when not visible.
- Keep the UI thread light: file reads, git, highlighting and dialogs run on threads.
- Stats privacy: read-only metadata. Never open `auth.json`, `cli-config.json`, OpenCode's
  `log/` or `snapshot/`, or Cursor's `store.db`; never read prompt or message text.
- Files are UTF-8 without BOM, LF. Never write them with PowerShell `Set-Content`, `Out-File`
  or `>` (they write UTF-16 or a BOM); use the editor tools.
- Only change the UI a task lists. Approved layout stays where it is.
- Never claim something visual works unless you saw it; report it as "not verified by eye".
- Work stays on the local branch; push only when Matias asks. One commit per step.

## Budget mode

1. **3–4 steps max per prompt.** Do the steps in the main chat. Use a subagent only when truly
   stuck or the step is large: `ankar-step` (Composer 2.5, no Fast) for mechanical work,
   `ankar-hard` (Grok 4.7 Medium, no Fast) for hard work. Never unpinned, High, or Fast.
   Subagent report: max ~10 lines (files, commit hash, gate result, blockers).
2. **Read narrow.** `rg -n` then read only the needed range; never a whole file over ~300
   lines, never re-read what you already read or just edited. Grep `LESSONS.md` and
   `ERRORS.md` for your area instead of reading them whole.
3. **Checks.** Per step: `cargo check -q` plus the targeted tests for what you touched. Full
   gate once at the end of the prompt (and once after a fix). On failure read the first error.
4. **Files.** UTF-8 without BOM, LF. PowerShell: one command per line, no `&&`.
5. **No extra work.** No tests or verification passes the prompt did not ask for. One commit per
   step. Final report: one line per step (hash + sentence) plus open issues.
6. **Loop guard.** Same gate failure or bug after two fix attempts with the same approach: STOP
   and report what was tried, what failed, best hypothesis, and ask.
7. **Journals.** Bug fix: entry in `docs/harness/ERRORS.md` in the same commit. Wasted effort:
   entry in `docs/harness/LESSONS.md`. Merge into an existing entry when one fits.

## Gate (end of every prompt)

```powershell
cargo build --release
cargo clippy --all-targets -- -D warnings
cargo test
```

All three green. `cargo test` runs in debug, where egui's debug asserts fire.

## Screenshots and running Ankar

- After a UI change, build release, then run `target\release\ankar.exe --screenshot target\shots\<name>.png --page terminal`; it opens a real window, saves the PNG, then exits. Options: `docs/harness/screenshots.md`.
- View the PNG; if you cannot inspect images, report "not verified by eye".
- Capture cannot press keys or click; cover those paths with headless egui tests and list Matias's manual check.
- Matias may run you inside `C:\Programacion\Ankar-estable\ankar.exe`. Never kill Ankar by name (`taskkill /IM ankar.exe`, `Stop-Process -Name ankar`) or run `scripts\dev-install.cmd`; it would kill your own terminal. Stop only a process you started, by PID.
- If release build fails because `target\release\ankar.exe` is in use, ask Matias to close that window.

## TDD loop

1. Bug: first write a test that fails for the reported reason; run it and watch it fail.
2. Make it pass with the smallest change. No drive-by refactors.
3. Run the targeted tests, then commit with a message that says what changed for the user.
4. Features: put the logic in a pure function and test that (layout maths, parsers, status
   decisions); keep the egui drawing thin.
5. What cannot be tested headlessly (pixels, a real ConPTY, focus, other apps) goes in the
   report as "not verified".

## After every task

- Update `FEATURES.md` for new or changed behaviour, `ROADMAP.md` for what is left,
  `ARCHITECTURE.md` when a module or data flow changes, `TESTING.md` for new test patterns.
- Keep each file within its line budget: replace stale lines instead of appending forever.
