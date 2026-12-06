# Lessons

One entry per mistake that cost time. Newest last. Format:

```
## YYYY-MM-DD — short title
Symptom: what the user saw.
Root cause: why.
Fix: what changed (commit).
Guard: the test or rule that keeps it fixed.
```

## 2026-11-24 — Staircase output after a resize
Symptom: TUIs drew diagonal "staircase" text after the window or sidebar changed size.
Root cause: the grid and the PTY were resized at different times, so the app and the grid
disagreed about the width.
Fix: one `apply_size` changes grid then PTY together, behind an 80 ms debounce (30c1df5, d105495).
Guard: `terminal::resize::tests::*`; rule: never resize the PTY anywhere else.

## 2026-11-24 — Bold text rendered dim
Symptom: every bold cell looked faded.
Root cause: `Flags::DIM_BOLD` is `DIM | BOLD`; `intersects(DIM_BOLD)` is true for bold alone.
Fix: test `DIM` on its own (0416d53).
Guard: `terminal::view::tests::truecolor_is_rendered_as_sent_and_dim_only_on_request`.

## 2026-11-24 — Dashed box drawing and seams between rows
Symptom: box-drawing lines and block glyphs showed gaps and dashes.
Root cause: glyphs from the font, at fractional positions, do not tile.
Fix: draw them as rects snapped to device pixels (7108dc5, 4cad4e7, 755d60a).
Guard: `terminal::view::tests::block_rects_share_whole_pixel_edges` and the heavy-line tests.

## 2026-11-24 — No hover in OpenCode
Symptom: hover highlights in OpenCode never appeared.
Root cause: mouse motion was not reported to the PTY.
Fix: SGR motion, drag, wheel and modifiers, deduplicated per cell (4e57942).
Guard: `terminal::backend::tests::sgr_reports_motion_release_wheel_and_modifiers`.

## 2026-11-25 — PowerShell wrote UTF-16 files
Symptom: files written from the shell broke the build or showed garbage accents.
Root cause: Windows PowerShell `Set-Content`, `Out-File` and `>` write UTF-16 or add a BOM.
Fix: write files with the editor tools only.
Guard: AGENTS.md hard rule (UTF-8 without BOM, LF).

## 2026-11-25 — Warp is AGPL
Symptom: the temptation to paste Warp code for a matching look.
Root cause: Warp's source is AGPL; Ankar is MIT.
Fix: take the idea (layout, behaviour), write our own code.
Guard: AGENTS.md hard rule.

## 2026-11-25 — Heavy work on the UI thread
Symptom: stutter when opening files or big folders.
Root cause: reading and highlighting ran inside the frame.
Fix: file load + syntect on a thread, capped reads, a dir cache; git and dialogs on threads.
Guard: AGENTS.md rule; review any `fs::`/`Command` call reachable from `ui()`.

## 2026-11-25 — Visual fixes claimed but never seen
Symptom: the prompt 14 report said Junie was dark and Copilot fixed; in the real app neither
was true. (Ctrl+Shift+T was never broken: Matias was pressing Ctrl+Alt+T, see the r15 log.)
Root cause: changes were "verified" by tests and reasoning only; nobody looked at the app.
Fix: reports list what was not verified by eye (prompt 15).
Guard: AGENTS.md rule "never claim something visual works unless you saw it".

## 2026-11-25 — Approved UI moved
Symptom: 09b9bb1 moved the Sessions/Files switch into the top strip; prompt 14 then made the
sidebar a full-height column and pushed the tab bar right of it. Matias had approved the
full-width tab bar with the toggle at the window's top-left.
Root cause: a layout task was read as permission to rearrange neighbouring UI.
Fix: switch back (39cad81); full-width tab bar, toggle top-left, sidebar below (b24280b).
Guard: `app::tests::toggle_sits_top_left_centred_above_the_divider_and_tabs_follow_it`,
`sidebar::tests::files_close_hides_the_whole_sidebar_and_the_switch_sits_at_the_top`;
rule: only change the UI a task lists.

## 2026-11-25 — Inbox ConPTY swallows terminal queries
Symptom: Junie stayed on its light theme; Copilot could not read the palette (no pills).
Root cause: Windows' built-in ConPTY strips OSC 10/11/4 and DA from the app's output, so the
query never reaches Ankar. Matias confirmed with Warp's newer conpty.dll on PATH (r15).
Fix: ship Microsoft.Windows.Console.ConPTY 1.25.261109001 in `vendor/conpty`; build.rs puts
`conpty.dll` and `x64\OpenConsole.exe` beside `ankar.exe` (5ad8b71).
Guard: `terminal::osc::tests::conpty_passes_the_osc_11_background_query_through` (ignored;
green with the vendored dll); the startup log names the ConPTY in use.

## 2026-11-25 — build.rs copied into the wrong folder
Symptom: the ConPTY copy step "worked" but nothing appeared beside `ankar.exe`.
Root cause: the sandbox redirects `CARGO_TARGET_DIR`, and Cargo 1.100 nests build scripts as
`build\ankar\<hash>\out`, so a fixed `OUT_DIR` ancestor count pointed at `release\build`.
Fix: walk up to the ancestor named `build` and take its parent (5ad8b71).
Guard: look for the files under `$env:CARGO_TARGET_DIR`, not `target\`.

## 2026-11-25 — Logging must write a file
Symptom: "no log file" after asking for logs; release builds have no console.
Root cause: env_logger wrote to stderr only, and `windows_subsystem = "windows"` drops it.
Fix: always write `%APPDATA%\ankar\ankar-log.txt` (c133845).
Guard: `logging::tests::init_truncates_the_file_and_writes_records_to_it`.

## 2026-11-25 — The gate was green only in release
Symptom: `cargo test` panicked "Dropped TexturesDelta" in three app tests.
Root cause: headless egui tests dropped `FullOutput` with pending texture deltas; epaint
asserts on that in debug only.
Fix: tests clear `textures_delta` before dropping the output (40aa4a7).
Guard: TESTING.md headless pattern; the gate runs `cargo test` in debug.

## 2026-11-25 — One long chat ate the token budget
Symptom: prompt 16 burned ~6% of Matias's monthly Cursor usage in a single conversation.
Root cause: 11 steps in one chat (every tool call re-sends the growing context), full
cargo/clippy/test output pasted in, re-reading large files, and extra tests or "double-check"
passes nobody asked for.
Fix: `AGENTS.md` § Token budget; `ankar-step` subagent; lesson recorded here (prompt 17).
Guard: coordinator + subagents; quiet gate; narrow reads; report ≤10 lines per step.

## 2026-11-25 — Unpinned subagent used the wrong model
Symptom: prompt 19's "inherit" subagent ran on Grok 4.7 High Fast.
Root cause: subagent type was not pinned to `ankar-step` / `ankar-hard`.
Fix: coordinator rule — unpinned subagents and High/Fast variants are banned.
Guard: AGENTS.md § Token budget.

## 2026-11-25 — Footer cwd stuck on spawn directory
Symptom: the footer cwd never moved after cd from the picker.
Root cause: a picker `cd` does not emit OSC 7; the chip stayed on the directory the shell was
spawned in.
Fix: follow the live session cwd; a picker-issued cd stays shown until the shell reports a new
one (`dir_picker::cwd_follow`).
Guard: `dir_picker::tests::pending_cd_stays_on_the_target_until_the_shell_reports`.

## 2026-11-25 — Bottom popups covered by the taskbar
Symptom: footer chip menus were hard to click near the screen edge.
Root cause: egui popup areas opened downward and could sit under the taskbar.
Fix: footer cd and branch popups pivot upward (`clamp_footer_popup_anchor`, `LEFT_BOTTOM`).
Guard: FEATURES.md footer chips; eye-check on a taskbar-autohide setup.

## 2026-11-25 — Stale `target\release\ankar.exe` after the gate
Symptom: a manual run of `target\release\ankar.exe` looked like an old build.
Root cause: in the Cursor sandbox `CARGO_TARGET_DIR` points at a temp `cargo-target` tree.
Fix: run `$env:CARGO_TARGET_DIR\release\ankar.exe` when verifying after the gate.
Guard: § Token budget quiet gate; this entry.

## 2026-11-25 — `ctx.fonts()` in `AnkarApp::new` panics in release
Symptom: release `ankar.exe` exited on startup (58d0f5b).
Root cause: egui 0.37 — no fonts until the first `Context::run()`; `ui_theme::sync_cell_metrics` called too early.
Fix: measure fonts on the first frame (`terminal/view.rs`); not in `new`.
Guard: never `fonts()` / `fonts_mut()` from `AnkarApp::new`.

## 2026-11-25 — Subagents ran `cargo fmt` on the whole repo
Symptom: unrelated files reformatted in a docs-only step.
Root cause: `cargo fmt` without a path touches every Rust file.
Fix: subagents do not run `cargo fmt` on the repo.
Guard: step briefs; mechanical edits only touch listed files.

## 2026-11-25 — `git add -A` staged untracked harness trees
Symptom: docs/prompts, docs/design, or examples would have landed in a commit.
Root cause: those folders are untracked but present in the working tree.
Fix: `git add` only the files edited in the step.
Guard: AGENTS.md after every task; this entry.

## 2026-11-25 — ConPTY leak
Symptom: Task Manager filled with "Console Window and PTY Host" / OpenConsole.exe (~1.6 MB
each; the tree looked like ~2 GB) and ankar.exe was hard to find.
Root cause: `TerminalSession`'s Drop only sent `Msg::Shutdown` and returned. The PTY thread was
detached, so on exit it died before `ClosePseudoConsole`, and that call also deadlocks while the
host is still writing.
Fix: Drop ends the shell tree and the OpenConsole/conhost pids captured at spawn, joins the PTY
thread so the pseudoconsole closes, and closes the shell handle (aa631a9).
Guard: spawn/drop log a live ConPTY count. Not verified in Task Manager.

## 2026-11-25 — Stats panel rows sized from the wrong ui
Symptom: ~680 px had a tall empty block above the KPI cards and one card per row; ~1000 px
drew all four KPIs in one squeezed card, pushed TOKENS BY DAY to the right edge, left MODELS
empty with "3 models" centered, and dropped AGENTS; medium width clipped the agents' number columns.
Root cause: `ui.horizontal` is cross-aligned Center, so each row grew to the remaining viewport
height and could widen the scroll content. The next row then measured that grown width.
Fix: measure `available_width()` once, cap content at 1100 px, and place every row at an explicit
width (`stats_layout`: 900 → 4 columns, 600 → 2, else 1; no card under 180 px at the tested widths).
Number columns stay a fixed width on the right. Not verified by eye.
Guard: `stats::panel::tests::layout_breakpoints_keep_cards_at_least_180`. Do not use `ui.horizontal` around stats cards.

## 2026-11-25 — TUI rows taller than the text
Symptom: a one-row highlight was taller than Warp and the text sat with empty space above it.
Root cause: the cell used Hack's hhea box (14 px at 12 px), and aef1df6 centred the baseline in that box.
Fix: cell is the shorter OS/2 typo box, pixel-snapped; the galley is shifted so the glyph top is the row top.
Guard: `ui_theme::tests::hack_cell_uses_the_typo_box_and_shifts_the_galley_up_to_it`.

## 2026-11-25 — TerminalSession drop blocked the UI thread
`TerminalSession` drop waited on OpenConsole (`WaitForSingleObject` and `ClosePseudoConsole`) on the UI thread, so a stuck host froze the window; `ad64658` moves teardown to a background thread and joins workers only after `eframe::run_native` returns.

## 2026-11-28 — PTY join skipped after a failed host kill
Symptom: closing a tab could leave a detached PTY thread when the host kill timed out.
Root cause: teardown joined the PTY thread only when the host kill returned success, so a
timed-out kill never sent `Msg::Shutdown`. `ClosePseudoConsole` can still block.
Fix: always attempt the join and cap it at 2 seconds (`a48924b`).
Guard: the failed-kill join test in `terminal::backend`.

## 2026-11-28 — ProcessConsoleHostProcess returns Ankar's own pid
Symptom: storing a "host pid" from ConPTY would kill the wrong process.
Root cause: `ProcessConsoleHostProcess` (ntdll class 49) on a ConPTY shell handle returns Ankar's
own pid. The low 2 bits are flags and the rest is that pid, not a handle; `GetProcessId` on it
returns 0.
Fix: the process-list diff is gone; host identity is unsolved (`a48924b`).
Guard: do not record a pid equal to `std::process::id()`.

## 2026-11-29 — Job object instead of OpenConsole pids
Symptom: closing a tab or quitting could leave OpenConsole running, and a stored host pid would be Ankar.
Root cause: the class-49 query returns Ankar's own pid, so there is no OpenConsole pid to track.
Fix: tab close kills the spawned shell and the PTY thread drops that session's pseudoconsole with `ClosePseudoConsole` (`d1b8866`). Startup assigns Ankar to a job with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and `JOB_OBJECT_LIMIT_BREAKAWAY_OK`, so leftover consoles die on exit or crash (`3996d2e`).
Guard: the ignored test `close_session_reaps_its_console_host`. Do not set silent breakaway (that would let OpenConsole leave the job).

## 2026-11-29 — Child exit left no log and a live-looking frame
Symptom: OpenCode's tab stopped taking input, sidebar said Exited (code 1), the TUI frame stayed frozen and looked alive. ankar-log.txt had no exit line.
Root cause: the PTY thread recorded the code and never logged it. The OpenCode exit itself was NOT reproduced. Checked and cleared: hidden scrollback trim (`update_history`) does not change screen size or resize the PTY; deferred spawn stays at the last real size and never 0x0; the job object is only KILL_ON_JOB_CLOSE | BREAKAWAY_OK (no silent breakaway, no memory/process limit); hidden tabs still drain the PTY (visibility only skips repaint).
Fix: one info line on child exit with id, title, visible/hidden, code, uptime, and the last 20 grid lines (`efa21de`). A dim overlay "Process exited (code N) - Enter to restart" and Enter restarts that program (`dc29602`).
Guard: the exit-log and overlay-label tests. Do not resize the PTY from the scrollback cap. Do not set silent breakaway.

## 2026-11-29 — First-row pill stretched into the top padding
Symptom: Copilot CLI's top tab pills looked taller in Ankar than in Warp, even though Ankar's cell is 12 px and Warp's row is about 15.6 px (Hack 13, line height 1.2).
Root cause: `paint_edge_backgrounds` painted row 0's background runs again in the 12 px `PANE_PAD_Y`, so a colored or inverse pill was 24 px. Half-blocks were already half of the 12 px cell. Row backgrounds were already 12 px and did not overlap. TERM_PROGRAM is Ankar; Copilot did not get a taller style from the env. A headless capture showed a plain `[Current]` line; that was not the colored pill in the screenshot.
Fix: vertical padding stays the terminal background (`371cbef`). Side padding still uses the edge cell.
Guard: `edge_cell_background_covers_padding_and_remainder` (pill height is the cell, not cell+pad).

## 2026-11-30 — NSIS missing on `windows-latest`
Symptom: release workflow could not build the installer on GitHub Actions.
Root cause: the `windows-latest` image (Windows Server 2025) does not ship NSIS; `windows-2022` does.
Fix: `.github/workflows/release.yml` installs NSIS with Chocolatey on `windows-latest`.
Guard: do not assume preinstalled NSIS on CI; match the workflow or pin `windows-2022`.

## 2026-12-02 — Release `--version` showed no output
Symptom: `ankar --version` from cmd or PowerShell printed nothing in release builds.
Root cause: the Windows GUI subsystem starts with no console, so `println!` had nowhere to go.
Fix: `--version` and `--help` call `AttachConsole(ATTACH_PARENT_PROCESS)` (or allocate a console if
there is no parent) before printing (95987c6).
Guard: CLI parse/attach tests; any release-only stdout/stderr needs the same attach path.

## 2026-12-05 — Installer truncated the user PATH
Symptom: a long user PATH became only the install directory after installing Ankar.
Root cause: NSIS caps strings at `NSIS_MAX_STRLEN` (1024); `ReadRegStr` on PATH returns a truncated
value and writing it back wipes the rest.
Fix: hidden `ankar.exe --path-add <dir>` and `--path-remove <dir>` (not in `--help`) edit
`HKCU\Environment\Path` with a dynamic buffer, keep `REG_SZ`/`REG_EXPAND_SZ`, and broadcast
`WM_SETTINGCHANGE`.
Guard: never edit user PATH with NSIS string/registry ops; the installer calls those helpers only.
`winpath` tests: long value, no duplicate, remove one entry, `%USERPROFILE%` kept, never drop entries.

## 2026-12-06 — Release installer could not open its output file
Symptom: the v0.1.2 release workflow passed the gate, then makensis aborted with "Can't open output file" for `dist\Ankar-Setup-0.1.2.exe`. v0.1.1 had published.
Root cause: v0.1.2 moved `OutFile` from the repo root to `..\dist\`, and `dist` is gitignored. makensis does not create that directory. The workflow still hashed and uploaded `Ankar-Setup-*.exe` from the repo root.
Fix: `.github/workflows/release.yml` creates `dist` before makensis, passes `/INPUTCHARSET UTF8` (same as `scripts\build-dist.cmd`), and publishes `dist\Ankar-Setup-<version>.exe` plus `dist\SHA256SUMS.txt` (`aeef86c`). `workflow_dispatch` or `workflow_call` takes an existing tag and does not move it.
Guard: keep the `New-Item dist` step in front of makensis. Do not point `OutFile` at a directory the workflow does not create.
