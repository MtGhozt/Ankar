# Error journal

Product bugs whose cause is not obvious from the code. Newest last. One entry: symptom heading,
cause, and where to look if it comes back. Process lessons live in `LESSONS.md`.

## Staircase output after a resize

Grid and PTY resized at different times. One `apply_size` changes grid then PTY together behind
an 80 ms debounce; a larger size applies at once (no black strip on grow). Never resize the PTY
outside `terminal::resize`, from the scrollback cap, or on every frame of the sidebar slide
(`hold_layout` until `sidebar_slide` is `None`). Tests: `terminal::resize::tests`.

## Bold text rendered dim

`Flags::DIM_BOLD` is `DIM | BOLD`, so `intersects(DIM_BOLD)` is true for bold alone. Test `DIM`
on its own (`terminal::view`).

## Dashed box drawing and seams between rows

Font glyphs at fractional positions do not tile. Box/block glyphs are rects snapped to device
pixels; the pane base is tiled with `push_solid_rect`, not anti-aliased `RectShape`.
Test: `block_rects_share_whole_pixel_edges`.

## Windows ConPTY swallows terminal queries (Junie light theme, no Copilot pills)

The inbox `conpty.dll` strips OSC 10/11/4 and DA. Ankar ships Microsoft's ConPTY in
`vendor/conpty`; `build.rs` copies `conpty.dll` and `x64\OpenConsole.exe` beside `ankar.exe`.
The startup log names the ConPTY in use.

## `ctx.fonts()` in `AnkarApp::new` panics in release

egui 0.37 has no fonts until the first `Context::run()`. Measure fonts on the first frame.

## Console hosts leak or tab close freezes the UI

`ClosePseudoConsole` can block while the host writes, and `ProcessConsoleHostProcess` (ntdll
class 49) returns Ankar's own pid, so there is no OpenConsole pid to kill. Teardown runs on a
background thread: kill the shell, always join the PTY thread (2 s cap), close the pseudoconsole.
Ankar sits in a job with `KILL_ON_JOB_CLOSE | BREAKAWAY_OK` (no silent breakaway).
Ignored test: `close_session_reaps_its_console_host`.

## Child exit left a frozen grid and no log

The PTY thread logs exit (id, code, uptime, last 20 lines) and the pane shows "Process exited —
Enter to restart".

## TUI rows taller than the text; first-row pills twice as tall

Cell height is Hack's OS/2 typo box (not hhea), galley shifted so glyph top = row top. Row 0 is
flush with the pane top; nothing above or below the grid gets cell colours, only side padding
copies the edge cell.
Tests: `hack_cell_uses_the_typo_box…`, `edge_cell_background_covers_padding_and_remainder`.

## Stats or viewer rows taller than expected

`ui.horizontal` is cross-aligned Center and reserves `interact_size.y`, so rows grow to the
remaining height. Stats measures `available_width()` once and sizes rows via `stats_layout`;
the viewer keeps `item_spacing.y = 0` and `allocate_exact_size(row_h)` before `show_rows`.

## Footer / tab / sidebar cwd out of sync

A picker `cd` emits no OSC 7, and TUIs stop prompt reports. Shells report cwd on each prompt;
`dir_picker::cwd_follow` keeps a pending `cd` target shown; `footer::footer_cwd` falls back to
`TerminalSession::launch_cwd`.

## Release `--version` printed nothing

GUI subsystem has no console. `--version`/`--help` call `AttachConsole(ATTACH_PARENT_PROCESS)`.

## Installer truncated the user PATH

NSIS strings cap at 1024 chars. Never edit PATH from NSIS; the installer calls
`ankar.exe --path-add/--path-remove` (`winpath`, keeps `REG_EXPAND_SZ`).

## Debug and installed Ankar shared app data

Debug builds use `Ankar-dev`. `APPDATA` does not redirect known folders: use `ANKAR_CONFIG_DIR`.

## Idle CPU near 1 % of a core

An always-armed `request_repaint_after` or a timed git poll. No idle timer: shell children are
watched by a job completion port; git uses `ReadDirectoryChangesW` per repo (300 ms debounce,
60 s poll only while focused). Debug log `repaint: N frames in 10s`; grep
`request_repaint_after`. Motion repaints only while the value is still moving.

## Tab reached the PTY during paste confirm

`handle_input` must skip keys while the paste dialog is open (`terminal/view.rs`).

## Quoted paths with spaces were not links

`local_file_allowed` rejected whitespace; disk-looking paths may contain spaces (`terminal/safe.rs`).

## Image paste did nothing inside the terminal

egui eats Ctrl+V when the clipboard has no text. `paste_action` forwards a raw Ctrl+V (`0x16`, or
kitty bytes) so the app reads the image itself; Explorer files paste as quoted paths.

## Chrome drew past its panel while `layout_guard` was green

Clip rects are larger than the visible card or slot, and galleys intersected with their clip
hide cut-off text. Guards compare against the panel rect and flag galleys wider than their clip.
Settings rows: the control slot takes the width the label text leaves free (min 280 px); the
guard runs English and Spanish at 900 / 1280 / 1920 (`settings_content_stays_inside_the_panel`).

## Session context menu items did nothing / menu covered the window

`Response::context_menu` closes before its buttons run, auto ids shift when a row gains a hover
control, and egui's first popup frame is a non-interactive sizing pass that grows to the window.
Rows use `Id::unique(("session_row", id))`; the menu is a `Popup` with `width(180)`.
Test: `right_click_on_the_session_row_opens_the_menu_and_pins`.

## Settings reset pill drew its icon after the label

`Ui::horizontal` follows the parent's right-to-left layout. Use an explicit left-to-right layout
inside the pill (`outline_button`).

## Appearance preview drew over the page title

Header and scroll shared a `Ui`. The scroll gets its own rect with `set_clip_rect`; the header is
painted after it on an opaque fill. Capture with `--screenshot --scroll 200`.

## Release workflow failed on a dated CHANGELOG heading

The notes step matches `^## <version>([[:space:]]|$)`; headings are `## 0.2.0 — date`.

## Settings search ignored typing, or typed into both boxes

`request_focus` every frame stole focus, and both pills bound one string. Take pane focus only
when nothing else has it; `query` and `shortcut_query` with stable ids.
Test: `typing_goes_to_the_focused_search_box_only`.

## Project-tree session rows showed no name

Tree rows move the status glyph left but `text_end` still used it. `draw_session_row` tree
branch in `sidebar.rs`.

## Popups flashed about once a second while open

`popup_open_start` must keep the start instant while frames keep coming
(`popup_open_start_survives_seconds_but_restarts_after_a_frame_gap`).

## Popup border squished while opening

`ui.add_space(slide)` inside the frame changed its height for 120 ms. The open motion now
shifts the whole layer (`transform_layer_shapes_after_rounding`) from an `on_end_pass` hook,
because a layer transform only reaches shapes already painted (`popup_open_moves_rigidly_then_stops`).

## Windows toast labelled "Windows PowerShell"

`notify-rust` falls back to PowerShell's AUMID. `notify::APP_ID` is set on the process, passed
to the toast, and registered by the installer (`aumid_is_wired_everywhere`).

## Agent blocked state reported as finished (OpenCode, Junie, Copilot)

OSC 7501 `blocked` is distinct from idle; preserve its `kind` so status can report needs-you
without changing the shared `Waiting` status. OSC `9;4;4` is paused, not stopped: Junie uses it
while waiting for approval. `status::tick` trusts progress only in named agent tabs. Keep inbox
recording independent of toast settings and the long-job threshold; turns under 1 s post nothing.
See `osc::apply_report`, `osc::parse_progress`, and `status::agent_finish_notify`.

## Command Palette Enter does nothing after filtering

`selected` kept its old index when the query narrowed the list, so `flat.get(selected)` was
`None`. `CommandPalette::navigate` clamps it to the filtered length every frame
(`palette::tests`).

## Clicking WSL in a menu opens nothing

The spawn cwd was translated to `/mnt/c/...` and handed to ConPTY, so `CreateProcess` failed
("directory name is invalid") and the menu dropped the error. Pass the Windows cwd; `wsl.exe`
starts in the matching `/mnt` path itself. `win_path_to_wsl` is only for text typed into the shell.
Test: `wsl_menu_profile_opens_a_tab_with_a_windows_cwd`.

## Tab rename caret pokes out of the active pill

A `TextEdit` is never shorter than `spacing.interact_size.y` (20 px), taller than the tab
font row, so it overflowed its centred slot. `tab_rename_field` centres a one-row rect on the
pill and clamps `interact_size.y` to it. Test: `rename_field_sits_centred_inside_the_pill`.

## Dot-matrix title snaps when toggled back mid-morph

Going back to the old word cleared the morph. `dotmatrix::retarget` reverses it in place
(`t = 1 - t`); `ease_in_out_cubic` is symmetric so no dot moves. Test:
`rapid_toggle_mid_morph_reverses_without_moving_a_dot`.

## Win32 input-mode TUIs ignored Escape, Tab, and Ctrl keys

The key event carried `UnicodeChar = 0` for these presses, so console TUIs saw no control
character. `terminal::bindings::win32_input_bytes` now fills the standard Unicode value on key
down and keeps key-up at zero. Tests: `win32_input_mode_encodes_escape_tab_and_ctrl_unicode`.

## Ctrl+C leaked after copying; Alt+Tab could reach the PTY; bare Ctrl/Alt broke input

The terminal view skipped clipboard key events only in win32 mode. Alt+Tab matched the generic
Tab binding, while Windows `WM_SYSCHAR` is passed through winit as printable text. Later, bare
Ctrl cleared the selection and bare Alt typed `@`: ConPTY turns win32-input-mode on in plain
shells, and unmapped keys (all modifiers) went out as a VK=0 record that `write_now` treated as
input and PSReadLine read as NUL (`^@`). Now unmapped keys write nothing (or plain text),
modifiers never pair with text, and `TerminalSession::write_key` sends a release only after its
own press (cleared on focus loss) without touching selection or scroll.
Tests: `win32_bare_modifiers_send_nothing_but_unmapped_text_survives`,
`win32_release_is_sent_only_after_its_press`,
`bare_ctrl_keeps_selection_and_ctrl_c_copies_without_sending`, `modifier_keys_never_pair_with_text`.

## Holding Ctrl+Shift+T opened many tabs

egui's `consume_key` matches key repeats, so `Keymap::poll` ran every repeat. `Action::repeats`
now decides per action (tab/pane cycling and font zoom repeat); other repeats are consumed and
dropped. Test: `held_one_shot_chords_are_consumed_without_repeating` (egui sets `repeat` itself
from key-down state, so the test presses in one frame and repeats in the next).

## New CLI missing from shells opened by an existing Ankar process

The child environment was snapshotted once at startup. `shell::child_environment` now reads and
merges the System/User registry values for each spawn, falling back to the filtered process
environment if registry access fails. Test: `child_environment_reads_updated_user_path_on_each_spawn`.
Logon-time variables (ProgramData, ProgramFiles*, SystemDrive, PATHEXT, PROCESSOR_*, ...) are not
in those keys and were dropped by `env_clear`, breaking `cc-rs` (`cl.exe` not found) inside Ankar;
they are now in `KEPT_ENVIRONMENT`, and the inherited USERNAME beats the system key's `SYSTEM`.
Test: `child_environment_keeps_windows_logon_variables_and_inherited_username`.

## Ctrl+Shift+Space freezes the UI

`handle_shortcuts` re-entered egui Context under `ui.input_mut`; collect shortcuts under the lock, then dispatch only after it is released.

## File viewer pinned at top (would not scroll)

Commit `95f0a99` computed `scroll_id = child.make_persistent_id(IdSalt::new(...))` and passed that `IdSalt` to `ScrollArea::id_salt`, which hashes it a second time in egui 0.37. `State::load` always returned `None`, so calling `.vertical_scroll_offset(0.0)` every frame pinned the view to 0. Now `ScrollArea` owns its offset, we save `out.id`, and set `.vertical_scroll_offset` only on a jump or arrow/Page key. Tests: `viewer_scrolls_with_wheel_and_stays_put`, `viewer_pagedown_and_arrows_move_from_current_offset`, `viewer_line_jump_lands_without_pinning_and_normal_open_starts_at_top`.

## Mouse wheel scrolled the focused terminal from anywhere

The non-mouse-reporting `Event::MouseWheel` arm in `terminal::view::handle_input` lived inside the keyboard loop (gated only on `keyboard_focus`) and never checked whether the pointer was over the pane. Wheel events over the sidebar, viewer, changes pane, chrome, or popovers also scrolled the focused terminal. Now wheel handling runs before the keyboard gate, guarded by `response.dragged() || (response.hovered() && !over_search_bar)` (and `!modifiers.command`), so only the pane under the pointer (or actively being dragged) scrolls without stealing focus. Tests: `wheel_scrolls_only_pane_under_pointer`, `wheel_continues_during_selection_drag`.

## `0xc0000008` (`STATUS_INVALID_HANDLE`) during ConPTY teardown

`ChildExitWatcher::drop` in `vendor/alacritty_terminal/src/tty/windows/child.rs` called non-blocking `UnregisterWait`, returning while the threadpool wait / `child_exit_callback` (`GetExitCodeProcess`) still held `child_handle`. `conpty_teardown_worker` in `src/terminal/backend.rs` then called `close_child_handle` on a copied raw handle (even on the 2 s join timeout path), closing it under the active wait. `proc_info.hThread` from `CreateProcessW` was also leaked. Now `conpty.rs` closes `hThread` immediately and hands `hProcess` to `ChildExitWatcher::new_owned`, which unregisters synchronously via `UnregisterWaitEx(wait, INVALID_HANDLE_VALUE)` before calling `CloseHandle` once; `close_child_handle` and `TerminalSession::child_handle` are removed.

## Command palette opened tiny, jumped size, and ignored label clicks

`egui::Area` had no primed/fixed size while `ScrollArea::vertical().max_height(320.0)` used default `auto_shrink([true, true])`, so the box shrank to a few rows or narrower than the popup and persisted that small `AreaState::size`. Rows also used `ui.label(...)` inside a `Frame` with `row.response.interact(Sense::click())`, so selectable labels showed the I-beam cursor and swallowed clicks. The search row's `ui.horizontal` mismatched the icon and `TextEdit` baselines. Fixed with primed outer `AreaState::size`, `auto_shrink([false, false])`, painted non-selectable rows as one `Sense::click()` target, a vertically centered child `Ui` for `TextEdit`, and movement-gated pointer hover. Tests: `box_size_stays_fixed_with_many_one_and_no_results`, `click_on_row_label_text_runs_command`, `arrow_navigation_scrolls_selected_row_into_view`, `stationary_mouse_does_not_override_arrow_selection`.

## Lowercase `cd` split a Windows folder into a second sidebar project

`persist::project_key_for` stored `cwd` verbatim (no slash/trailing-separator normalization or on-disk casing lookup), and `sidebar` / `home` / `agent_history` compared `project_group_key` and `expanded_projects` case-sensitively. Typing `cd c:\programacion\terminal` created a separate `terminal` group with empty Previous history. Fixed with `persist::normalize_project_path`, `persist::same_path_ci`, local-only `fs::canonicalize` inside `project_key_for` (skipping UNC paths), and case-insensitive `project_group_id` / `same_project_group` grouping that prefers real/non-lowercase casing for display. Tests: `windows_project_key_normalizes_case_slashes_and_trailing_sep`, `windows_paths_differing_in_case_or_slashes_merge_into_one_group_and_share_history`.

## Project key test failed with Windows 8.3 temp paths

The test compared `project_key_for`'s canonicalized path to the raw `temp_dir()` spelling. On CI, the temp path can use an 8.3 name while canonicalization returns the long name; expected paths now use `canonical_local_path`. `positional_png_is_treated_as_launch_path_not_screenshot` in `src/main.rs` had the same mismatch and now compares against `strip_verbatim_prefix(&std::fs::canonicalize(&root).unwrap())`.

## `Ctrl+Shift+V` sent CSI u (`\x1b[118;5u`) on an empty clipboard in Kitty mode

`apply_user_paste` treated an empty clipboard (`PasteAction::PassKey` with `has_other = false`) the same as an image/non-text clipboard and called `paste_image_or_key` -> `session.write(ctrl_v_bytes(mode))`, leaking `\x1b[118;5u` into Kitty-mode PTYs (and making `e2e_kitty_ctrl_shift_copy_paste_do_not_send_csi_u` fail on `windows-latest` where the clipboard is empty). `apply_user_paste` now ignores `PassKey` when `clip.has_other` is `false` (plain `Ctrl+V` via `forward_plain_ctrl_v` still passes through), and the test isolates the clipboard with `with_test_clipboard` covering both empty and text states.

## `/new` did not update the tab title or Previous live

Several gaps blocked live updates after `/new`: (1) `TerminalSession::write_now` checked only `\r`, missing `win32-input-mode` plain Enter (`\x1b[13;28;13;1;0;1_`), and active guess-busy tabs never scheduled their quiet-timeout repaint; (2) `sync_agent_sessions` checked the agent DB only once at `turn_events.ended` instead of scheduling short one-shot re-checks (+2 s/+5 s) for late DB writes/title updates; (3) `merge_agent` was gated on `any_switched` instead of `any_changed || has_loaded()`; (4) pre-prompt-95 resumed tabs stored the old session title in `custom_title`, blocking live rename; (5) `agent_started_ms` fell back to `i64::MAX`, `sync_agent_sessions` skipped `tab.command` fallback, and `normalize_epoch_to_ms` mis-scaled microsecond epochs. Fixed with `is_submit_bytes`, `TurnEvents::next_timeout_in`, `SessionRechecks`, `Tab::clear_stale_resumed_custom_title`, `spawned_ms` fallback, and `merge_agent` on changes.

## Reveal in Explorer opened Documents/OneDrive instead of selecting the file

`explorer_reveal_argv` passed raw `path.display()` to `explorer.exe /select,"..."`, keeping forward slashes (`/`) from `file://` links or terminal output and `\\?\` verbatim prefixes from `std::fs::canonicalize`. Explorer does not recognize those inside `/select,` and falls back to the user's default Documents/OneDrive folder. Now `normalize_explorer_path` converts `/` to `\`, strips `\\?\` / `\\?\UNC\`, collapses duplicate separators, and trims trailing `\` except on drive roots; `reveal_in_explorer` and `open_with_default_app` also canonicalize first (falling back to the raw path). Test: `explorer_reveal_argv_normalizes_forward_slashes_and_verbatim_prefixes`.

## Home dashboard cards overflowed on long titles

`home::project_card` painted `&card.name` and `&card.subline` with unconstrained `painter.text(...)`, so long session titles spilled outside the card's right border, and `card_grid` used `.max(min_w)` without clamping to `content_w`. Now `project_card` ellipsizes both lines with `sidebar::ellipsize` to `rect.right() - pad - x`, and `card_grid` clamps `card_w` with `.min(content_w)`. Test: `home_project_card_ellipsizes_long_title_and_subtitle_inside_card`.

## Reopening Ankar started a blank agent conversation while keeping the old tab title

Command-launched agent tabs (e.g. pinned Antigravity launchers with `& 'agy'`) updated `tab.resumed_session_id`, `tab.title`, and `tab.session_name` as sessions were discovered or switched via `/new`, but never updated `tab.args`, `tab.command`, or `tab.pane_launch`. Restarting Ankar therefore showed the old conversation's title while spawning a fresh blank conversation (or a stale pre-`/new` id). Now `Tab::sync_resume_launch` keeps command-launched agent args synced to the validated current session id, and `persist::restore_tab` upgrades stale saved agent launcher args on restore when `resumed_session_id` is valid. Tests: `sync_resume_launch_updates_agent_command_tab_and_leaves_plain_shells_alone`, `restore_tab_upgrades_stale_agent_launcher_args_when_resumed_session_id_is_valid`.

## Live `/new` title updates missed OSC switches, Kitty Enter, second-precision timestamps, and late summaries

Five gaps could leave a tab stuck on its previous conversation title after `/new`: (1) `osc::apply_report` carried `info.title` across an OSC 7501 `id` change when the new report omitted `title`; (2) `is_submit_bytes` missed Kitty CSI `u` Enter, Win32 numpad Enter, and `DECKPAM` numpad Enter; (3) `resolve_pane_session` rejected whole-second DB timestamps from the same second as `last_submit_ms` and dropped multi-tab `/new` switches if a second Enter (e.g. approval) arrived before the DB timestamp advanced; (4) local `/new` commands did not trigger a turn, so `sync_agent_sessions` never polled the DB on submit; (5) `SessionRechecks` stopped at +5 s and cancelled early when one sibling tab resolved or hydrated its old title before the new session hit SQLite. Fixed in `osc.rs`, `backend.rs`, `agent_history.rs` (`meets_threshold`, post-submit fallback, +2/+5/+12 s slots), and `app.rs` (`last_seen_submit_ms` trigger + `total_primary_count` / `any_awaiting_post_submit` cancel guards). Tests: `osc_7501_session_switch_without_title_clears_stale_title`, `is_submit_bytes_detects_legacy_and_win32_plain_enter`, `resolve_pane_session_handles_second_precision_timestamps_and_extra_enter`.

## Quick Peek double-spaced code lines and external URL dialog showed squished frameless buttons

`quick_peek::paint_peek_card` rendered each code line in its own `ui.horizontal`, inheriting egui's ~20 px `interact_size.y` plus item spacing (~24 px per line). `show_external_url_confirm` used `.frame(false)` + `text_kbd` buttons with a focus ring directly around the tight text, making `Abrir` look like a squished white oval next to bare `Cancelar`. Now Quick Peek renders its snippet as one compact `LayoutJob` (`11.5 px` monospace), and `show_external_url_confirm` uses `ui_theme::confirm_dialog_frame()` and right-aligned `ui_theme::dialog_pill_btn` buttons matching `close_confirm.rs`. Test: `external_url_dialog_uses_pill_buttons_and_keyboard_navigation`.

## `/new` kept the old tab title until the first message was written to SQLite

`agy` resets its TUI on `/new` without immediately creating a row in `conversation_summaries.db` or emitting a new OSC 7501 `id=`, so the tab kept showing the previous conversation's title after `/new`. Now `TerminalSession::write_now` checks the cursor prompt line on plain Enter (`is_session_reset_prompt` for exact `/new` or `/clear`), records `session_reset_ms`, and `sync_agent_sessions` immediately calls `Tab::reset_agent_session` (clearing `resumed_session_id`/`session_title`, resetting the tab label to the agent display name, reverting launcher args to plain launch, and clamping `agent_started_ms` with `session_reset_ms`). Tests: `is_session_reset_prompt_matches_slash_new_and_clear_only`, `write_now_flags_session_reset_when_cursor_line_is_slash_new`, `reset_agent_session_clears_title_id_and_reverts_launcher_args`.
