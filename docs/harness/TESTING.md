# Testing

## Gate

```powershell
cargo build --release
cargo clippy --all-targets -- -D warnings
cargo test
```

Run all three before every code commit. `cargo test` is a debug build: egui/epaint debug
asserts only fire there, so a release-only check is not enough.

As of v0.4.2 the crate ships **577** passing unit tests (581 total with 4 `#[ignore]` tests; `cargo test -- --list`).

## What to test, and how

- Bugs start with a failing test that reproduces the report. Run it red, then fix.
- Contrast: `ui_theme::contrast_ratio` (`text_and_dim_contrast_on_bg`: text on `BG` ≥ 7:1, dim ≥ 4.5:1).
- Keep logic in pure functions and test those: layout maths (`sidebar::row_layout`, `sidebar::fit_pills`,
  `files::pane_split`, `files::jump_offset`, `app::strip_slots`, `ui_theme::cell_size`, `resize::hold_frame`),
  parsers (`osc`, `terminal::safe` paste/link/title filters, `gitinfo::parse_head/parse_porcelain_z/parse_numstat_z`,
  `changes::parse_unified/compare_url`),   decisions (`status::next_status`, `stats::panel::stats_layout`,
  `dir_picker::session_key_action`, `dir_picker::new_session_cwd`,
  `dir_picker::visible_rows/step`, `dir_picker::dir_picker_popup_geom`,
  `files::tree_menu_labels`, `files::tree_menu_cwd`,
  `window_watch::changes/layout_untrusted`, `persist::window_placement`,
  `procs::has_foreground_child`, `layout::new_session_cwd`, `config::migrate`,
  `update::version_is_newer`, `update::parse_latest`, `update::check_is_due`,
  `update::sums_line_hash`, `update::parse_download_url`, `update::hash_matches`,
  `search::find_matches/wrap_step`).
- Backend tests feed ANSI/OSC bytes through alacritty `Term` for hyperlink spans and scrollback;
  viewer tests cover in-memory tail limits, and palette tests verify EN/ES action labels.
- The viewer headless draw test loads 500 scrollback lines, checks the last row, pages upward,
  then reopens; backend resize coverage verifies export leaves `display_offset()` at zero.
- Panels that are hard to click headlessly (changes pane, inbox): render a few frames with
  `run_ui` and fake state so egui's debug asserts (id clashes, layout) still run.
- Chrome layout (`layout_guard.rs`): one headless frame per sidebar width (**220 / 280 / 340**) and
  window width (900 / 1280) painting real `sidebar::draw`, `tab_bar::draw_tab_bar`, and
  `settings::draw_settings_header`; assert every shape stays inside its **panel** rect (1 px;
  sidebar pass uses the flush column, not the clip rect alone),
  title-bar tool icons stay inside 16 px boxes, and galleys on the same row do not overlap (1 px).
- Settings layout (`settings_content_stays_inside_the_panel`): one frame per window width
  (**900 / 1280 / 1920**) and category (`settings/<section>`) painting real `SettingsModal::draw_pane`;
  widgets, galleys, and painted shapes stay inside `settings_content_panel` (not the scroll clip alone);
  row divider lines share one right edge per column (Keyboard: left and right shortcut columns).
- Terminal behaviour: drive `alacritty_terminal` directly with `ansi::Processor` on a `Term`
  and an mpsc event proxy; assert on the events and replies (see backend.rs tests).
- Private-mode/key encoding tests live in `terminal/osc.rs` (including OSC 133 marks) and
  `terminal/bindings.rs` (Kitty keyboard stack, `win32-input-mode`, AltGr/dead-key, numpad,
  left/right modifiers); PowerShell OSC 133 hook, registry environment merge, expansion, filtering,
  and per-spawn PATH refresh are pure tests in `shell.rs`.
- Async ConPTY spawn/cleanup and agent resume-launch sync tests live in `layout.rs` / `persist.rs`;
  multi-tab sibling session exclusion, timestamp/submit matching, and live session tracking tests live in
  `agent_history.rs`, `terminal/osc.rs`, and `terminal/backend.rs`; Home card overflow is guarded in `home.rs`;
  native voice pill detection, encoding, layout, and headless E2E clicks live in `voice_controls.rs` and `terminal/view.rs`;
  Quick Peek & PNG hover preview tests live in `quick_peek.rs` and `terminal/view.rs`.
- Headless E2E interaction tests (`e2e_*`) cover Kitty `Ctrl+Shift+C`/`V`, non-win32 numpad/`AltGr`
  single-echo, IME preedit/commit/blur, alt-screen wheel & mouse-report guards (`terminal/view.rs`),
  OSC 133 cycle & alt-screen palette disable (`palette.rs`), async `Starting` pane lifecycle
  (`layout.rs`), corrupt `config.toml` write guards (`config.rs`), sidebar hidden/disabled launchers
  and unfocused/minimized `repaint_delay` idle-CPU checks (`sidebar/mod.rs`, `home.rs`,
  `terminal/view.rs`), `FileViewer::draw_pane` font scaling (`files.rs`), `ChangesPane`
  commit/confirm/cancel/close (`changes.rs`), restored hidden tabs + `/new` + `SessionRechecks`
  (`agent_history.rs`), and usage popover focus surrender (`usage_limits.rs`).
- Painting: build shapes with the same helpers `paint_grid` uses and assert on rects and
  colours (see view.rs tests); compare in device pixels.
- File system: create a unique dir under `std::env::temp_dir()` (include the process id) and
  remove it at the end.

## Headless egui

```rust
let ctx = egui::Context::default();
let raw = egui::RawInput {
    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(360.0, 700.0))),
    events,
    ..Default::default()
};
let mut out = ctx.run_ui(raw, |ui| { /* draw the widget */ });
out.textures_delta.clear(); // dropping pending deltas panics in debug
```

- A click is three frames: `PointerMoved(pos)`, then `PointerButton { pressed: true }`, then
  `PointerButton { pressed: false }` (see `sidebar::tests::click`). Aim with
  `ctx.read_response(id).rect` from the previous frame, not hardcoded pixels; give the widget a
  stable `Id::unique(..)` if it has an auto id.
- Keys: `Event::Key { key, physical_key, pressed, repeat, modifiers }`; check the event was
  consumed (`ui.input(|i| i.events.len())`) so the terminal never sees a shortcut.
  `shortcuts::keymap` tests cover parse/format, conflicts, rebind, and that the old chord is not an app chord.

## Ignored tests

- `conpty_passes_the_osc_11_background_query_through` (`terminal/osc.rs`) spawns a real ConPTY:
  `cargo test conpty_passes -- --ignored`. Green with the vendored dll that build.rs copies;
  red on the inbox ConPTY.
- `close_session_reaps_its_console_host` (`terminal/backend.rs`) spawns a real ConPTY and asserts
  the console host is reaped on close.
- `real_repo_changes_and_diffs_load` (`changes.rs`) runs git on this checkout and checks every
  diff's added lines match numstat: `cargo test real_repo -- --ignored --nocapture`.
- `real_data_antigravity_and_copilot_totals` (`stats/loader.rs`) reads local Antigravity and
  Copilot metadata stores on the developer machine.

## What tests cannot show

Pixels on the real screen, focus between windows, other apps' hotkeys, a TUI's real redraw.
Use these, and say in the report what was not verified by eye:

- The log: `%APPDATA%\ankar\ankar-log.txt`. Set `log_level = "debug"` in config.toml (or
  RUST_LOG) for PTY queries/replies; `ankar=trace` adds every key pressed with Ctrl.
- Palette → "Debug: check colors (log)": logs painted vs read-back pixels.
- `docs/ram.md` for memory, read with `Get-Process ankar`.

## Debug-only helpers

- **App data:** debug builds read and write `%APPDATA%\Ankar-dev` (config, sessions, logs,
  `update.json`); release uses `%APPDATA%\ankar`. Override both with `ANKAR_CONFIG_DIR` for RAM
  baselines and `--screenshot` (known-folder roaming ignores `APPDATA`). The tab bar shows a **DEV** label in debug.
- **Fake update version:** debug builds only — `$env:ANKAR_UPDATE_FAKE_VERSION="0.9.9"; cargo run`
  makes the update checker treat that semver as the latest release (UI/check paths without GitHub).

## Tooling gotchas

- A running `ankar.exe` locks `target\release\ankar.exe` ("Access is denied" on build).
  Rename the old exe (a running exe can be renamed, not overwritten) or close Ankar.
- Editor writes can reach the disk a few seconds late: if the compiler reports code you
  already changed, wait and run again before debugging.
- `examples/` holds local scratch programs; they still compile under `--all-targets`.
- The agent sandbox sets `CARGO_TARGET_DIR` elsewhere: look for `ankar.exe` and the copied
  ConPTY there, not under `target\`.
