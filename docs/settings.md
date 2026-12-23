# Settings inventory and mockup checklist

Prompt 51, step 1. Source of truth for later layout steps.

- Current UI: `src/settings.rs` (`draw_general`, `draw_shortcuts`), update line from `UpdateState::draw_settings`.
- Config keys: `Config` and `Launcher` in `src/config.rs` (serde names are the `config.toml` keys). `save` writes the struct; the hand-written default file is a subset.
- Shortcut rows: `reference_shortcuts()` in `src/shortcuts.rs` (29 rows).
- Target categories: `settings-list.md` (Appearance, Terminal, Sessions & Sidebar, Notifications, Keyboard, Files, Updates & About).
- Pixels checked against `06-settings.png` (Appearance) and `07-settings-keyboard.png` (Keyboard).

**KEEP** means the item has no row in the mockup or in `settings-list.md`. Later steps must still ship it. Do not drop it because the new page has no slot yet.

Checked against `06-settings.png` and `07-settings-keyboard.png` from the 1280×720 shots in `docs/harness/shots/` (release `--screenshot`, live config: Español, Hack 15 px).

## A. Current Settings inventory

The pane is one scrolling column (right split), not the mockup's left nav. Two chips switch **Shortcuts** and **General**. Esc or the header close dismisses it. Dirty General fields save immediately.

### Chrome (replaced by the new shell, content stays)

| Item | Today | New home | Note |
|---|---|---|---|
| Dot-matrix `SETTINGS` title | Header | Left nav title | Mockup keeps the mark in the nav, not as the page title. |
| Subtitle "Settings & shortcuts" | Under the title | Page subtitles | Each category gets its own subtitle. |
| Close | Header hit target | Window chrome only | Pane close goes away with the full-page layout. |
| Esc | Closes the pane when it is focused | Rebind cancel | Mockup: Esc cancels "Press new shortcut…", it does not leave Settings. **KEEP** a way to close Settings. |
| Shortcuts / General chips | Two tabs | Left nav categories | Split the General controls across the categories below. |

### Appearance

| Item | Today | Config | New home | Note |
|---|---|---|---|---|
| Terminal font | Searchable family list (GDI names, monospace then other). | `terminal_font` (default Hack) | Appearance → Terminal font | Only the selected face is loaded into egui. |
| Font size | Slider 8–32 px; Ctrl+= / Ctrl+- / Ctrl+0. | `font_size` (default 12) | Appearance → Font size | Preview and grid use live value. |
| Accent | Swatches White / Blue / Sand / Gray. | `accent` (default `#EDEDED`) | Appearance → Accent color | Red rejected; cursor tint and focus ring follow accent. |
| Line height | Slider 1.0–2.0. | `line_height` (default 1.2) | Appearance → Line height | Multiplies terminal row height. |
| Cursor shape / blink | Segmented Block/Bar/Underline; toggle. | `cursor_shape`, `cursor_blink` | Appearance → Cursor | New PTYs use shape; blink unchanged behaviour. |
| Terminal padding | Slider 0–24 px. | `terminal_padding` (default 12) | Appearance → Terminal padding | `pane_pad_x()` in `terminal/view.rs`. |
| Default sidebar width | Slider 220–420 px. | `default_sidebar_width` + live `sidebar_width` | Appearance → Default sidebar width | Slider writes both default and current width. |
| Dim inactive panes / focus on hover | Toggles. | `dim_inactive_panes`, `focus_pane_on_hover` | Appearance | Hover focus in split layout when enabled. |
| UI animations | On / Reduced. | `ui_animations` | Appearance → UI animations | `motion::reduced_motion` gates slides and fades. |
| Window opacity / backdrop | Live on Windows: layered alpha + DWM backdrop. | `window_opacity`, `window_backdrop` | Appearance | `win_effect.rs`; 100 % opacity clears `WS_EX_LAYERED`. |
| Language | English / Español. | `language` | Appearance → Language | |

### Terminal

| Item | Today | Config | New home | Note |
|---|---|---|---|---|
| Default profile | Combo of `ShellProfile` names. | `default_shell` (default `powershell`) | Terminal → Default profile | |
| Scrollback | Not on the pane. | `scrollback_lines` (default 2000, hard cap 50000) | Terminal → Scrollback lines | |
| Confirm multiline paste | Checkbox. | `confirm_multiline_paste` (default **false**, opt-in) | Terminal → Confirm multiline paste | Spec default is On. Code default is off. **KEEP** the code default until a later step changes it on purpose. |
| OSC 52 writes | Not on the pane. Reads stay refused. | `osc52_write` (default true) | Terminal → OSC 52 clipboard writes | Spec: Deny / Allow writes. |

### Sessions & Sidebar

| Item | Today | Config | New home | Note |
|---|---|---|---|---|
| Launchers | Not on the pane. Eight defaults: opencode, cursor-agent, claude, codex, grok, antigravity (`agy`), copilot (`gh` + `copilot`), junie. | `launchers` | Sessions & Sidebar → Launchers shown | |
| Launcher name | | `launchers[].name` | same | |
| Launcher command | | `launchers[].command` | same | |
| Launcher args | | `launchers[].args` | same | |
| Launcher icon | Lucide name. | `launchers[].icon` | same | |
| Launcher color | Hex. | `launchers[].color` | same | |
| Launcher logo | `assets/logos/` key. | `launchers[].logo` | same | |
| Waiting timeout | Not on the pane. | `waiting_timeout_secs` (default 30) | Sessions & Sidebar → Waiting timeout | Spec slider 5–300 s. |
| Pinned projects | Not on the pane. Sidebar pin state. | `pinned_projects` | Sessions & Sidebar | **KEEP** — no mockup home. |
| Pinned sessions | Not on the pane. | `pinned_sessions` | Sessions & Sidebar | **KEEP** — no mockup home. |
| Collapsed groups | Not on the pane. | `collapsed_groups` | Sessions & Sidebar | **KEEP** — no mockup home. |

### Notifications

| Item | Today | Config | New home | Note |
|---|---|---|---|---|
| Windows notifications | Not on the pane. | `notifications` (default false) | Notifications → Windows notifications | Toast when unfocused and a long agent job goes idle. |

### Keyboard

Reference only. Rows are not clickable. One chord chip per row (the whole chord is one string, not one cap per key). Search filters label, chord, and group.

| Group today | Action | Chord | Mockup group |
|---|---|---|---|
| Tabs & splits | New session | Ctrl+Shift+T | Tabs & panes |
| Tabs & splits | Close tab | Ctrl+Shift+W | Tabs & panes |
| Tabs & splits | Split vertical | Ctrl+Shift+D | Tabs & panes (label: Split right) |
| Tabs & splits | Split horizontal | Ctrl+Shift+E | Tabs & panes (label: Split down) |
| Tabs & splits | Toggle pane zoom | Ctrl+Shift+Z | Tabs & panes |
| Tabs & splits | Rename tab | Double-click tab title | **KEEP** — spec says not in the rebind table (mouse). |
| Tabs & splits | Reorder tabs | Drag tab | **KEEP** — same. |
| Tabs & splits | Next tab | Ctrl+Tab | Tabs & panes |
| Tabs & splits | Previous tab | Ctrl+Shift+Tab | Tabs & panes |
| Tabs & splits | Jump to tab | Ctrl+1 … Ctrl+9 | Tabs & panes (Jump to tab 1–9) |
| Tabs & splits | Jump to next waiting agent | Ctrl+Shift+U | Tabs & panes |
| Navigation & search | Command palette | Ctrl+K | Navigation (one row; also Ctrl+Shift+K) |
| Navigation & search | Command palette | Ctrl+Shift+K | Same action, second row today. **KEEP** both chords. |
| Navigation & search | Scrollback search | Ctrl+Shift+F | Navigation |
| Navigation & search | Hint mode | Ctrl+Shift+Space | Navigation |
| Navigation & search | Files sidebar | Ctrl+Shift+O | Navigation |
| Navigation & search | Open link | Ctrl+Click | Navigation (mouse, not rebindable) |
| Navigation & search | Toggle sidebar | Ctrl+Shift+B | Navigation |
| Navigation & search | Focus session search | Ctrl+Shift+L | Navigation |
| Navigation & search | Next pane | Alt+Right / Alt+Down | Tabs & panes in the mockup |
| Navigation & search | Previous pane | Alt+Left / Alt+Up | Tabs & panes in the mockup |
| Views | Agent usage stats | Ctrl+Shift+I | Views |
| Views | Settings | Ctrl+, | Views |
| Other | Pin active session | Ctrl+Shift+P | Sessions & zoom |
| Other | New tab menu | Ctrl+Shift+N | Sessions & zoom |
| Other | Save workspace | Ctrl+Shift+S | Sessions & zoom |
| Other | Zoom in | Ctrl+= | Sessions & zoom |
| Other | Zoom out | Ctrl+- | Sessions & zoom |
| Other | Reset zoom | Ctrl+0 | Sessions & zoom |
| Other | Zoom with wheel | Ctrl+wheel | **KEEP** — spec says not in the rebind table (mouse). |

Mockup table shows 24 bindings. This list is 29 rows (25 plus rename, reorder, the second command-palette chord, and Ctrl+wheel). Filter field hint today is "Filter shortcuts…". There is no "24 shortcuts" count, no rebind, no per-row reset, no "Reset all".

### Files

No Settings control and no config key today. Category stays empty until a later step. Do not invent keys in this step.

### Updates & About

| Item | Today | Config | New home | Note |
|---|---|---|---|---|
| Check for updates on startup | Checkbox. | `check_updates` (default true) | Updates & About | Only network call. At most once a day. |
| Check for updates now | Button. Disabled while a check is in flight. Label switches to "Checking…". | — | Updates & About → Check now | |
| Update status line | Subtitle under the button: checking, up to date, version available, or failure detail. | — | Updates & About | **KEEP**. |
| Config path | Read-only full path. | — | Updates & About → Config file | |
| Open config.toml | Button. `SettingsAction::OpenConfigInExplorer`. | — | Updates & About | |
| View in Ankar | Button. `SettingsAction::OpenConfigInViewer`. | — | Updates & About | |
| Log level | Not on the pane. `RUST_LOG` overrides it. | `log_level` (default `info`) | Updates & About → Log level | Spec select: Off / Error / Warn / Info / Debug. Code also accepts `ankar=debug`. **KEEP** that syntax. |
| Open logs | No button. File is `ankar-log.txt` next to config.toml. | — | Updates & About | **KEEP** — add the button later; the file already exists. |
| Config version | Not on the pane. Migration marker (1 = 13 px font default becomes 12). | `config_version` | Updates & About | **KEEP** — internal. Do not show it as a setting. |

### Counts

| Bucket | N |
|---|---|
| Pane controls and actions (close, Esc, 2 tabs, language, profile, font size, paste, updates toggle, Check now, status line, path, Open config, View in Ankar, shortcut search) | 15 |
| Shortcut rows in `reference_shortcuts()` | 28 |
| Top-level `config.toml` keys | 18 |
| Launcher fields (`name`, `command`, `args`, `icon`, `color`, `logo`) | 6 |
| Keys with no Settings control today | 13 (`waiting_timeout_secs`, `notifications`, `accent`, `pinned_projects`, `pinned_sessions`, `launchers`, `scrollback_lines`, `sidebar_width`, `dim_inactive_panes`, `osc52_write`, `collapsed_groups`, `log_level`, `config_version`) |

Top-level keys: `default_shell`, `waiting_timeout_secs`, `notifications`, `font_size`, `language`, `accent`, `pinned_projects`, `pinned_sessions`, `launchers`, `scrollback_lines`, `sidebar_width`, `dim_inactive_panes`, `confirm_multiline_paste`, `osc52_write`, `check_updates`, `collapsed_groups`, `log_level`, `config_version`.

## B. Mockup element checklist

Every row is `match`. "Where" is the mockup, not the app. A note records a live-config difference or a glyph the icon font does not have.

| Element | Where | Status | Note |
|---|---|---|---|
| Nav title, dot-matrix SETTINGS | Left nav, both screens | match | Dot-matrix SETTINGS above the search pill. Page title is plain text. |
| Search pill ("Search settings") | Left nav, under the title | match | Rounded outline, search icon inside. |
| Nav item Appearance (circle icon) | Left nav | match | Selected. Circle glyph. No General item (7 categories). |
| Nav item Terminal (chevron icon) | Left nav | match | Chevron glyph. |
| Nav item Sessions & Sidebar (layers icon) | Left nav | match | Row present. Glyph is the panel icon (icon font has no layers). |
| Nav item Notifications (bell icon) | Left nav | match | Row present. Glyph is activity, not a bell. |
| Terminal category rows | settings/terminal | match | Profile, startup, scrollback, paste, OSC 52, mouse. Selected segment is `#181818`. |
| Sessions category rows | settings/sessions | match | Restore, placement, sidebar view, launcher toggles. Selected segment is `#181818`. |
| Notifications category rows | settings/notifications | match | Toasts, Windows notifications, threshold slider. Off toggles stay an outline. |
| Files category rows | settings/files | match | Open-in segments, syntax select, toggles, viewer font slider. |
| Updates category rows | settings/updates | match | Check on startup, check now, config path, log level. "Reset all settings" is red. |
| Nav item Keyboard (keyboard icon) | Left nav | match | Row present. Square glyph. Badge is the live count 24. |
| Nav item Files (folder icon) | Left nav | match | Folder glyph. |
| Nav item Updates & About (refresh icon) | Left nav | match | Row present. Glyph is a circular arrow. |
| Selected nav pill `#181818` | Appearance row; Keyboard row | match | Keyboard row is a dark fill. Badge 24. |
| Page header | Content top | match | "Appearance". |
| Page subtitle | Under the header | match | "Colors, fonts, cursor and window." |
| Reset section pill | Appearance, top right | match | Outline pill. Refresh icon sits left of "Reset section". |
| Reset all pill | Keyboard, top right | match | Outline pill, icon left of "Reset all" (not red). Clears overrides and Ctrl+Tab behavior. |
| Preview box | Appearance, under the header | match | Bounded outline. Sample prompt and a green diff line stay inside it. |
| Preview caption | Top right of the preview | match | Live caption from config (font, size, line height, cursor). Shot: 15 px / 1.2 from dev config. |
| Terminal padding / focus hover / UI animations | Window & layout | match | Rows wired; 720 px crop may need scroll to see all. |
| Window opacity / backdrop | Window & layout | match | Applied on change; glow stays opaque (no viewport transparency). |
| Section labels, small dim uppercase | Appearance | match | PREVIEW, COLOR, TEXT, CURSOR, WINDOW & LAYOUT. |
| Section labels, shortcut groups | Keyboard | match | Two columns. Shot is Spanish (dev config): PESTAÑAS Y PANELES, VISTAS, NAVEGACIÓN, SESIONES Y ZOOM. |
| Row layout | Both pages | match | Title and subtitle on the left, control on the right, hairline under the row. |
| Swatches | Appearance → Accent color | match | Left to right: white (ring), blue, sand, gray. Subtitle reserves red. |
| Slider + value | Appearance | match | Track then value on the right. Shot shows saved 15 px and 1.20. Sidebar width starts at the bottom edge of 720 px. |
| Segmented pill | Appearance → Cursor shape | match | Block (selected) / Bar / Underline, left to right. |
| Select, outline + chevron | Appearance → Terminal font | match | Outline, shows Hack, chevron. |
| Toggle | Appearance → Blinking cursor | match | Outline toggle. This config is on; label is Spanish ("Cursor parpadeante"). |
| Text field underline | Control type | match | Files → Ignore pattern. Hint and a 1 px line. Keyboard search stays a rounded field. |
| Button outline pill | Reset section, Reset all | match | Reset section is an outline pill. Reset all is the Keyboard page, not this shot. |
| Shortcut search | Keyboard, full width | match | Rounded field, hint "Search shortcuts", count inside the right edge. |
| Shortcut count | Keyboard search, right edge | match | "24 shortcuts" inside the search field. |
| Two-column grouped table | Keyboard | match | Left: tabs then views. Right: navigation then sessions. Ctrl+Tab behavior select under the table. |
| Rebind state | Navigation → Command palette | match | Not in the idle PNG. Click paints `#181818`, "Press new shortcut…", and an Esc chip. |
| Key-cap chip | Every shortcut | match | One cap per key. Jump is Ctrl + "1 .. 9". Open link is Ctrl + Click and is not clickable. |
| `#000` background | Window and page | match | Page and window read as black. |
| Controls black + 1 px `#262626` | Pills, select, search, preview, key caps | match | Search, select, preview, Reset section, and the cursor segment use a black fill and a 1 px gray outline. |
| `#181818` only for selected and hover | Selected nav pill; rebind row | match | Appearance nav and the Block segment. No gray fill on idle controls. |
| Red only for needs-you, close X, Reset all settings text | Spec + window chrome | match | This shot uses red on the window close X only. Accent subtitle reserves red. |
