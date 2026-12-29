# Features

What exists today, by theme: behaviour only. Colours, sizes and anatomy live in `DESIGN.md`.

## Terminal

- ConPTY shells via alacritty_terminal: PowerShell, cmd, Git Bash (when installed), WSL. A
  current ConPTY ships in `vendor/conpty` so OSC 4/10/11 queries work.
- Font 12 px default (old 13 migrated once); cell height is the OS/2 typo box, pixel-snapped,
  glyphs on the row top. Startup logs the metrics.
- TERM=xterm-256color, COLORTERM=truecolor, COLORFGBG=15;0, TERM_PROGRAM=Ankar + version.
- Replies: OSC 4/10/11/12, OSC 7501 `?` capability probe, DA1/DA2, XTVERSION, text-area size (all logged at debug). Cursor from
  DECSCUSR, OSC 12/112, DECTCEM. Box/block/braille drawn as snapped geometry; bold never dims.
- Shell integration (OSC 133): parses `A/B/C/D[;exit_code]` with bounded per-pane command marks (200 cap), opt-in interactive PowerShell runtime hook (`shell_integration`, preserves `$?`/`$LASTEXITCODE`, never touches `$PROFILE` or agent launchers), `Ctrl+Shift+Up`/`Down` navigation, `Ctrl+K` "Copy last command output", and 2 px left-gutter marks (gray for 0/unknown, muted amber for non-zero).
- Keyboard & input: complete Kitty keyboard protocol flag stack (`CSI >/</=/? u`, progressive enhancement flags 1/2/4/8/16, fixed `push_keyboard_mode` overflow in vendored `alacritty_terminal`, keeps `win32-input-mode` precedence), real IME `Preedit`/`Commit` handling with minimal inline preedit box, Windows `AltGr`/dead-key recovery via `ToUnicodeEx` (Spanish/LatAm `@`, `ñ`, `á`, `\`, `{}` without triggering shortcuts), numpad identity (`DECKPAM`, Kitty, `win32-input-mode`), and left/right modifier bits.
- Windows `win32-input-mode` (DECSET 9001) encodes key presses and releases, including Escape,
  Tab, and Ctrl Unicode values; composed text and paste are forwarded once without duplicates.
- Copy/cut chords are sent once; Alt+Tab and focus-transition input stay out of the PTY. AltGr
  characters are preserved, with raw Alt events available at trace level.
- Windows shells read expanded System + User registry environment values on each spawn, while
  filtering leaked parent-terminal markers and preserving essential session variables.
- Row 0 is flush with the pane top (no top padding); side padding copies the edge cell.
- SGR and X10 mouse: clicks, drag, motion, wheel, modifiers.
- Clipboard: OSC 52 writes on (1 MB cap), reads refused; Ctrl+Shift+C/V; optional `copy_on_select`, `right_click` (context menu with Copy/Paste or copy-else-paste, bypassed under mouse reporting without Shift), and configurable `word_separators` for double-click selection. Multiline paste asks
  only when `confirm_multiline_paste` is on (default off). Paste drops C0 controls except tab and
  newlines; bracketed paste honoured. No text on the clipboard: Explorer files paste as (quoted)
  paths, drag-and-drop onto a pane too (with a drop overlay). Image-only paste inserts a temporary
  PNG path (`/mnt/...` in WSL); startup clears `%TEMP%\ankar-clipboard` clips older than 24 hours.
- Scrollback search (Ctrl+Shift+F): 28 px bar (up to 380 px), case (`Aa`) and regex (`.*`, default
  off; toggling keeps the current match or picks the nearest) toggles, localized count, Enter / Shift+Enter.
- Hint mode (Ctrl+Shift+Space, palette): high-contrast labels for visible URLs, paths
  (`path:line[:col]`, quoted paths with spaces), git hashes and IPv4s; skips numeric tokens and
  ambiguous relative word pairs; OSC 8 links use their URI; label copies, Shift+label opens.
- Ctrl held: `http(s)` URLs and existing local paths (with `:line[:col]`, quoted paths with
  spaces) are links with a tooltip. OSC 8 HTTP(S) and local file links use their real target;
  Ctrl+Click opens URLs in the browser and files in the viewer. Deceptive hosts (punycode,
  non-ASCII, IP, `user@`) ask once; other schemes, UNC paths and control characters are rejected.
- Zoom: Ctrl+= / - / 0 and Ctrl+wheel, 8..32 px, toast, saved to `font_size`.
- Resize: grid and PTY together, 80 ms debounce on shrink, grow applies at once; minimized or
  tiny frames never resize; DPI change applies at once.
- Hidden tabs keep the screen plus 200 lines of scrollback.
- OSC titles and notices are length-capped and stripped of controls.

## Security

- Policy in `SECURITY.md`. Spawn and git use separate arguments or shell quoting.
- A `config.toml` that fails to parse is never overwritten; defaults plus an error toast.

## Tabs, panes and sessions

- Home tab: permanent, leftmost, not a shell (no ConPTY, not saved). Clock, greeting, prompt row
  (Enter runs the line in a new tab in the active cwd), PINNED (pinned sessions, then projects),
  RECENT, a Waiting dot on cards (long card titles/subtitles ellipsize inside card bounds), launcher grid. Closing the last tab shows Home.
- Splits (Ctrl+Shift+D / E), Alt+arrows focus, Ctrl+Shift+W close, pane zoom (Ctrl+Shift+Z).
- Closing or archiving a running pane/tab, or quitting Ankar with running sessions, asks first (`confirm_close_running`, `warn_quit_running`); working/needs-you/unknown agents use distinct text, reported-idle agents close directly, and Cancel has initial focus.
- Tab bar: double-click renames in place (pill widens to at least 172 px, frameless field;
  saved, wins over OSC titles); drag reorders within the pinned
  or unpinned group; keyboard focus rings.
- Pin (sidebar or Ctrl+Shift+P): stays left in the tab bar and at the top of its project in the sidebar (red left bar + red pin, no separate Pinned section); every close path is a no-op until unpinned.
- New session (Ctrl+Shift+T) in the active cwd, else `C:\`. Folder picker next to it: search,
  parent row, folders only, Enter navigates, **Open here** / Ctrl+Enter starts a session.
- Plain shells take the name and icon of the agent running inside (process snapshot).
- Status: Idle → Working (OSC 7501, OSC 9;4 in agent tabs, or output after Enter) → Waiting
  (work stops, a bell, or `waiting_timeout_secs`) → Finished. A per-tab needs-you flag keeps
  blocked/paused agents distinct without changing `Waiting`. Junie and Antigravity report via
  `JUNIE_PROGRAM_STATUS=on` and `AGY_CLI_OSC7501=on` (without overriding user values, passed into WSL); agent turns of 1 s+ post localized NeedsYou or Done inbox items and
  toasts follow notification settings; an unfocused toast flashes the taskbar until focus returns.
  Unseen Waiting tabs stay bright until viewed; the inbox and sidebar show the last turn duration. In-app overlay toasts (zoom, config errors, inbox events) respect `in_app_toasts` and `toast_duration_secs` (1–30 s) independently of OS notifications.
- Exited pane: dimmed, "Process exited (code N) - Enter to restart".
- Inbox (bell icon): needs-you, done and non-zero exits, newest first, All tabs / This tab, click
  jumps to the tab and marks read; 100 max, memory only. Needs-you dots are red, done/error dots
  neutral. Toasts use the AUMID `MtGhozt.Ankar`.
- Idle cost: no redraw timer while unfocused; git refreshes on work-tree/`.git` changes (60 s
  fallback while focused). Cursor blinks while focused (`cursor_blink`), steady after 10 s idle.
- Restore from `sessions.json` (autosave every 30 s when dirty); window rect from `window.json`
  (off-screen rects recentre). ConPTY sessions spawn asynchronously off the UI thread (`ankar-spawn-<id>`)
  with a clean placeholder and safe close-while-starting cleanup; fallback shell resolution handles clean-slate startup.
- CLI: `ankar [PATH]` opens that directory focused (sanitizes Explorer drive roots like `C:\` and spaces);
  `--version` / `--help` print to the parent console in release.
- Archive, launchers row, palette entries per agent CLI (quoted per shell).
- Native voice controls pill: bottom-right floating overlay on Antigravity (Mic → `F5` record prompt, Headset → `/voice` voice chat) and Claude Code (Mic → `/voice` voice input) panes; mode-aware PTY encoding (legacy VT, Kitty, `win32-input-mode`), keeps terminal focus on click, zero extra RAM.
- Quick Peek & Image Preview: hovering a file path (immediately with `Ctrl` or after 300 ms plain hover) or a pasted PNG attachment (`image/png`) opens a non-focus-stealing floating preview card (code snippet around `:line` or downscaled PNG thumbnail), loaded off-thread and dropped immediately on unhover.

## Sidebar

- SESSIONS/FILES title and footer status dots glide, split and merge (snap under Reduced animations); Working dots play a gentle 1.2 s wave while visible, focused, and not minimized.
  Sessions/Files switch, hide/show slide (terminal resizes once at the end). Width 220..420,
  draggable, saved.
- Sessions: **Projects** (git root else cwd; case-insensitive on Windows, keeping on-disk casing), expandable (saved), **+** spawns
  in that project; pinned sessions stay inside their project sorted first with a red left accent bar and red pin icon. Rows: status dot, 14 px agent logo (plain shells keep no gap), title, `2m · working`, hover pin/archive, right-click
  menu (rename, pin, archive, close). Expanded projects include a collapsed **Previous** / **Anteriores**
  list (OpenCode, Copilot, Junie, Antigravity metadata only, loaded off-thread on open, 5 then View all,
  hides open sessions) that resumes validated session ids on click. Running tabs follow their agent's
  current session across `/new`, `/clear`, and `/resume` (OSC 7501, Copilot `inuse.<pid>.lock`, or
  unambiguous single-tab folder match with exclusive-claim sibling exclusion for multi-tab same-project agents, plus bounded post-submit/post-turn re-checks for late DB writes), update titles unless hand-renamed, keep command-launched agent args synced so restarts resume the current conversation, and move the old session
  back to **Previous**. Search (Ctrl+Shift+L); All/Waiting/Working/Idle filter
  drops to counts when narrow. Launcher pills wrap; opening one shows a loader until output or
  10 s.
- Files: follows the active tab's cwd, can navigate up, Home and current-folder buttons,
  browse-only, gitignored dimmed, `show_hidden_files` hides dot-prefixed and Windows hidden entries; `open_files_in` opens in Ankar, Windows default app, or `files_custom_editor`; right-click: new terminal / launcher here, Reveal, Copy path,
  Open (files).
- Footer: Archived (count), expands inline; restore or delete on hover; Esc closes.

## File viewer

- Splits only its host terminal pane: starts 50/50, draggable, and stacks below when the pane is
  under 260 px wide. One viewer moves to the newly opened file and keeps its ratio across close,
  reopen, or host changes. Files opened from Home use the chosen tab's focused pane.
- Header ⋮: maximize within the host pane, copy path, reveal. Changes, Stats, and Settings remain
  in the right column and coexist with the viewer.
- Takes keyboard focus on click; Esc closes; arrows / Page keys scroll.
- Reads and syntect off the UI thread; 256 KB / 5000 lines cap; `file:line` lands a third down.
  Binary files are identified by magic bytes/extension (type, image dimensions, size): PNGs preview inline (decoded off-thread, max 16 MB / 2048 px, freed on close); other binaries show a metadata card with Open/Reveal actions. Reveal/Open normalize Windows paths (`/` → `\`, stripping `\\?\`) for Explorer.
  with a fading highlight. Syntax set dropped after colouring. Honours `show_line_numbers`, `word_wrap`, and dark bundled `syntax_theme` choices (legacy light/unknown values fall back to `base16-ocean.dark`).
- Ctrl+K can open the focused pane's scrollback as a read-only, plain-text snapshot held only in
  viewer memory; opens at the newest line, reopening returns to the end, newest 256 KB / 5000 lines
  are kept, and closing frees the snapshot.

## Shell footer

- Under shell tabs: cwd, branch, and changed-files (+N/-N) chips, plus a status word.
- cwd is the last OSC 7 / 9;9 report, else the launch directory (survives fullscreen TUIs).
  A picker `cd` shows at once until the shell reports.
- cwd chip opens the cd picker (search, parent, folders then greyed files; quoted per shell).
  Branch chip lists local branches and runs `git switch` off-thread. Files chip opens changes.

## Changes pane

- Opened from "± +N -N" or the footer. Commit (`git commit -a`), Push (asks), Create PR (GitHub
  compare URL), Discard all (confirm). One card per file: copy path, revert (asks), open in
  viewer, unified diff; binaries say so. All git on threads.

## Chrome

- Chromeless window, own caption buttons, full-width tab bar with dot-matrix **ANKAR**; long
  titles marquee on hover. Debug builds show **DEV** and use `%APPDATA%\Ankar-dev`.
- Title-bar icons: running-agent usage limit icons (queried via each agent's own usage command: `agy usage --json`, `copilot --headless --stdio` `account.getQuota`; Junie and OpenCode show no limit data, click opens a popover below, hidden before window buttons when narrow), "± +N -N" in a repo, inbox (red dot when unread), stats, settings.
- Icon-only controls have tooltips with their chord (EN/ES). Modals (Settings, palette, paste
  confirm, update popover): Tab moves focus, Enter activates, Esc closes.
- Settings (gear or Ctrl+,): full page, search, seven categories (Appearance, Terminal, Sessions
  & Sidebar, Notifications, Keyboard, Files, Updates & About), plus launcher toggles.
  Highlights: live preview, font picker, window opacity 70–100 % and Mica/Acrylic, Start with
  Windows, 28 rebindable chords (29 rows total in `shortcuts.rs`, including `Ctrl+Shift+Up`/`Down`
  and `Copy last command output`; rebound chords never reach the PTY), Reset all
  keeps pins/archive/launchers. English / Español. Checklist in `docs/settings.md`.
- Command palette (Ctrl+Shift+K; Ctrl+K too): fixed-size popup, lists every app command from `shortcuts.rs` (with current overrides; disabled items dimmed; `Ctrl+Shift+W` labels as Close pane / Cerrar panel and matches `split`/`unsplit`/`dividir` when split), plus scrollback viewer, log folder, color check, tabs, profiles, launchers and archived. Bilingual EN/ES word-order search; runs through the shared shortcut dispatcher with pane focus restored.
- Stats (Ctrl+Shift+I): read-only local usage in the right pane (OpenCode, Antigravity, Copilot CLI, Claude Code, Junie, cursor-agent, Ankar). Range Today/7/30/90/All, KPIs, tokens by day, 7×24 heatmap, MODELS, coloured BY AGENT bars (click filters; unknown agents say "Tokens not available" and add a muted exclusion note), 1/2/4 columns by width.
- Thin floating scroll bars on UI lists (not the terminal).

## Distribution

- Release profile: opt 3, thin LTO, 1 codegen unit, stripped, `panic = "abort"`.
- `scripts\build-dist.cmd` → `dist\Ankar-Setup-<version>.exe` + `SHA256SUMS.txt`.
- Per-user NSIS wizard (EN/ES) into `%LOCALAPPDATA%\Ankar`: Core, optional PATH
  (`--path-add/--path-remove`, remembered for silent updates), desktop shortcut, Explorer
  **Open in Ankar** (folders and drive roots via `Drive\shell\Ankar`). `/S` silent; `/S /RELAUNCH`
  restarts Ankar after an update; uninstall waits for running exe unlock. Uninstall keeps
  `%APPDATA%\ankar`.
- Optional GitHub update check, **Update & Restart** (SHA-256 verified).
- Portable: `portable.txt` beside `ankar.exe` keeps state in `data\` there; no auto-check or
  Update & Restart. Releases ship `Ankar-Portable-<ver>.zip`.

## Diagnostics

- `%APPDATA%\ankar\ankar-log.txt` (+ `ankar-log.prev.txt`). Level: RUST_LOG, else `log_level`.
  Panics log location and backtrace. Startup logs version, exe/config paths, ConPTY, fonts.
- Ctrl chords at trace; window focus/DPI/size at info (`window t+<ms>: …`).
- `--screenshot` dev captures (`docs/harness/screenshots.md`); isolate with `ANKAR_CONFIG_DIR`.
- `ANKAR_CELLDUMP=1`: Ctrl+Shift+G writes the visible grid to `celldump.txt`.
