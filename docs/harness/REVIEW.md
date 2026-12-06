# Architecture review (2026-12-06)

Sizes are newline counts of `src/**/*.rs` after the tab-strip move (52 files, 28874 lines). Settings already lives in `src/settings.rs` (344). One mechanical move this pass: the tab strip, caption buttons, and chromeless edge resize left `src/app.rs` for `src/tab_bar.rs`. Drawing is the same code.

## Largest files

| Lines | Path | What is mixed in |
|---|---|---|
| 2367 | `src/terminal/view.rs` | grid paint, box drawing, cursor, keyboard, mouse, link clicks |
| 2034 | `src/app.rs` | frame loop, profile menu, sidebar/viewer layout, shortcuts, zoom, pane render |
| 1838 | `src/sidebar.rs` | session rows, groups, search, Sessions/Files switch |
| 1768 | `src/terminal/backend.rs` | PTY, event thread, snapshot, host teardown |
| 1580 | `src/update.rs` | GitHub check, download, hash, installer spawn, bar pill |
| 1033 | `src/ui_theme.rs` | colours, fonts, icons |
| 1025 | `src/stats/panel.rs` | stats pane plus the private-bytes sample thread |
| 1001 | `src/files.rs` | file tree and the read-only viewer |
| 934 | `src/layout.rs` | workspace, tabs, split tree |
| 899 | `src/changes.rs` | git watcher, diff parse, commit/push/PR/revert/discard |
| 890 | `src/tab_bar.rs` | tab strip, caption buttons, window-edge resize |

`view.rs`, `update.rs`, and what is left of `app.rs` are still too big. The next cut is not a pure move: paint and input in `view.rs` share the grid, and the update pill is tied to the download state. Left alone.

## Dead code

`#[allow(dead_code)]` in `src`:

- `layout.rs` `close_other_tabs`: no control calls it. Tests lock the rule. Kept.
- `update.rs` `Sha256.object`: CNG writes through the buffer for the life of the hash. Kept.
- `shell.rs` `ShellProfile.kind`: the allow was stale. `spawn_cwd` and the profile menu read `kind`. Allow removed. No function deleted.

A binary crate already fails the gate on an unused private or `pub` item, so there is no second unused-item list beyond those allows.

## Duplicated helpers

Left in place. They are not the same function:

- `files::ellipsize_start` (char cap), `sidebar::ellipsize` (font width), `stats/tables.rs` `truncate_to` (width). Tab titles fade instead (`tab_bar::paint_tab_title_fade`).
- `shell` has three quoters (PowerShell, cmd, bash). Each matches that shell's rules.
- Tab-bar hit targets (`icon_square` 28 px, right icons 22 px, caption buttons 46 px) share a hover fill and differ in size and glyph.

## UI thread

Already off the UI thread: file highlight (`files::open_path`), git status and branch list (`changes`, `footer`), stats load, Home CPU/RAM (`sysinfo`), folder dialog (`folder_pick`), hidden-tab restore (`ankar-restore`), ConPTY teardown, toasts.

Still on the UI thread, and not moved (that would change when the read happens):

- `dir_picker::list` runs `read_dir` inside `show` when the picker opens or the cwd changes.
- `files::draw_tree` calls `list_dir_cached` (`read_dir` plus that folder's `.gitignore`) on first expand. Later frames use the cache.
- `Workspace::new` calls `shell::list_profiles`, which runs `where.exe` and `wsl -l -q` before the first frame.
- `ui_theme::read_segoe_symbols` reads `seguisym.ttf` on the first missing glyph, then `OnceLock`.

Small writes that stay on the frame: `config.save` when a drag stops, and the debug cell dump.
