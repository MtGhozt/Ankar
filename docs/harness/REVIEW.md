## Verdict

One process, one window, and a green gate. Session restore and the PTY teardown path are real, not sketches, and stats readers stay off prompts and credential files. It is not something to hand someone as v0.1.0: no icon, no Windows version resource, no installer, and one idle tab is already over the 100 MB private-bytes goal.
Biggest risk: tab close always shuts the PTY loop down and joins its thread (capped at 2 s), but the process-list diff is gone and no OpenConsole host pid is stored yet, so the host is not killed and can leak until quit.
Biggest win: one idle tab grew from 78.4 MB to 104.4 MB private between the two tables in `docs/ram.md`. That gap is larger than another scrollback cut.
No HTTP client. Create PR only hands a GitHub URL to `explorer.exe`. Stats queries take tokens, model ids, and timestamps.
`config.toml` is a direct `fs::write`. A crash mid-save can leave a file the next launch will refuse to overwrite.

## Findings

| ID | Area | Severity | Evidence | Fix | Effort | Fixed |
|---|---|---|---|---|---|---|
| F01 | Stability | P1 | `src/terminal/backend.rs:766` joins the PTY thread only when `release_hosts` returns true. A failed `WaitForSingleObject` (`src/terminal/backend.rs:847`) drops the `JoinHandle` and never sends `Msg::Shutdown`. | Always shut the event loop down and join, whether or not the kill waited out. | S | `a48924b` |
| F02 | Stability | P1 | `src/config.rs:340` writes `config.toml` in place. `src/persist.rs:104` already writes `sessions.json` via a temp file and rename. Zoom (`src/app.rs:364`) and exit (`src/app.rs:753`) both call `save`. | Use the same temp-and-rename write for `config.toml`. | S | `340afe4` |
| F03 | Stability | P1 | `src/terminal/backend.rs:229` records hosts as "console pids that appeared during `tty::new`". `src/terminal/backend.rs:822` later `TerminateProcess`es that set. Two overlapping spawns can record each other's OpenConsole. | Store the host pid the ConPTY API returns for that session. | M | blocked |
| F04 | Stability | P2 | `src/logging.rs:54` truncates `ankar-log.txt` on every start. `src/logging.rs:51` installs `env_logger` and no panic hook. A crash report is gone on the next launch, and a release build has no console (`src/main.rs:1`). | Rename the previous log aside before truncating, and write panics into the new file. | S | `30f798d` |
| F05 | Security | P2 | `src/launchers.rs:16` interpolates `launcher.command` into `powershell -Command` with no quoting. Args are quoted; the command is not. | Spawn the executable with an argument vector. Do not build a script string. | S | `2efd09c` |
| F06 | Security | P2 | `src/folder_pick.rs:7` sends `cd "<path>"`. A directory name that contains a quote breaks out of the string. | Escape quotes in the path before writing the line. | S | `2efd09c` |
| F07 | Performance | P2 | `src/layout.rs:97` calls `load_workspace` from `AnkarApp::new` (`src/app.rs:80`). Each saved pane calls `TerminalSession::spawn` (`src/persist.rs:305`) before the first frame. | Restore the metadata, spawn the visible pane, and open the rest off the UI thread. | M | `8fefd84` |
| F08 | Release | P2 | `Cargo.toml:3` says 0.1.0. The window title is `Ankar (r15)` (`src/main.rs:32`, `src/main.rs:102`). `build.rs` only copies ConPTY. `git ls-files` has no `.ico`. README install steps are `cargo build --release`. | Add an icon and a VERSIONINFO resource, and document the zip (exe + `conpty.dll` + `x64\OpenConsole.exe`). | M | |
| F09 | Maintainability | P2 | `AnkarApp` (`src/app.rs:26`) owns the workspace, sidebar, files, git, changes, stats, inbox, palette, and footer. `src/app.rs` is 1909 lines, `src/terminal/view.rs` 1613, `src/sidebar.rs` 1604. | Split panel state out of the frame loop when the next feature needs a new owner. Not as a drive-by. | L | |
| F10 | Maintainability | P3 | `src/config.rs:92` and `src/config.rs:96` define `custom_titlebar` and `pane_status_bar`. Nothing outside `config.rs` reads them. The window is always chromeless (`src/main.rs:108`). | Delete both fields. | S | `65f77c4` |
| F11 | Stability | P3 | `src/files.rs:41` is `.expect("syntect theme")` inside `Syntect::load`. It is the only `.unwrap(` / `.expect(` in `src` outside tests. A missing bundled theme kills the file-load thread. | Return the error and show the file as plain text. | S | |

## Top 10 next actions

1. ankar-hard: Fix ConPTY teardown and host identity (F01, F03). Always join the PTY thread after a tab close, and stop identifying OpenConsole by "which pids appeared during spawn". One step, with a test that a failed kill still joins and that two overlapping spawns do not share host pids.
2. ankar-hard: Make `config.toml` an atomic replace (F02), using the temp-file pattern `sessions.json` already has. Keep the existing rule that a file which failed to parse is never overwritten.
3. ankar-step: Rotate `ankar-log.txt` and install a panic hook (F04). The previous run's log must still be on disk after the next launch. Release builds have nowhere else for a panic to go.
4. ankar-hard: Profile the one-tab idle regression in `docs/ram.md` (78.4 MB private, then 104.4 MB) before changing scrollback. The expected prize is about 26 MB. Do not guess which cache it is.
5. ankar-hard: After that profile, drop or cap the alacritty grid for tabs that are not on screen. The viewport snapshot is already freed (`src/app.rs:330`, `src/terminal/backend.rs:439`); the scrollback grid is not. This is what 20 tabs will be made of.
6. ankar-step: Quote launcher commands (F05) and quote `cd` paths (F06). Both are local, both are one function, neither needs a new crate.
7. ankar-hard: Stop spawning every restored PTY inside `AnkarApp::new` (F07). The visible tab comes up first; the others start after the window is up, off the UI thread.
8. ankar-step: Add a window icon and a VERSIONINFO resource, and spell the zip layout in the README (F08). Do not build an installer in this step.
9. ankar-step: Delete `custom_titlebar` and `pane_status_bar` (F10), and correct the harness lines listed under Docs drift. Docs only, plus the two config fields.
10. ankar-hard: Add the five tests under Testing, in this order: teardown join when the kill times out, disjoint host pids, atomic config write, OpenCode SQL that never returns message text, persist round-trip of a split plus a launcher command. No headless pixel tests.

## Numbers

- LOC per top-10 files, `(Get-Content).Count` on `git ls-files` paths: `src/app.rs` 1909, `src/terminal/view.rs` 1613, `src/sidebar.rs` 1604, `src/terminal/backend.rs` 1151, `src/ui_theme.rs` 954, `src/stats/panel.rs` 950, `src/changes.rs` 899, `src/files.rs` 801, `src/stats/opencode.rs` 718, `src/stats/ankar.rs` 580.
- Cargo.lock `[[package]]` count: 412. Direct dependencies in `Cargo.toml`: 16, including `windows-sys`.
- git commit count (`git log --oneline` piped to `Measure-Object -Line`): 146, before this commit.
- Tests: `cargo test -q -- --test-threads=8` — 118 passed, 2 ignored, 0 failed. Wall clock 132.6 s, which includes the debug compile. The harness line says finished in 1.69 s.
- `cargo build --release -q`: 518.6 s, exit 0.
- `cargo clippy --all-targets -q -- -D warnings`: 68.0 s, exit 0, no warnings.
- `ankar.exe`: 13,995,520 bytes. That is the binary this gate wrote under `CARGO_TARGET_DIR` (`cursor-sandbox-cache\...\cargo-target\release\ankar.exe`). `cargo bloat` is not installed, so the size breakdown is not measured. A `target\release\ankar.exe` of 14,013,440 bytes was already on disk and is not this build.
- `.unwrap(` / `.expect(` in `src/**/*.rs`: 77 matches. Counted by walking each file and treating a line as a test after the first `#[cfg(test)]` or `mod tests` in that file. `unwrap_or` and `unwrap_or_else` were not counted. 1 is on a user path (`src/files.rs:41`). 76 are in tests.
- `unsafe`: 9 blocks. `src/terminal/osc.rs:298` (`unsafe impl Send`), `:314`, `:321`, `:333`, `:343` (raw pointer so `OscTap` can be read and resized from one `&mut`; the comment says the event-loop thread is the only user). `src/terminal/backend.rs:836` (`OpenProcess` / `TerminateProcess` / `WaitForSingleObject`) and `:860` (`CloseHandle`). `src/procs.rs:38` (Toolhelp snapshot) and `:102` (`GetProcessMemoryInfo`). All four Win32 blocks are `#[cfg(windows)]`. No `unsafe` outside those.
- `cargo tree -d` version skew (same crate, two or three versions): `base64` 0.22.1 and 0.23.1, `foldhash` 0.1.5 and 0.2.0, `hashbrown` 0.15.5 and 0.17.1, `miniz_oxide` 0.8.9 and 0.9.1, `syn` 2.0.119 and 3.0.10, `windows-sys` 0.52.0, 0.59.0, and 0.61.2. Nothing here is a candidate for `std`. The heavy direct crates are `eframe`/`egui` (glow), `alacritty_terminal`, `syntect` (default-fancy), and `rusqlite` (bundled). `polling` is the same 3.x alacritty already uses.
- Top 5 RAM/CPU wins:
  1. Explain the one-tab idle jump from 78.4 MB to 104.4 MB private (`docs/ram.md` scenario A, the two tables). About 26 MB if it is still retained. Effort M.
  2. Free or cap scrollback grids for hidden tabs. The old three-tab fill at 2000 lines was 91.9 MB against 78.4 MB for one idle tab, about 13 MB, and it scales with tab count. Effort M.
  3. Cut the default scrollback from 2000 to 1000 only if (2) is not enough. The measured 3000 → 2000 cut was 12.5 MB on three filled grids. Effort S, and the user loses history.
  4. Stop building a `LayoutJob` for every visible run on every paint (`src/terminal/view.rs:1228`). A Working session already requests a frame every 100 ms (`src/sidebar.rs:921`). Idle CPU in `docs/ram.md` is 0.01 s over 10 s, so this is the agent-running case, not the idle case. Milliseconds not measured. Effort M.
  5. Move restored `TerminalSession::spawn` off the first frame (`src/persist.rs:305`, called from `src/layout.rs:97`). Startup milliseconds not measured. Effort M. This is time-to-window, not the 100 MB goal.

## Docs drift

- `docs/harness/ARCHITECTURE.md` says `glyph_top_offset` centres each row, and that cell height is `round(ascent + descent + line_gap)`. `src/ui_theme.rs:153` omits the line gap. `src/ui_theme.rs:163` places the face ascent on the row top. The old centred formula is `centered_glyph_top_offset` at `src/ui_theme.rs:176` and is not what `src/terminal/view.rs:1245` calls. `FEATURES.md` already matches the code. Fixed in `65f77c4` (`ARCHITECTURE.md` cell-metrics paragraph).
- `docs/harness/ARCHITECTURE.md` thread table misses `ankar-stats` (`src/stats/loader.rs:147`), the ConPTY teardown workers (`src/terminal/backend.rs:740`), and the stats RAM sample thread (`src/stats/panel.rs:111`). Fixed in `65f77c4` (thread table rows added).
- `docs/harness/ROADMAP.md` says `Win32_System_ProcessStatus` is not enabled and the in-app private-bytes line was not built. `Cargo.toml:41` enables the feature. `src/procs.rs:96` reads `PrivateUsage`. `src/stats/panel.rs:112` samples it while the stats pane is open. `docs/ram.md` already describes that line. Fixed in `65f77c4` (`ROADMAP.md` updated).
- `docs/harness/ROADMAP.md` says about 112 MB with 2 tabs. `docs/ram.md` has 104.4 MB private for one idle tab, 3-tab scenario B still marked pending, and 116.0 MB for a 5-tab restored session. There is no 2-tab row. Fixed in `65f77c4` (`ROADMAP.md` points at `docs/ram.md` rows).
