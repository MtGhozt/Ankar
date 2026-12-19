# Features

What exists today, by theme. Update when behaviour changes; keep it short.

## Terminal

- ConPTY shells via alacritty_terminal 0.26: PowerShell, cmd, Git Bash (when Git for Windows is
  installed), and WSL profiles. A current
  ConPTY ships in `vendor/conpty` (build.rs copies it beside `ankar.exe`) so OSC 4/10/11 work.
- Font 12 px by default (an old 13 is migrated once, `config_version`); cell height is the
  tighter of hhea and the OS/2 typo box (ascent + descent, no line gap), rounded to a pixel.
  Glyphs sit on the row top. At 12 px and scale 1.0 the cell is 7.225 x 12 px; startup logs
  the metrics, and the first painted row logs cell height, galley row height, and the y offset.
- TERM=xterm-256color, COLORTERM=truecolor, COLORFGBG=15;0, TERM_PROGRAM=Ankar + version.
- Replies: OSC 4/10/11/12 colour queries (16-bit, same terminator), DA1/DA2, XTVERSION,
  text-area size; every query and reply is logged at debug.
- Cursor shape/colour from DECSCUSR, OSC 12/112, DECTCEM.
- Box drawing, blocks and braille painted as pixel-snapped geometry; bold never dims.
- 5 px top padding under the tab bar or pane header, filled with the plain terminal background
  (cell backgrounds do not stretch into that strip). Left and right padding still use the edge
  cell's background; a first-row pill stays one cell tall (12 px). PTY row count comes from the
  full content height.
- SGR and X10 mouse reporting: clicks, drag, motion, wheel, modifiers.
- OSC 52 copy is on by default (`osc52_write`, 1 MB cap); clipboard reads from the program are refused. Ctrl+Shift+C/V copy/paste. A paste with a newline asks first only when `confirm_multiline_paste` is on (default off; Settings → Terminal). Pasted text drops ESC and other C0 controls except tab and newlines; bracketed paste still wraps when the program asked for it. With no text, Explorer file paths (clipboard or drag onto a terminal pane) paste as space-separated full paths (quoted when a path contains a space); the pane under the pointer gets the drop, otherwise the focused pane. While dragging files, the pane under the pointer shows a dim `#111` overlay, dotted border, dot-matrix
  `DROP`, and `Paste path` / `Paste N paths` hint text. An image or any other format sends Ctrl+V to the program (kitty CSI `u` when that protocol is on) and does not open a dialog.
- Scrollback search (Ctrl+Shift+F): a chip-styled bar on the focused pane, case toggle,
  match count, prev/next (Enter / Shift+Enter). Highlights clear when the bar closes.
  Files sidebar moved to Ctrl+Shift+O.
- Ctrl held: pointer and underline on `http(s)` URLs and on existing local paths (pane cwd).
  Bare relative names may carry `:line` or `:line:col`; quoted `"path with spaces"` tokens count
  too. URLs drop trailing `)`, `]`, `;`, `,`, `.` when brackets/parens stay balanced
  (Wikipedia-style). Tooltip beside the hovered row shows the resolved target. Ctrl+Click opens
  only `http`/`https` in the browser and only an existing local file in the viewer. Normal URLs
  open at once; punycode, non-ASCII or IP hosts, and URLs with `user@` credentials ask once with
  the host shown (`terminal/links.rs` deceptive-host tests). Other schemes, UNC paths, and controls
  in the target are rejected (`terminal/links.rs` unit tests).
- Palette: dark, saturated ANSI colours in the spirit of Warp; foreground `#d4d4d4`.
- Zoom: Ctrl+= / Ctrl+- / Ctrl+0 and Ctrl+wheel, 8..32 px. The "12 px" toast (and the config error toast) is a black card with a 1 px `#262626` outline; it slides in from the right and fades out. Repaint only while that motion runs.
  `font_size` in config.toml (debounced after wheel, immediate on keyboard reset).
- Resize: 80 ms debounce on shrink, grid and PTY together; a larger wanted size applies the
  same frame as the pane rect; last frame held until the app redraws; minimized or tiny
  transient frames never resize; a DPI change applies at once.
- Hidden tabs keep the last screen plus 200 lines of scrollback. Older lines are dropped
  and stay dropped; showing the tab again lets new output fill the configured scrollback.
- OSC 0/2 window titles, OSC 9/777 notices, and related OSC text are length-capped and stripped of
  C0 controls before they reach the tab bar or toasts.

## Security

- Paste, OSC 52, and Ctrl+Click behaviour is summarized under Terminal above; policy detail in
  `SECURITY.md` at the repo root.
- Spawn and git paths use separate arguments or shell quoting so a project or folder name with `&`,
  `|`, or similar cannot start a second command.
- `config.toml` that fails to parse is not overwritten; Ankar runs on defaults and shows the parse
  error in a toast.

## Tabs, panes and sessions

- Home tab: permanent chip at the far left of the tab bar, before pinned tabs. Label "Home"; no
  close, drag, or archive. Not a shell tab — painting Home never starts ConPTY, and it is omitted
  from `sessions.json` (older saves still load). Midterm surface: local dot-matrix clock (repaint
  once per second), time-of-day greeting with the Windows user name, faint minute tick-ring with
  a seconds hand, rounded prompt row (`user@host ~` + `Ctrl+Shift+K` hint). Enter with a command
  opens a new tab on the default shell profile in the active tab's cwd (or `C:\`) and sends the
  line; Enter on a blank line opens that empty tab only. PINNED lists pinned sessions and pinned
  projects; RECENT lists the other sessions and their projects (same pins as the sidebar). Project
  cards are black with a `#262626` outline (hover `#181818`). Card subtitle is branch or a
  relative age, then "1 session" / "N sessions" (idle when empty). Red NEEDS dot on a pinned card
  when a tab is Waiting. Launchers sit in a responsive equal-column grid (~140 px min, 40 px tall,
  centered 22 px logo + 14 px label); sidebar launchers stay wrapped pills.
  Closing the last terminal tab focuses Home and does not start a shell; a brand-new workspace still
  opens one default shell.
- Tabs with split panes (Ctrl+Shift+D / E), focus with Alt+arrows, close with Ctrl+Shift+W.
- Pane zoom (Ctrl+Shift+Z or palette "Toggle pane zoom"): the focused split fills the tab;
  siblings stay in the tree. ZOOM chip, a new split, focus change, or closing the pane clears it
  (not font zoom — see Zoom above).
- Tab bar: double-click renames inline (Enter saves, Esc cancels, empty restores auto naming);
  custom title persists in `sessions.json` and wins over session name and OSC titles. Drag
  reorders within the pinned group or the unpinned group only; order is saved with the tab vec.
  Tab through Home, session tabs, and tab X: white **1.5 px** focus ring (`ui_theme::FOCUS_STROKE`).
- Pin a tab from the sidebar or Ctrl+Shift+P: it stays left of every unpinned tab, the tab-bar
  X, middle-click, Ctrl+Shift+W and the sidebar row close do nothing until it is unpinned, and
  the pin survives reorder and restart.
- New session (button, Ctrl+Shift+T): default shell in the active tab's cwd, else `C:\`.
- Folder button right of New session: in-app directory picker (search, ".. (Parent Directory)",
  folders only, starts at `C:\`). Enter, click, or double-click opens a folder; **Open here** or
  Ctrl+Enter starts a session (current directory or selected row). Header and rows share the Files
  tree right-click menu; the new tab is focused when the picker closes. At most 8 full rows, scroll
  for the rest, arrow-key selection kept fully visible, popup shifted up or left to stay in the
  window (no half-cut row). No Windows browse dialog.
- Plain shells take the name/icon of the agent running inside them (process snapshot).
- Status: Idle (no dot) until the first work; Working while an agent reports it (OSC 7501, or
  OSC 9;4 progress in agent tabs: Copilot) or, after Enter, while a child prints; Waiting once
  that work stops (a bell or `waiting_timeout_secs` of silence also ends a 9;4 turn); Finished
  on exit. Junie reports OSC 7501 because PTYs get `JUNIE_PROGRAM_STATUS=on` (blocked / done /
  error count as idle). Agent tabs (detected or launcher) post "finished working" on any turn
  of 1 s+ of output; the Windows toast follows "agent waiting" (or "long job" for long ones).
  An unfocused or minimized window does not schedule redraws. Git refreshes when the work tree
  or `.git` changes (object, target, and node_modules churn ignored) and on a 60 s fallback while
  focused, and repaints only if the branch or file list changed. The terminal cursor blinks
  (~530 ms on/off) while the window and pane are focused when `cursor_blink` is on (default;
  Settings → General), goes steady after 10 s without input, and stays steady when the program
  turns blinking off (DECSCUSR / DEC mode). Sidebar ages ("12s") advance on the next redraw.
- A pane whose process exited is dimmed with "Process exited (code N) - Enter to restart";
  Enter starts that same program again.
  Toasts only for long agent work that ends while unfocused (off by default).
- Notifications inbox (tray icon, tab bar): agent done and non-zero exits, newest first, time
  and tab name, "All tabs"/"This tab" chip, click to go to the tab; 100 max, memory only.
- Restore from `%APPDATA%\ankar\sessions.json`; autosave every 30 s when something changed.
  Window size, position, and maximized state restore from `window.json` in that same folder
  (physical pixels plus the scale they were saved at). A rect on no current monitor opens
  centered at the default size on the primary monitor.
  Saved tab names appear in the bar at once; only the active tab's panes open a ConPTY during
  startup, and other panes spawn on the `ankar-restore` worker after the first frame.
- CLI: `ankar`, `ankar .`, or `ankar <PATH>` — the initial terminal opens in that directory
  (a file uses its parent; `\\?\` prefixes are stripped) and that tab is focused. Saved tabs,
  including pins, stay. An invalid path is logged and ignored. `--version`/`-V` and `--help`/`-h`
  attach the parent console in release (allocate one only if there is no parent), print, and
  exit 0. A normal GUI launch does not attach a console.
- Pins and archives; launchers row and palette entries per agent CLI (PowerShell, cmd, and bash
  each get correct quoting for the launcher command line).

## Sidebar

- Below the full-width tab bar: a dot-matrix SESSIONS/FILES title (250 ms dot morph on switch — each dot of the new word claims its nearest dot of the old one and travels there with a small hop; leftover dots scatter/fade with a left→right wave; **Reduced** UI animations keeps the cross-fade; repaint only while it runs), then the Sessions/Files switch. The selected segment background slides (~180 ms). Hide/show slides the column width (~200 ms); the terminal resizes once when the slide ends. Row, pill, and button hover fills fade in over ~100 ms. Sidebar filter row: if every segment fits `label · count` with 6 px gaps, all four show words; otherwise all four are mark + count only. Opening a launcher shows a centered loader (pulsing dots, logo, dim "starting name…") until the PTY prints or 10 s.
- Width 220..420 px, drag the edge, persisted in config.toml.
- Sessions: pinned rows first, then a **Projects** section (dim uppercase label, **+** opens the folder picker). Each project is a folder row (name + icon); hover swaps the icon for a chevron and shows **+** to spawn in that project. Click toggles expand; open groups persist in `sessions.json` (`expanded_projects`, keyed by `project_group_key`). Expanded sessions nest with ~16 px indent: status dot, title, relative age on the right (`5d`). Grouping uses the project folder name (git root else cwd; `C:\` shows `C:`), recomputed when any tab's cwd changes (OSC 7).
- Pinned rows keep the 20 px logo, title (pin glyph after it when pinned), and dim subtitle `2m · working`; status on the right; hover pin/archive. Nested project rows use the tree layout above; selected fill `#181818`.
  Right-click menu: black chrome, 28 px rows with 14 px icons (rename, pin/unpin, archive, close);
  opens up-left so it does not cover the hover pin/archive icons.
- New session pill (plus, folder icon and chevron on the right segment), search (Ctrl+Shift+L), and one full-width All/Waiting/Working/Idle control (~28 px, equal segments, label + count centered, selected `#181818` sliding between segments). Waiting has a red dot, Working has three dots. A segment that does not fit drops to its number.
  Launcher pills are black with a 1 px border (~18 px logo, 13 px name) and wrap.
- Files: opens at the active tab's cwd, re-roots when that tab or its cwd changes, and still
  lets you navigate up. Home (`%USERPROFILE%`) and a current-tab-folder button sit together.
  Browse-only tree, gitignored entries dimmed; selected-row highlight lines up with the indent;
  right-click — folder: "New terminal here" (default profile), one "Open <launcher name> here"
  per launcher, "Reveal in Explorer", "Copy path"; file: same menu with cwd the parent, plus
  "Open"; spawn via
  `open_tab` / `run_launcher` (WSL default profiles use `/mnt/<drive>/…`; PowerShell, cmd, and
  launchers keep the Windows path); the top-row hide control hides the whole sidebar.
- Footer: wrapping launcher pills, then Archived (archive-box icon; count beside the label when it is not zero). No divider lines above the launchers or above Archived.
  Expanding Archived eases the list height and rotates the chevron (repaint only while that runs). Rows sit inline on the black column above the launchers (dim logo and title; restore and delete on hover). Esc closes. Empty list: "No archived sessions".

## File viewer

- Clicking a file (tree click, tree menu Open, a changes card, or a file in the Files sidebar while
  Home is focused) opens a read-only pane right of the terminal (50/50, draggable divider),
  reusing the open pane. Home uses the last active terminal tab (`layout::home_file_viewer_tab_index`).
  Tied to the tab it was opened in.
- Header: muted path, ⋮ menu (Maximize/Restore pane, Copy file path, Reveal in Explorer), X;
  icon hovers use `RADIUS_ROW`; Tab shows the white focus ring on X and ⋮.
- Clicking the viewer takes keyboard focus from the terminal (click the terminal again to type).
  Esc closes it while the viewer has focus. Arrow keys and Page Up/Page Down scroll the file.
- syntect highlighting and file reads off the UI thread; line numbers; 256 KB / 5000 lines cap.
  `file:line` links scroll the target line to about the upper third and fade a gray row highlight
  over ~1.5 s. After colouring, the syntax set and theme are dropped on the worker thread (each
  open reloads them; large files save ~4.5 MB private — `docs/ram.md`).

## Shell footer

- Under plain shell tabs, outline pill chips (`SURFACE_1` / `CHIP_BORDER`, 11 px): folder + cwd, drawn
  git-branch icon + branch, file icon + changed files with +N in white and -N dim.
- Chips sit in a block about 8 px above the window bottom, with about 6 px padding and a
  `CHROME_DIVIDER` top border. Popups (cd picker, branch menu) open upward and stay on screen.
- The shown cwd is last OSC 7 / 9;9 (or title path), else the directory the pane was spawned in — chips stay while the session lives, including fullscreen TUIs that stop reporting cwd. A picker cd shows that folder immediately and stays
  until the shell reports a new path (or a different picker cd). Repeat picker cds within about
  a second are ignored.
- The cwd chip opens the picker: "Search directories...", ".. (Parent Directory)", folders then
  greyed files; arrows or click, Enter cds, typing filters, Esc. Same list rules as the sidebar
  folder button (8 full rows, scroll, clamp inside the window, selection stays fully visible).
  `cd` lines quote the path for the active shell (PowerShell, cmd, or bash).
- The branch chip opens a menu of local branches (current marked, recent first); choosing one
  runs `git switch` off the UI thread. A dirty tree shows git's error in the popup (no
  create/delete).
- The files chip opens the changes pane.

## Changes pane

- "± +N -N" in the tab bar (or the footer chip) opens it in the right-hand slot it shares with
  the viewer. Header: repo, branch, counts, Commit menu (Commit / Push / Create PR), ⋮
  (Discard all, red confirm), hide file navigation, maximize, X.
- Uppercase dim **UNCOMMITTED CHANGES** section title; pill **Commit** in the header; focus rings on header icon buttons. One collapsible card per file with path, copy path, +N -N, revert
  (asks first), open in viewer; unified diff with line numbers, neutral add/remove bands; binaries say
  "Binary file - no diff available". File column on the right scrolls to a card.
- Commit is `git commit -a -m`; Push asks first; Create PR opens
  `github.com/<owner>/<repo>/compare/<branch>` in the browser. All git runs on threads; facts
  refresh when watched files change, with a 60 s fallback, and right after an action.

## Chrome

- Prompt 50–51 identity: surfaces at rest are `#000` with 1 px `#262626` outlines; `#181818` only while hovered or selected (`settings_controls`, segmented sidebar filters, Home cards/launchers, menu rows, Settings nav/segments). Popups and context menus use black chrome; UI motion is ~120–250 ms ease-out and requests repaints only while running (`docs/harness/DESIGN.md` anatomy + settings kit).
- Chromeless window with our own caption buttons; full-width tab bar (37 px) with dot-matrix
  **ANKAR** and a `#111` pill track sized to the tab cluster (active tab
  `#EDEDED` / black text, width **96–220** px by title); truncated titles ellipsis then marquee on
  hover; tab focus ring on keyboard tab nav only; monochrome tab logos darken on the selected pill;
  close caption hover is red (`NEEDS`); 1 px `#262626` outline round the window (not when maximized).
- Sessions sidebar: flush `#000` column (same as the window), 1 px `#262626` against the pane (width 220–420). No full-width rule under the title bar or above the shell footer.
  Dot-matrix SESSIONS/FILES title, then a Sessions/Files pill (`>_` and file icons) and a round hide toggle. New session is a full-width outline
  pill (plus, chord hint, folder and chevron open the directory picker). Underline search. Filter pills
  All/Waiting/Working/Idle are UI type (label + count; Waiting dot, Working dots), wrap, then count-only when narrow.
  Projects tree: folder rows with hover chevron/+; nested session rows show name (fallback
  profile then Terminal), status on the left, age on the right; selected row is `#000` with a
  1 px `#262626` outline and white name, unselected muted. Flat/pinned rows keep the 20 px logo
  and `2m · working` subtitle. Expand state in `sessions.json`.
  Launcher pills wrap (logo + name), same atlas as Home.
  Working terminal pane sits in a rounded `#000`
  frame. Shell footer: outline cwd/branch chips and a dot-matrix status word on the right (IDLE /
  WAITING / WORKING / EXITED; red for Waiting only).   Notifications inbox: agent working→waiting always records a row (when notify-waiting is on);
  Windows toast still needs long-job + notifications + unfocused or inactive tab; toasts use the
  registered AUMID `MtGhozt.Ankar` (installer registers DisplayName/IconUri; dev runs fall back). Rows: status
  dot + dim state + relative age, then message, then tab name (no dot-matrix); hover `#181818`,
  click focuses the tab and marks read.
  Taskbar/window icon decoded at 256 px (~4 MB saved versus the 1024 px PNG — `docs/ram.md`).
  Icon-only controls show tooltips with the action name and chord when one exists (EN/ES).
  Settings, command palette, multiline-paste confirm, and update popover: Tab moves focus
  (white focus ring), Enter activates the focused control, Esc closes. Tab in a focused terminal
  still goes to the shell.
- Right of the tabs: vector settings (tick-ring gear), stats (dotted bar chart), and inbox (bell)
  icons — 16 px box, 1.5 px stroke, dim, `#EDEDED` on hover; inbox red dot when it has
  notifications — then "± +N -N" (in a git repo), caption buttons. Debug builds show a small
  dot-matrix **DEV** badge. Config, sessions, logs, and update state live under
  `%APPDATA%\Ankar-dev` in debug instead of `%APPDATA%\ankar`.
- Settings (title-bar gear or Ctrl+,): full-page under the tab bar (sessions sidebar hidden).
  **200 px** left nav — dot-matrix **SETTINGS**, **Search settings** (jumps to matching rows),
  seven categories (Appearance, Terminal, Sessions & Sidebar, Notifications, Keyboard, Files,
  Updates & About). ~**84** configurable rows across categories (plus per-launcher enable toggles).
  Appearance: live terminal **Preview**, accent swatches, searchable font-family picker (monospace families first, then other; only the selected face is loaded), font size / line
  height sliders, cursor shape + blink, terminal padding, default sidebar width, dim inactive panes,
  focus pane on hover, UI animations (On/Reduced), language, window opacity (**70–100 %** layered
  alpha) and backdrop (None / Mica / Acrylic via DWM). Terminal: default profile, startup and new-tab
  directory, scrollback, multiline-paste confirm, OSC 52 writes, bell, scroll speed, middle-click,
  right-click. Sessions & Sidebar: restore tabs, tab placement, waiting timeout, auto-archive,
  sidebar default view, show launchers + eight launcher toggles, pinned sessions/projects,
  collapsed groups, **Start with Windows** (HKCU Run `Ankar`). Notifications: in-app toasts and
  Windows notifications with threshold slider. Files: open-in target, ignore pattern, syntax theme,
  line numbers, viewer font size. Updates & About: `check_updates`, **Check for updates now**, config
  path, log level, open `config.toml` in Explorer or the viewer, **Open logs**; **Reset all settings**
  (red, confirm) resets config but keeps pins, archive collapse, and launchers. Keyboard:
  `shortcuts::ROW_COUNT` (**24**) rebindable chords in a searchable two-column table (key-cap chips);
  nav and Keyboard search boxes share height/radius/baseline (shortcuts capped ~360 px); typing
  works (pane focus does not steal from TextEdit); rebind hint sits under the shortcuts search;
  click a row to rebind (Esc cancels); per-row reset and **Reset all**; **Ctrl+Tab behavior**
  Next/previous vs Most recent. Overrides live in `config.toml` `[shortcuts]`; `Keymap` blocks rebound
  chords from the PTY. Ctrl+Click is listed and not rebindable. Settings chrome follows
  `docs/harness/DESIGN.md`; inventory and mockup checklist in `docs/settings.md`. Screenshots:
  `ankar.exe --screenshot` (`--lang`, `--open-menu`, `--sidebar-view`, `--demo-tabs`; `docs/harness/screenshots.md`).
  Isolated RAM/screenshot runs: `ANKAR_CONFIG_DIR` (not `APPDATA` alone). Update pill / **Update & Restart** flow
  unchanged (GitHub check, SHA-256 installer, `/S /RELAUNCH`). User-facing settings strings follow
  English / Español (`language` in config); keycap labels stay literal.
- Command palette (Ctrl+K or Ctrl+Shift+K): black popup chrome (`#000`, 1 px `#262626`, 10 px radius, 28 px
  rows, dim shortcuts on the right); uppercase dim group headings;
  tabs, profiles, launchers, actions, archived sessions,
  "Open log folder", "Debug: check colors (log)". Ankar consumes both chords before the PTY (^K is
  not forwarded to the shell); Ctrl+, is consumed the same way.
- Stats panel (Ctrl+Shift+I, tab-bar chart icon, palette): read-only local usage. Opens in the right
  split pane (same slot as file viewer / changes), including while Home is focused; KPI cards show a
  Range pills Today / 7 / 30 / 90 / All (default 30) filter every KPI and chart from local
  midnight when Today is selected; KPI cards and the range track are black with a 1 px outline.
  Pills stay on one horizontal row; one scrollable page.
  Esc clears an agent filter first, then closes; vector × close control (tooltip Close (Esc));
  Ctrl+Shift+I or the icon
  toggles.   While metadata loads, KPIs and charts show a dim **loading…** line (EN/ES); MODELS/AGENTS
  tables draw skeleton placeholders (not a blank page). MODELS row bars use the same dotted
  style as BY AGENT. The page measures its width once and caps at 1100 px: under 600 px one KPI column,
  under 900 two, otherwise four side by side with the charts. UI scroll areas (sidebar sessions and
  archived drawer, settings, agent usage, etc.) use thin floating scroll bars (4 px, 7 px on hover,
  dim dormant handle, right content margin); the terminal grid does not.
  Charts (`stats/charts.rs`): tokens by day, **When they work** 7×24 heatmap with circular cells on
  the gray ramp `#262626`→`#EDEDED` (no red); cells scale with card width (9–14 px,
  fixed 9–10 px labels). Dot-matrix page title, KPI values, and section headers; active-time KPI
  shows a tick ring; range pills invert when selected. Tables (`stats/tables.rs`): MODELS (top 6 +
  "N more"), **BY AGENT** rows of dots (task count at end; tooltips keep input/output/time). Agent
  row click filters the whole page. Ankar "agent time"
  counts launcher tabs only, keyed by launcher name, using OSC 7501 state when the shell reports it.

## Distribution

- Release profile: `opt-level = 3`, thin LTO, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`.
- `scripts\build-dist.cmd`: `cargo build --release`, then NSIS on `installer\ankar.nsi`; writes
  `dist\Ankar-Setup-<version>.exe` and `dist\SHA256SUMS.txt` (requires `makensis` on PATH or under
  `C:\Program Files (x86)\NSIS\`). The release workflow creates `dist` before `makensis` (NSIS does
  not) and uploads those two files. A manual run takes an existing tag and does not move it.
- Per-user NSIS MUI2 wizard (English / Español): Welcome, License, Components, directory, install,
  Finish with optional **Launch Ankar**. Default install dir `$LOCALAPPDATA\Ankar`. **Core** (required):
  `ankar.exe`, vendored ConPTY, Start menu shortcut. Optional: add install folder to user **PATH**
  (`ankar.exe --path-add` / `--path-remove`; choice stored as uninstall `PathComponent`),
  **desktop** shortcut, Explorer folder context **Open in Ankar**. Silent: `Ankar-Setup-<version>.exe /S`.
  A silent update adds PATH only when `PathComponent` is 1; an older install with no flag is left unchanged.
  Unchecking PATH on an interactive reinstall removes that folder from PATH.
  Before copying files the installer waits up to 10 s for `ankar.exe` to unlock. `/S /RELAUNCH` does not force-kill Ankar (the app exits itself) and starts `$INSTDIR\ankar.exe` after a successful silent install. Uninstall removes only the install tree; `%APPDATA%\ankar` config and `sessions.json` stay.

## Diagnostics

- `%APPDATA%\ankar\ankar-log.txt`; the previous run is kept as `ankar-log.prev.txt` (one file).
  Level from RUST_LOG, else `log_level` in config.toml, default info. A panic appends message,
  location, and a backtrace when Rust captured one. Startup logs version, build mark, exe path,
  config path, ConPTY in use, font sizes.
- Every key pressed with Ctrl is logged at trace only (`log_level = "ankar=trace"`).
- Window focus, occlusion, minimize, maximize, DPI and size changes are logged at info as
  `window t+<ms>: …`, with "(layout held)" for frames that may not resize the terminals.
- "Debug: check colors" paints #0a0a0a, #1e1e1e, #7699FE and logs the framebuffer pixels.
- With `ANKAR_CELLDUMP=1`, Ctrl+Shift+G writes the active tab's visible grid to
  `%APPDATA%\ankar\celldump.txt` (row text, background runs, block/powerline/box notes); off
  when the env is unset.
