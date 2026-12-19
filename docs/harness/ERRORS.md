# Error journal

Product bugs and regressions. Newest last. Agents add an entry when a user-visible mistake cost time; process lessons stay in `LESSONS.md`.

## 2026-11-24 — Staircase output after a resize

**Symptom:** TUIs drew diagonal "staircase" text after the window or sidebar changed size.

**Cause:** The grid and the PTY were resized at different times, so the app and the grid disagreed about the width.

**Fix:** One `apply_size` changes grid then PTY together, behind an 80 ms debounce (30c1df5, d105495).

**If it comes back:** Misaligned wraps after resize; grep for PTY resize outside `terminal::resize`; run `terminal::resize::tests::*`.

## 2026-11-24 — Bold text rendered dim

**Symptom:** Every bold cell looked faded.

**Cause:** `Flags::DIM_BOLD` is `DIM | BOLD`; `intersects(DIM_BOLD)` is true for bold alone.

**Fix:** Test `DIM` on its own (0416d53).

**If it comes back:** Faded bold in the grid; `terminal::view` flag handling; `terminal::view::tests::truecolor_is_rendered_as_sent_and_dim_only_on_request`.

## 2026-11-24 — Dashed box drawing and seams between rows

**Symptom:** Box-drawing lines and block glyphs showed gaps and dashes.

**Cause:** Glyphs from the font, at fractional positions, do not tile.

**Fix:** Draw them as rects snapped to device pixels (7108dc5, 4cad4e7, 755d60a).

**If it comes back:** Seamy box chars; `terminal::view` rect drawing; `block_rects_share_whole_pixel_edges` and heavy-line tests.

## 2026-11-24 — No hover in OpenCode

**Symptom:** Hover highlights in OpenCode never appeared.

**Cause:** Mouse motion was not reported to the PTY.

**Fix:** SGR motion, drag, wheel and modifiers, deduplicated per cell (4e57942).

**If it comes back:** No SGR on move; `terminal::backend` mouse encoding; `sgr_reports_motion_release_wheel_and_modifiers`.

## 2026-11-25 — Inbox ConPTY swallows terminal queries

**Symptom:** Junie stayed on its light theme; Copilot could not read the palette (no pills).

**Cause:** Windows' built-in ConPTY strips OSC 10/11/4 and DA from the app's output. Matias confirmed with Warp's newer `conpty.dll` on PATH (r15).

**Fix:** Ship Microsoft.Windows.Console.ConPTY 1.25.261109001 in `vendor/conpty`; `build.rs` puts `conpty.dll` and `x64\OpenConsole.exe` beside `ankar.exe` (5ad8b71).

**If it comes back:** Theme queries dead; startup log names the ConPTY in use; ignored test `conpty_passes_the_osc_11_background_query_through` with vendored dll.

## 2026-11-25 — Footer cwd stuck on spawn directory

**Symptom:** The footer cwd never moved after `cd` from the picker.

**Cause:** A picker `cd` does not emit OSC 7; the chip stayed on the directory the shell was spawned in.

**Fix:** Follow the live session cwd; picker-issued `cd` stays shown until the shell reports a new one (`dir_picker::cwd_follow`).

**If it comes back:** Footer cwd wrong after picker; `dir_picker::tests::pending_cd_stays_on_the_target_until_the_shell_reports`.

## 2026-11-25 — Bottom popups covered by the taskbar

**Symptom:** Footer chip menus were hard to click near the screen edge.

**Cause:** egui popup areas opened downward and could sit under the taskbar.

**Fix:** Footer cd and branch popups pivot upward (`clamp_footer_popup_anchor`, `LEFT_BOTTOM`).

**If it comes back:** Menus under taskbar; footer popup anchor in `footer.rs`; eye-check with taskbar autohide.

## 2026-11-25 — `ctx.fonts()` in `AnkarApp::new` panics in release

**Symptom:** Release `ankar.exe` exited on startup (58d0f5b).

**Cause:** egui 0.37 — no fonts until the first `Context::run()`; `ui_theme::sync_cell_metrics` called too early.

**Fix:** Measure fonts on the first frame (`terminal/view.rs`); not in `new`.

**If it comes back:** Startup panic in release; never call `fonts()` / `fonts_mut()` from `AnkarApp::new`.

## 2026-11-25 — ConPTY leak

**Symptom:** Task Manager filled with "Console Window and PTY Host" / OpenConsole.exe entries; ankar.exe was hard to find.

**Cause:** `TerminalSession`'s Drop only sent `Msg::Shutdown` and returned. The PTY thread was detached, so on exit it died before `ClosePseudoConsole`, and that call can deadlock while the host is still writing.

**Fix:** Drop ends the shell tree and the OpenConsole/conhost pids captured at spawn, joins the PTY thread so the pseudoconsole closes, and closes the shell handle (aa631a9).

**If it comes back:** Many OpenConsole processes; spawn/drop log live ConPTY count in `terminal::backend`. Not verified in Task Manager.

## 2026-11-25 — Stats panel rows sized from the wrong ui

**Symptom:** At ~680 px, tall empty blocks above KPI cards; at ~1000 px, four KPIs squeezed in one card, TOKENS BY DAY at the right edge, MODELS empty, AGENTS dropped; medium width clipped agent number columns.

**Cause:** `ui.horizontal` is cross-aligned Center, so each row grew to the remaining viewport height and could widen the scroll content. The next row then measured that grown width.

**Fix:** Measure `available_width()` once, cap content at 1100 px, explicit row width via `stats_layout` (900 → 4 columns, 600 → 2, else 1; no card under 180 px). Number columns fixed width on the right. Not verified by eye.

**If it comes back:** Broken stats layout at width breakpoints; `stats::panel::stats_layout`; `stats::panel::tests::layout_breakpoints_keep_cards_at_least_180`. Do not wrap stats cards in bare `ui.horizontal`.

## 2026-11-25 — TUI rows taller than the text

**Symptom:** A one-row highlight was taller than Warp and the text sat with empty space above it.

**Cause:** The cell used Hack's hhea box (14 px at 12 px), and aef1df6 centred the baseline in that box.

**Fix:** Cell is the shorter OS/2 typo box, pixel-snapped; the galley is shifted so the glyph top is the row top.

**If it comes back:** Tall row bands; `ui_theme` cell metrics; `ui_theme::tests::hack_cell_uses_the_typo_box_and_shifts_the_galley_up_to_it`.

## 2026-11-25 — TerminalSession drop blocked the UI thread

**Symptom:** Closing a tab or exiting could freeze the window for a long time.

**Cause:** `TerminalSession` drop waited on OpenConsole (`WaitForSingleObject` and `ClosePseudoConsole`) on the UI thread, so a stuck host blocked the frame loop.

**Fix:** Teardown moved to a background thread; workers joined only after `eframe::run_native` returns (`ad64658`).

**If it comes back:** UI hang on tab close; Drop path in `terminal::backend`.

## 2026-11-28 — PTY join skipped after a failed host kill

**Symptom:** Closing a tab could leave a detached PTY thread when the host kill timed out.

**Cause:** Teardown joined the PTY thread only when the host kill returned success, so a timed-out kill never sent `Msg::Shutdown`. `ClosePseudoConsole` can still block.

**Fix:** Always attempt the join and cap it at 2 seconds (`a48924b`).

**If it comes back:** Orphan PTY threads after kill timeout; failed-kill join test in `terminal::backend`.

## 2026-11-28 — ProcessConsoleHostProcess returns Ankar's own pid

**Symptom:** Storing a "host pid" from ConPTY would kill the wrong process.

**Cause:** `ProcessConsoleHostProcess` (ntdll class 49) on a ConPTY shell handle returns Ankar's own pid. The low 2 bits are flags; `GetProcessId` on it returns 0.

**Fix:** The process-list diff is gone; host identity is unsolved (`a48924b`).

**If it comes back:** Recorded pid equals `std::process::id()`; do not trust class-49 for OpenConsole pid.

## 2026-11-29 — Job object instead of OpenConsole pids

**Symptom:** Closing a tab or quitting could leave OpenConsole running; a stored host pid would be Ankar.

**Cause:** The class-49 query returns Ankar's own pid, so there is no OpenConsole pid to track.

**Fix:** Tab close kills the spawned shell and the PTY thread drops that session's pseudoconsole with `ClosePseudoConsole` (`d1b8866`). Startup assigns Ankar to a job with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and `JOB_OBJECT_LIMIT_BREAKAWAY_OK` (`3996d2e`).

**If it comes back:** Stray consoles after exit; ignored test `close_session_reaps_its_console_host`. Do not set silent breakaway.

## 2026-11-29 — Child exit left no log and a live-looking frame

**Symptom:** Tab stopped taking input, sidebar said Exited (code 1), TUI frame stayed frozen. `ankar-log.txt` had no exit line.

**Cause:** The PTY thread recorded the code and never logged it. OpenCode exit itself was not reproduced. Checked: scrollback trim does not resize the PTY; job object is only KILL_ON_JOB_CLOSE | BREAKAWAY_OK; hidden tabs still drain the PTY.

**Fix:** Info line on child exit with id, title, visible/hidden, code, uptime, last 20 grid lines (`efa21de`). Dim overlay "Process exited (code N) - Enter to restart"; Enter restarts (`dc29602`).

**If it comes back:** Frozen grid after exit; exit-log and overlay-label tests; do not resize PTY from scrollback cap.

## 2026-11-29 — First-row pill stretched into the top padding

**Symptom:** Copilot CLI top tab pills looked taller in Ankar than in Warp (24 px vs ~12 px row).

**Cause:** `paint_edge_backgrounds` painted row 0's background runs again in the 12 px `PANE_PAD_Y`, so a colored or inverse pill was 24 px.

**Fix:** Vertical padding stays the terminal background (`371cbef`). Side padding still uses the edge cell.

**If it comes back:** Tall top pills; `terminal::view` edge backgrounds; `edge_cell_background_covers_padding_and_remainder`.

## 2026-12-02 — Release `--version` showed no output

**Symptom:** `ankar --version` from cmd or PowerShell printed nothing in release builds.

**Cause:** The Windows GUI subsystem starts with no console, so `println!` had nowhere to go.

**Fix:** `--version` and `--help` call `AttachConsole(ATTACH_PARENT_PROCESS)` (or allocate a console if there is no parent) before printing (95987c6).

**If it comes back:** Empty CLI output in release; `main.rs` attach path and CLI tests.

## 2026-12-05 — Installer truncated the user PATH

**Symptom:** A long user `PATH` became only the install directory after installing Ankar.

**Cause:** NSIS caps strings at `NSIS_MAX_STRLEN` (1024); `ReadRegStr` on PATH returns a truncated value and writing it back wipes the rest.

**Fix:** Hidden `ankar.exe --path-add <dir>` and `--path-remove <dir>` edit `HKCU\Environment\Path` with a dynamic buffer, preserve `REG_SZ`/`REG_EXPAND_SZ`, broadcast `WM_SETTINGCHANGE` (65241e2). Installer calls those helpers and remembers PATH choice for silent updates (792ea80, 70a8600).

**If it comes back:** Short PATH after install; never edit user PATH with NSIS string/registry ops; `winpath` tests (long value, no duplicate, remove one entry, `%USERPROFILE%` kept).

## 2026-12-05 — Tab, sidebar, and footer cwd out of sync

**Symptom:** After `cd`, the tab label, sidebar grouping, or footer cwd chip did not match the shell's current directory.

**Cause:** The UI did not track the shell's reported working directory on each prompt.

**Fix:** Report the shell directory on each prompt so the tab, sidebar, and footer follow `cd` (`ef439b6`).

**If it comes back:** Stale cwd in chrome; `src/shell.rs`, `terminal/osc.rs`, `terminal/backend.rs` prompt/cwd reporting.

## 2026-12-08 — Footer path and branch vanish under fullscreen TUIs

**Symptom:** In a plain shell tab, the footer cwd and branch chips disappeared while OpenCode or another alt-screen TUI ran.

**Cause:** The footer panel only mounted when `tab.cwd` was set; the chip path relied on fresh OSC 7 updates with no fallback to the pane's launch directory.

**Fix:** Keep the footer for live shell tabs; `footer::footer_cwd` uses last reported OSC 7 cwd or `TerminalSession::launch_cwd`; git polling follows that path.

**If it comes back:** Blank footer under TUIs; `footer::footer_cwd`, `footer.rs` tests, `app.rs` shell footer panel, `terminal/backend.rs` `launch_cwd`.

## 2026-12-05 — Ctrl+click link tooltip at top of pane

**Symptom:** Link URL tooltips for Ctrl+click hovered rows appeared pinned to the top of the pane instead of beside the row.

**Cause:** Tooltip anchor used the wrong vertical position for the hovered terminal row.

**Fix:** Position tooltips beside the hovered row (`42fdd56`).

**If it comes back:** Tooltips far from the link; `terminal/view.rs` link hover tooltip placement.

## 2026-12-06 — Stats heatmap scaled text and legend on wide cards

**Symptom:** On wide stats panels the **When they work** heatmap grew huge; day letters, hour ticks, and the less/more legend used scaled fonts and broke the size rhythm of other cards.

**Cause:** Prompt 41 sized cells up to 26 px and multiplied label and legend metrics by `cell / 12`.

**Fix:** Clamp cells to 9–14 px with fixed UI fonts; center the label+grid block in the card; anchor the legend to the grid’s right edge (`stats/charts.rs`).

**If it comes back:** Oversized heatmap labels; `heatmap_layout` / `draw_heatmap`; `stats::charts::tests::heatmap_cell_size_scales_with_width_and_clamps`.

## 2026-12-06 — Tab reached the PTY during paste confirm

**Symptom:** With the multiline paste dialog open, Tab was still delivered to the shell.

**Cause:** `handle_input` did not skip key events while paste confirmation was pending.

**Fix:** Block terminal key routing and focus-lock Tab while the paste dialog is open (`terminal/view.rs`).

**If it comes back:** Tab changes shell focus with paste confirm visible; `finish_paste_confirm` / `handle_input`.

## 2026-12-05 — Debug and installed Ankar shared app data

**Symptom:** Running `cargo run` while an installed Ankar was in use clobbered or mixed config, sessions, and logs under the same folder.

**Cause:** Debug and release builds both used `%APPDATA%\Ankar` (or `ankar`).

**Fix:** Debug builds use an Ankar-dev app data dir and a DEV tab bar label (`2a2ca2b`).

**If it comes back:** Installed settings change after a local `cargo run`; check app data root in `main.rs` / config path for debug vs release.

## 2026-12-06 — Idle window kept scheduling frames

**Symptom:** With nothing typing, Ankar still used about 1% of one core while unfocused (about 0.8% while focused). Minimized was already near 0% because the OS stopped delivering the timer.

**Cause:** Every frame called `request_repaint_after(1s)` so the UI could run `procs::probe` and start the next git poll. Home added a 300 ms poll even though the machine snapshot does not change until refresh. A full Toolhelp snapshot is about 10 ms, so one of those a second is the whole idle cost. Debug repaint log: after startup, 0 frames in the next 10 s.

**Fix:** No idle timer. Shell children are watched with a job completion port; the UI repaints only when a shell's child or detected agent changed. Git polls on its own thread only while the window is focused, and repaints only when the branch or file list changed. A minimized frame returns before drawing. Home polls only while the first read or a manual refresh is in flight.

**If it comes back:** Unfocused CPU near 1% of one core with a quiet prompt. Debug log `repaint: N frames in 10s` (Ankar-dev `ankar-log.txt`). Grep `request_repaint_after` for a timer that is always armed.

## 2026-12-06 — Quoted paths with spaces were not links

**Symptom:** PowerShell printed `"C:\Temp\Carpeta Con Espacios\algo.txt"` for an existing file; Ctrl+Click did nothing.

**Cause:** `link_at` stripped quotes and parsed the path, but `local_file_allowed` rejected any token containing whitespace.

**Fix:** Allow spaces in tokens that look like disk paths (`terminal/safe.rs`). Quoted-path unit test in `terminal/links.rs`.

**If it comes back:** Hover/click dead on quoted spaced paths; `local_file_allowed` vs `parse_file_path_token(..., true)`.

## 2026-12-08 — Image paste did nothing inside the terminal

**Symptom:** Ctrl+V on a copied image (OpenCode in Ankar) did nothing. Windows Terminal passes Ctrl+V through when the clipboard has no text, so the app can read the image itself.

**Cause:** egui treats Ctrl+V as a paste shortcut and, with no text, either emits `PasteImage` (ignored) or emits nothing and drops the key. File drops (`CF_HDROP`) took the same path.

**Fix:** `paste_action` keeps text as today, pastes Explorer paths (quoted when they contain spaces) through the normal paste path, and otherwise writes Ctrl+V (`0x16`, or a kitty sequence when that protocol is reporting). Right-click and Ctrl+Shift+V use the same choice.

**If it comes back:** Image paste still silent, or a copied file lands as nothing. `paste_action` / `forward_plain_ctrl_v` / `PasteImage` in `terminal/view.rs`. Kitty bytes: `ctrl_v_bytes`. modifyOtherKeys is not stored by alacritty's Term.

## 2026-12-08 — Sidebar pills and launcher badges spilled out

**Symptom:** Filter pills, the search chord, and launcher icons drew past the sidebar edge. Installed launchers had a white ring over the icon. Working dots kept requesting repaints.

**Cause:** Filter segments used a minimum width wider than a narrow column, and launcher buttons kept a fixed pitch plus a badge circle. The working glyph animated on a timer.

**Fix:** `sidebar::fit_pills` sizes pills to their text, wraps, and ellipsizes a single too-wide pill; narrow columns show counts. Launchers are monochrome dot glyphs in pills with no badge. Working is three static dots.

**If it comes back:** Chrome past the sidebar edge at width 180. `fit_pills` tests; launcher paint in `sidebar.rs`.

## 2026-12-09 — Black flash when a pane grows

**Symptom:** After the sidebar closed or a split grew, a new strip on the right flashed pure black for one frame under a fullscreen TUI (e.g. OpenCode).

**Cause:** On grow the grid/PTY resize could wait on the 80 ms debounce while the pane rect was already larger, so the snapshot had fewer columns than the layout. The pane base fill used anti-aliased `RectShape` while cell backgrounds used solid meshes, letting the `#000` chrome show through the gap.

**Fix:** `TerminalSession::resize` treats a larger wanted size as immediate (same frame as the rect); tile the full pane with `push_solid_rect` and the terminal background; extend edge backgrounds to the layout grid size; keep `snapshot.size` in sync while holding the pre-redraw frame.

**If it comes back:** Black strip on pane grow; `TerminalSession::resize` grow path; `paint_grid` base fill and `paint_edge_backgrounds` layout dims.

## 2026-12-09 — Archived opened as a gray panel

**Symptom:** Expanding Archived showed a gray bordered card, a header "Archived (0)", and a chevron on the card corner. The Files glyph in the Sessions/Files switch sat off its label. Filter pills stayed small in a wide sidebar. Launcher pills were filled gray.

**Cause:** The drawer painted a `SURFACE_1` card over the session list. Switch icons were centered on the font box, not the glyph. Filters sized to their text. Launchers used `SURFACE_1`.

**Fix:** Archived expands inline above the launchers (chevron in the footer row). Switch glyphs align to the label ink. Filters are one equal-width row. Launchers are black with a 1 px border.

**If it comes back:** A gray card when Archived is open, or the Files glyph off its label. `draw_archived_inline` and the switch paint in `sidebar.rs`.

## 2026-12-18 — Spanish Settings controls cut off at the right edge

**Symptom:** In Spanish, "Ruta personaliza…", "Sonido de W…" and "Abrir carpeta de regis…" were clipped; the guard was English-only and ignored text cut by its own clip.

**Cause:** `settings_controls::row` capped the control slot at a fixed 280 px and clipped it there.

**Fix:** The slot takes the width the row text leaves free (min 280); shorter Spanish labels. The guard runs En and Es and flags galleys wider than their clip.

**If it comes back:** `settings_content_stays_inside_the_panel` (look for "clipped").

## 2026-12-10 — Files “Open files in” segmented control past the settings content panel

**Symptom:** Headless settings layout guard reported painted rects ~55 px past the content column on the Files page at 900 / 1280 / 1920.

**Cause:** The three-label segmented control was wider than the row control slot; labels and focus chrome were measured against the content panel rect, not the clip alone.

**Fix:** Clamp row control width to `available_width`, clip the control slot, cap segmented width, and shorten the Files segment labels so the control fits.

**If it comes back:** `settings_content_stays_inside_the_panel` on `files`; `settings_controls::row` and `draw_files` segmented labels.

## 2026-12-09 — Layout guard used the clip rect as the sidebar

**Symptom:** Chrome crossed the sidebar card while `layout_guard` stayed green. The column clip is larger than the card (`CHROME_INSET`), so a clip check never sees it.

**Cause:** Shapes were tested against `clip_rect`. The plus button, search field, Sessions/Files switch, and archived close sit in that gutter.

**Fix:** The sidebar pass compares focusable widget rects, painted shapes, and text-galley boxes to the card, not the clip. Launcher buttons stay inside the card. The test is ignored until the gutter is fixed.

**If it comes back:** Plus button or the view switch past the card at width 220, 280, or 340. `sidebar_content_stays_inside_the_panel` in `layout_guard.rs`.

## 2026-12-09 — Files on Home did not open the viewer

**Symptom:** With Home focused, clicking a file in the Files sidebar loaded nothing; the viewer never appeared.

**Cause:** The central panel returned after painting Home and never handled `files.just_opened` or pinned `pane_tab` to a terminal tab.

**Fix:** `layout::home_file_viewer_tab_index` picks the last active terminal tab (or none when there are no tabs); `AnkarApp::focus_file_viewer_from_home` leaves Home, opens a tab when needed, and attaches the viewer pane there.

**If it comes back:** File click on Home with a terminal tab already open. `home_file_viewer_tab_index` tests; `focus_file_viewer_from_home` in `app.rs`.

## 2026-12-09 — Viewer jump landed mid-pane

**Symptom:** Ctrl+Click on `file:42` opened the viewer and the gray row faded, but the line sat in the middle of the pane instead of about a third from the top.

**Cause:** `vertical_scroll_offset` used font `row_h` and the body height. `show_rows` steps by `row_h + item_spacing.y`, and `ui.horizontal` reserved `interact_size.y` (26 px) with cross-align Center, so the painted row was taller than the offset assumed. The jump was consumed on that frame.

**Fix:** `jump_offset` puts the row top at one third of the viewport and clamps to the file. Rows are exactly `row_h` tall (no extra vertical spacing); the highlight is that rect. The offset is applied once, after the viewport height is known.

**If it comes back:** Target line centered after Ctrl+Click. `jump_offset_puts_the_row_a_third_down_and_clamps`; `draw_pane` must keep `item_spacing.y = 0` before `show_rows` and `allocate_exact_size` of `row_h`.

## 2026-12-09 — Session context menu items did nothing

**Symptom:** Right-click a session, then Rename, Pin, Archive, or Close. The menu closed and the session did not change. Pin did not move the row into the Pinned group.

**Cause:** `Response::context_menu` closes when the parent row reports `clicked()`, and that close happens before the menu buttons run. Row widgets also used egui's auto id, which changes when a row above adds a hover control, so the open menu was no longer the widget that received the press.

**Fix:** Each row interacts with `Id::unique(("session_row", tab.id))`. The menu is a `Popup` that stays up until an item is chosen; `session_menu_action` maps Pin and Unpin to toggle-pin, which already moves the tab into the pinned group.

**If it comes back:** Menu item click leaves the session where it is. `session_menu_action` tests; `session_context_menu` in `sidebar.rs`.

## 2026-12-09 — Home PINNED ignored pinned sessions

**Symptom:** A pinned session was open, Home PINNED was empty, and RECENT showed one project card whose subtitle was "— · N sessions".

**Cause:** Home built cards only from `config.pinned_projects` and open project names. A session pin lives on the tab (`tab.pinned`), the same flag the sidebar uses. With no git branch the subtitle was an em dash, and the count string was always plural.

**Fix:** PINNED lists pinned sessions, then pinned projects. RECENT lists the other sessions (newest first) and their projects. `card_subtitle` uses the age when there is no branch, and "1 session" / "N sessions".

**If it comes back:** Pinned session missing on Home. `card_subtitle_uses_age_and_a_singular_session`; `home_sections` in `home.rs`.

## 2026-12-09 — Focused idle CPU was the 5 s git poll

**Symptom:** With a quiet shell focused, Ankar used about 1.4% of one core. Unfocused was about 0%.

**Cause:** `GitWatch` ran `git status` every 5 s while the window was focused.

**Fix:** One `ankar-git` thread per open repo waits on `ReadDirectoryChangesW` for the work tree and `.git`. Events only under `.git/objects`, `target/`, or `node_modules/` do not refresh. A real change runs git after 300 ms, off the UI thread, and repaints only if the branch or file list changed. A 60 s poll remains while focused. The thread stops when the last tab for that root closes.

**If it comes back:** Focused idle near 1% of one core with a quiet tree. `git_watch` debounce and the post-status event drain; `docs/ram.md` § Idle CPU 2026-12-09.

## 2026-12-09 — Sidebar slide must not resize the PTY every frame

**Symptom:** Hiding or showing the sidebar would resize the terminal on every animation frame.

**Cause:** `TerminalSession::resize` applies immediately when the grid grows. A shrinking sidebar makes the pane grow, so each width step would hit the PTY.

**Fix:** The ~200 ms width slide calls `hold_layout(true)` and `request_repaint` only while `motion::slide` is running. `resize_now` runs once when the slide finishes. Other motion uses the same rule: repaint only while `sample` / `toast_motion` / `animate_bool` says the value is still moving.

**If it comes back:** ConPTY resize log spam while the sidebar animates. `sidebar_drawn_width` must hold layout until `sidebar_slide` is `None`.

## 2026-12-09 — Gray fills and a red heatmap peak at rest

**Symptom:** Toasts, the find bar, paste and link dialogs, Home's prompt, stats cards, and the file-drop scrim sat on `#111` or `#181818` with no selection. The usage heatmap painted its busiest hour red.

**Cause:** Those paints reused `SURFACE_1`, `CHIP_BG`, or `BUTTON_BG` as a resting fill, and `heat_color` returned `NEEDS` for the peak cell. Gray is only for hover or selected; red is only for something that needs you.

**Fix:** Resting controls and cards are `#000` with a 1 px `#262626` stroke. The heatmap stays on the `#262626`→`#EDEDED` ramp. Settings was not restyled (prompt 51).

**If it comes back:** A card or chip that is gray before hover. `docs/visual-audit.md`; `heat_color` in `stats/charts.rs`.

## 2026-12-09 — Settings reset pill drew its icon after the label

**Symptom:** "Reset section" and "Reset all" showed the refresh mark on the right of the words. The mockup puts it on the left.

**Cause:** The page header lays out right-to-left so the pill sits on the right. `outline_button` used `Ui::horizontal`, which follows that direction, so the icon was placed first from the right.

**Fix:** The pill's contents use an explicit left-to-right layout.

**If it comes back:** Refresh glyph on the right edge of the Reset pill. `outline_button` in `settings_controls.rs`.

## 2026-12-10 — Session context menu covered the window

**Symptom:** Right-click on a sidebar session row looked like no menu. The menu id was open, but Rename, Pin, Archive and Close did nothing. Home cards had no menu.

**Cause:** `session_context_menu` only called `set_min_width`. egui's first popup frame is a sizing pass: the area is not interactable and, without a fixed width, grows to the window. The menu rect was the content area, so clicks missed the rows. Home never opened that popup.

**Fix:** `Popup::width(180)` and `set_width(180)`, anchored at the bottom start of the pointer. The row widget still opens from a real secondary click. Home cards use the same menu. Esc is consumed while it is open.

**If it comes back:** Menu rect nearly as wide as the window, or Pin does nothing after a right-click. `session_context_menu` in `sidebar.rs`. Test: `right_click_on_the_session_row_opens_the_menu_and_pins`.

## 2026-12-10 — Settings Appearance preview drew over the page title

**Symptom:** Scrolling Appearance still painted the preview box over the title, subtitle, and Reset pill after the prompt 52 clip attempt.

**Cause:** Header and scroll shared one `Ui`. `ui.horizontal` (Center cross-align) and `ui.min_rect().bottom()` did not give a hard scroll rect; `draw_preview` also painted with a painter whose clip still reached the header band.

**Fix:** Fixed `header_rect` at the top of the content column; scroll gets a rect strictly below with `set_clip_rect(scroll_rect)`. Header is drawn after the scroll with an opaque `#000` fill. Preview galleys use `ui.clip_rect()`. Screenshot tool: `--scroll <px>`.

**If it comes back:** Preview over "Appearance" after scroll. `draw_content` / `draw_preview` in `settings.rs`. Capture with `--scroll 200`.

## 2026-12-11 — Release workflow failed on a dated CHANGELOG heading

**Symptom:** `Release` run for v0.2.0 passed the gate and built the installer, then died in **Release notes** with `Missing CHANGELOG.md section ## 0.2.0`.

**Cause:** The awk matcher required `^## <version>$`. `CHANGELOG.md` uses `## 0.2.0 — 2026-12-11`, so nothing matched.

**Fix:** Match a version prefix and allow trailing text: `^## <version>([[:space:]]|$)` (`cad0756`). Re-run with `gh workflow run Release -f tag=v0.2.0`.

**If it comes back:** Release notes step fails right after **SHA256SUMS**; check the CHANGELOG heading and the awk pattern in `.github/workflows/release.yml`.

## 2026-12-15 — Notifications popup overlapped with dot-matrix state

**Symptom:** Bell popup drew a big dot-matrix "WAITING" over the message, with a ghost project name under the body.

**Cause:** Rows used `paint_status_label` (footer dot-matrix) at a fixed `ROW_H` and stacked time·tab on one line without measuring galley heights.

**Fix:** Three measured lines — status dot + dim state + relative age; message; tab name. No dot-matrix in the popup. Click marks read (`inbox_row_height` test).

**If it comes back:** Overlapping inbox text; `row` / `inbox_row_height` in `inbox.rs`.

## 2026-12-15 — Agent finished with no inbox entry

**Symptom:** OpenCode finished (sidebar red "needs you"), but the notifications popup stayed empty and no Windows toast appeared.

**Cause:** Inbox push was gated by `in_app_toasts` and the long-job threshold, so short runs never recorded. Windows toast also bailed when the window was focused, ignoring an inactive tab.

**Fix:** `agent_finish_notify` always records the inbox on working→waiting (when notify-waiting is on); Windows toast still needs long job + notifications + unfocused-or-inactive-tab.

**If it comes back:** Empty popup after Waiting; `agent_finish_notify` / `StatusTracker::tick` in `status.rs`.

## 2026-12-15 — Settings search box would not accept typing

**Symptom:** Clicking "Search settings" (or Search shortcuts) did not let you type; text sat high in the outline.

**Cause:** `draw_pane` called `request_focus` on the settings pane id every frame while `self.focused`, stealing focus from TextEdit. Search pills also lacked a stable id, zero margin, and full-height vertical align.

**Fix:** Only take pane focus when nothing else is focused (or the pane already has it). Search pills use stable ids, `Margin::ZERO` + `LEFT_CENTER`, click-to-focus; shortcuts width capped at 360.

**If it comes back:** Settings search ignores keys; `draw_pane` focus gate in `settings.rs`; `search_pill_sized` in `settings_controls.rs`.

## 2026-12-15 — Project-tree session rows showed no name

**Symptom:** Under an expanded project, session rows showed only the status dot and age; the title was blank.

**Cause:** Tree rows move the status glyph to the left, but `text_end` still used that left-side `status_center`, so title width was zero. Selected rows also used a solid `#181818` fill.

**Fix:** End tree-row titles at the right inset (age/actions). Selected: `#000` fill, `#262626` outline, white name; unselected muted. `shown_name` falls back to profile title then "Terminal".

**If it comes back:** Blank names under a project; `draw_session_row` tree `text_end` in `sidebar.rs`; `shown_name` in `layout.rs`.

## 2026-12-16 — Popups flashed about once a second while open

**Symptom:** The folder picker (and any popup or menu) flashed and its rows jumped slightly every ~1 s; the selection looked like it blinked.

**Cause:** `apply_popup_open_anim` reset the opening instant whenever it was older than 1 s, even while the popup stayed open. Age zero means opacity zero plus the slide offset, so the fade replayed forever.

**Fix:** `popup_open_start` keeps the start while frames keep coming and restarts it only after frames ran without the popup (closed and reopened).

**If it comes back:** Popup or menu blinking while open; `popup_open_start` in `ui_theme.rs`; test `popup_open_start_survives_seconds_but_restarts_after_a_frame_gap`.

## 2026-12-16 — Folder picker lit a row and "Open here" at the same time

**Symptom:** Hovering "Open here" in the new-session folder picker left the last folder row lit behind it, so two things looked selected.

**Cause:** Row fill follows the keyboard selection, which hovering the button never cleared; the button drew its own hover fill on top of that.

**Fix:** `row_shown_selected` hides the row fill while "Open here" is hovered (state from the previous frame). The selection itself is kept, so Enter still opens that folder.

**If it comes back:** Two lit rows in the picker; `row` and `session_open_here` in `dir_picker.rs`; test `selected_row_hides_while_the_pointer_is_on_open_here`.

## 2026-12-16 — Windows toast showed "Windows PowerShell"

**Symptom:** Agent-finished toasts appeared, but the sender was labeled "Windows PowerShell" with the PowerShell icon.

**Cause:** `notify-rust` falls back to PowerShell's `POWERSHELL_APP_ID` when no `app_id` is set, and Ankar never registered its own AUMID with Windows.

**Fix:** `notify::APP_ID` ("MtGhozt.Ankar") is set on the process at startup via `SetCurrentProcessExplicitAppUserModelID`, passed to the toast as `app_id`, and registered by the installer under `HKCU\Software\Classes\AppUserModelId` with DisplayName/IconUri. Unregistered dev runs fall back to the default host.

**If it comes back:** Toast still says PowerShell; `notify.rs` `APP_ID` / `register_app_id`, installer `AppUserModelId` key; test `aumid_is_wired_everywhere`.

## 2026-12-16 — Typing went into both settings search boxes

**Symptom:** On the Keyboard page, typing e.g. "clo" appeared in both "Search settings" (nav) and "Search shortcuts" at once.

**Cause:** Both pills bound to `self.query`, so one focused TextEdit updated the string both painted. Distinct egui Ids alone were not enough. A struct-field-only test also missed egui focus sharing.

**Fix:** Separate `query` / `shortcut_query`; stable Ids `settings_search` and `keyboard_search`; clicking one surrenders the other. Regression `typing_goes_to_the_focused_search_box_only` drives a Context frame, clicks, and `Event::Text`.

**If it comes back:** Both boxes show the same keys; `search_pill_sized` ids / surrender in `settings_controls.rs`; `draw_keyboard` must use `shortcut_query`.

## 2026-12-18 — Junie and Copilot never posted "finished working"

**Symptom:** Junie in a tab gave no inbox entry or toast when it finished; only OpenCode did.

**Cause:** Detection was fine (`junie.exe`, and `copilot.exe` under its node shim, were in `procs::KNOWN`), but the finish notification fired only on OSC 7501 working→waiting, which only OpenCode sends.

**Fix:** `status::agent_working`: agent tabs without a report notify on the guessed Working→Waiting edge. Copilot's OSC `9;4` progress (`osc::parse_progress`) counts as a report in agent tabs only. Display names "Junie" / "Copilot".

**If it comes back:** Check `agent_working`, `AgentInfo::progress`, and that `tab.detected` is set (`procs::agent_under`).

## 2026-12-18 — Junie silent on finish; Copilot stuck in Working after replying

**Symptom:** Junie's tab turned Waiting but the bell stayed empty and no toast fired. Copilot stayed Working long after its reply.

**Cause:** Junie (read from its jar) sends OSC 7501 only with `JUNIE_PROGRAM_STATUS` set or when the terminal answers `7501;?`, and OSC 9;4 only to known terminals (its "blocked" is `9;4;4;100`), so Ankar guessed. The Windows toast also needed the 30 s long-job threshold. Copilot writes `9;4;3` / `9;4;0` and a lone BEL on `session.idle`; its `9;4;0` comes late, and the progress branch ignored the bell and had no timeout.

**Fix:** PTY env `JUNIE_PROGRAM_STATUS=on`; 7501 `blocked`/`done`/`error` = idle; `9;4;4` = not busy. A bell or `waiting_timeout_secs` of silence ends a 9;4 turn (`clear_progress`). `agent_finish_notify`: "agent waiting" alone toasts; turns under 1 s of output (empty Enter) post nothing.

**If it comes back:** `status.rs` progress branch / `agent_finish_notify`; `osc.rs` `parse_progress` / `apply_report`; Junie's env var name in `backend.rs`.
