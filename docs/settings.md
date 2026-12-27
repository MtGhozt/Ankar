# Settings reference (v0.4.0)

Full-page Settings (`Ctrl+,` or title-bar gear) lives across `src/settings.rs`,
`src/settings_pages.rs`, `src/settings_controls.rs`, and `src/settings_logic.rs`.
Values persist in `config.toml` (`Config` and `Launcher` in `src/config.rs`);
rebound chords persist under `[shortcuts]` (`src/shortcuts.rs`).

## Appearance

| Control | Config key | Default | Range / options | Notes |
|---|---|---|---|---|
| Preview box | — | — | Live | Shows font, size, line height, and cursor |
| Accent color | `accent` | `#EDEDED` | White / Blue / Sand / Gray | Red is reserved for needs-you |
| Terminal font | `terminal_font` | `Hack` | Installed GDI families | Only the selected face is loaded into egui |
| Font size | `font_size` | `12.0` | 8–32 px | Also `Ctrl+=` / `Ctrl+-` / `Ctrl+0` / `Ctrl+wheel` |
| Line height | `line_height` | `1.2` | 1.0–2.0 | Multiplies terminal row height |
| Cursor shape | `cursor_shape` | `block` | `block` / `bar` / `underline` | Default when program sets no DECSCUSR |
| Blinking cursor | `cursor_blink` | `true` | On / Off | Steady after 10 s idle or unfocused |
| Language | `language` | Locale | `en` / `es` | Defaults to `es` on Spanish Windows |
| Terminal padding | `terminal_padding` | `12.0` | 0–24 px | Side padding inside terminal panes |
| Default sidebar width | `default_sidebar_width` | `300.0` | 220–420 px | Updates live `sidebar_width` as well |
| Dim inactive panes | `dim_inactive_panes` | `true` | On / Off | Translucent overlay on unfocused splits |
| Focus pane on hover | `focus_pane_on_hover` | `false` | On / Off | Split-pane hover focus |
| UI animations | `ui_animations` | `on` | `on` / `reduced` | Gates slides, fades, morphs, working wave |
| Window opacity | `window_opacity` | `100.0` | 70–100 % | `100` clears `WS_EX_LAYERED` |
| Window backdrop | `window_backdrop` | `none` | `none` / `mica` / `acrylic` | Windows DWM backdrop (`src/win_effect.rs`) |

## Terminal

| Control | Config key | Default | Range / options | Notes |
|---|---|---|---|---|
| Default profile | `default_shell` | `powershell` | Detected `ShellProfile` ids | PowerShell, cmd, Git Bash, WSL |
| Startup directory | `startup_directory` | `last_used` | `home` / `last_used` / `custom` | Shows `startup_custom_path` when `custom` |
| New-tab directory | `new_tab_directory` | `same_as_current` | `same_as_current` / `home` / `custom` | Shows `new_tab_custom_path` when `custom` |
| Scrollback lines | `scrollback_lines` | `2000` | 0–50 000 | Per terminal session |
| Scroll speed | `scroll_speed` | `3` | 1–10 | Wheel line multiplier |
| Copy on select | `copy_on_select` | `false` | On / Off | Copies selection automatically |
| Right-click | `right_click` | `context_menu` | `context_menu` / `paste` | Bypassed under mouse reporting without Shift |
| Confirm multiline paste | `confirm_multiline_paste` | `false` | On / Off | Opt-in confirmation dialog |
| OSC 52 clipboard writes | `osc52_write` | `true` | Deny / Allow writes | Capped (1 MB); reads are always refused |
| Shell integration | `shell_integration` | `true` | On / Off | Opt-in interactive PowerShell OSC 133 runtime hook (never edits `$PROFILE` or agent launchers) |
| Mouse reporting | `mouse_reporting` | `true` | On / Off | SGR / X10 mouse forwarding |
| Alternate scroll | `alternate_scroll` | `true` | On / Off | Wheel-to-arrow conversion on alternate screen |
| Word separators | `word_separators` | `,.│\`\|:;"' ()[]{}<>` | Text | Double-click selection boundaries |
| Terminal bell | `bell` | `off` | `off` / `visual` / `sound` | Distinct from OS notifications |
| Confirm closing running | `confirm_close_running` | `true` | On / Off | Asks before closing/archiving active panes |
| Warn quitting with running | `warn_quit_running` | `true` | On / Off | Asks before quitting with running sessions |

## Sessions & Sidebar

| Control | Config key | Default | Range / options | Notes |
|---|---|---|---|---|
| Restore sessions on start | `restore_sessions_on_start` | `true` | On / Off | Loads `sessions.json` |
| New-tab placement | `new_tab_placement` | `after_current` | `after_current` / `at_end` | Position in tab strip |
| Default sidebar view | `sidebar_default_view` | `sessions` | `sessions` / `files` | View shown on startup |
| Group by project | `group_sessions_by_project` | `true` | On / Off | Git root else cwd (case-insensitive on Windows) |
| Show pinned section | `show_pinned_section` | `true` | On / Off | Pinned block above projects |
| Show launchers | `show_launchers` | `true` | On / Off | Bottom launcher pill row |
| Launchers shown | `launchers[].enabled` | `true` | Per-launcher toggle | 8 defaults: `opencode`, `cursor-agent`, `claude`, `codex`, `grok`, `antigravity`→`agy`, `copilot`→`gh copilot`, `junie` |
| Show status glyphs | `show_status_glyphs` | `true` | On / Off | Status dots / wave on session rows |
| Waiting timeout | `waiting_timeout_secs` | `30` | 5–300 s | Idle timeout before `Waiting` |
| Show Home tab | `show_home_tab` | `true` | On / Off | Permanent leftmost Home tab |
| Start with Windows | HKCU `Run` key | Off | On / Off | Managed by `src/win_startup.rs` |
| Pinned sessions / projects / collapsed groups | `pinned_sessions`, `pinned_projects`, `collapsed_groups` | `[]` | Read-only summary | Managed from the sidebar |

The dead `auto_archive_idle` UI control has been removed; the serde field remains in `src/config.rs` only for backwards compatibility with older configs.

## Notifications

| Control | Config key | Default | Range / options | Notes |
|---|---|---|---|---|
| In-app toasts | `in_app_toasts` | `true` | On / Off | Overlay toasts inside Ankar |
| Toast duration | `toast_duration_secs` | `5` | UI 2–15 s (runtime 1–30 s) | Applied to in-app overlay toasts |
| Windows notifications | `notifications` | `false` | On / Off | OS toast + taskbar flash when unfocused |
| Only when unfocused | `notify_only_unfocused` | `true` | On / Off | Gate OS notifications on focus |
| Notify agent waiting | `notify_agent_waiting` | `true` | On / Off | Needs-you alerts |
| Notify long job finished | `notify_long_job_finished` | `true` | On / Off | Long shell command completion |
| Long job threshold | `long_job_threshold_secs` | `30` | 10–600 s | Minimum duration for long-job notice |

## Keyboard

- **29 rows** (`shortcuts::ROW_COUNT`): **28 rebindable** keyboard actions plus **Open link** (`Ctrl+Click`, mouse-only), grouped across **Tabs & panes**, **Views**, **Navigation**, and **Sessions & zoom**.
- Includes OSC 133 actions: **Previous command** (`Ctrl+Shift+Up`), **Next command** (`Ctrl+Shift+Down`), and **Copy last command output** (unassigned default; rebindable and available in `Ctrl+K`).
- Overrides persist in `[shortcuts]`. **Reset all** clears overrides and resets `ctrl_tab_behavior` (`next_previous` / `most_recent`).
- Rebound chords are consumed before reaching the PTY.

## Files

| Control | Config key | Default | Range / options | Notes |
|---|---|---|---|---|
| Open files in | `open_files_in` | `ankar_viewer` | `ankar_viewer` / `default_app` / `custom_editor` | Shows `files_custom_editor` when `custom_editor` |
| Syntax theme | `syntax_theme` | `base16-ocean.dark` | Dark-only: `base16-ocean.dark`, `base16-eighties.dark`, `base16-mocha.dark`, `Solarized (dark)` | Legacy light/unknown falls back to `base16-ocean.dark` |
| Show hidden files | `show_hidden_files` | `true` | On / Off | Dot-prefixed and Windows hidden entries |
| Show line numbers | `show_line_numbers` | `true` | On / Off | In read-only viewer |
| Word wrap | `word_wrap` | `false` | On / Off | In read-only viewer |
| Viewer font size | `viewer_font_size` | `0.0` | 0 (same as terminal), 8–24 px | Independent viewer text size |

The dead `Ignore pattern` control has been removed.

## Updates & About

| Control | Config key | Default | Notes |
|---|---|---|---|
| Check for updates on startup | `check_updates` | `true` | Only network call; at most once a day |
| Check now + status line | — | — | Triggers manual GitHub release check |
| Version | — | `CARGO_PKG_VERSION` | Read-only display (`0.4.0`) |
| Config file | — | Path | **Open** in Explorer or **View in Ankar** |
| Log level | `log_level` | `info` | UI: Error / Warn / Info / Debug / Trace (`RUST_LOG` overrides) + **Open log folder** |
| Reset all settings | — | — | Confirm dialog; keeps pins, archive, and launchers |

Internal field: `config_version` (currently `3`).
