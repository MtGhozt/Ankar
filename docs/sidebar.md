# Sidebar features (v0.4.0)

Live sidebar behaviour across `src/sidebar/mod.rs`, `src/sidebar/rows.rs`,
`src/agent_history.rs`, `src/files.rs`, `src/launchers.rs`, and `src/app.rs`.

The column is flush to the left edge (width clamps **220–420 px**, saved on drag release).
The hide toggle sits in the sidebar top row. **New session** is a full-width outline pill.

## New session

- [x] New session row: pen icon, "New session" label, and `Ctrl+Shift+T` (shrinks to `⇧^T`, then drops, when narrow)
- [x] Clicking New session opens a tab with the default shell profile in the resolved new-tab directory
- [x] Right-click New session: "New session in folder"
- [x] Folder-plus button beside New session toggles the directory picker (`dir-picker-list` worker thread)
- [x] Directory picker: search field, arrow keys, Enter, Ctrl+Enter for a new session, Esc, "Open here"; spawns a terminal or launcher there
- [x] `Ctrl+Shift+N` opens the profile menu (shell profiles, launchers, recent directories); Esc closes it

## Sessions / Files

- [x] Sessions | Files icon switch at the top of the column with hover tips (550 ms dot-matrix morph on `TITLE_MORPH`, snaps under Reduced animations)
- [x] Hide control hides the whole sidebar; title-bar reopen button appears when hidden
- [x] Files tree opens at the active tab's cwd and follows that tab; parent, home, current-tab folder, and refresh
- [x] Browse-only tree; gitignored names dimmed; `show_hidden_files` hides dot-prefixed and Windows hidden entries
- [x] `open_files_in` opens files in `AnkarViewer`, `DefaultApp`, or `CustomEditor` (`files_custom_editor`)
- [x] Right-click a folder: "New terminal here", one "Open <launcher> here" per launcher, "Reveal in Explorer", "Copy path"
- [x] Right-click a file: same menu with the parent as cwd, plus "Open"
- [x] WSL profiles rewrite paths to `/mnt/<drive>/…`; PowerShell, cmd, and launchers keep the Windows path

## Search and filters

- [x] Search field with search icon and "Search agents" hint
- [x] `Ctrl+Shift+L` focuses search; Esc clears query and drops focus
- [x] Search matches shown name, title, command, and project key (case-insensitive)
- [x] Filter pills: **All / Waiting / Working / Idle**, each with a live count (drops to counts when narrow)

## Groups, rows, and Previous history

- [x] Sessions group by project folder (git root else cwd); drive roots show as `C:`
- [x] Windows project grouping is case-insensitive (normalizes `/` vs `\` and trailing `\`, preserving on-disk casing for display)
- [x] Pinned sessions sit in a Pinned group first (non-collapsible); project groups follow (pinned first, then alphabetical)
- [x] Clicking a project header expands or collapses it (`expanded_projects` / `collapsed_groups`)
- [x] Clicking a row selects that session and leaves Home; selected uses `#181818`
- [x] Double-click or context menu Rename edits inline (Enter/blur commits, Esc cancels)
- [x] Context menu: Rename, Pin/Unpin, Archive, Close; hover shows pin and archive buttons
- [x] Subtitle: `{age} ·` activity (or working / idle / waiting / done / exited); ages > 1 m tick once per minute; no repaint while unfocused
- [x] Project-tree session rows show a 14 px agent logo between the status dot and title (plain shells keep no gap)
- [x] Working dots play a gentle 1.2 s wave while visible, focused, not minimized, and animations are on (0% idle CPU otherwise)
- [x] **Previous** / **Anteriores** list under expanded projects: lazy off-thread metadata for OpenCode, Copilot, Junie, and Antigravity (`src/agent_history.rs`), 5-then-all expansion, hides open sessions, validated one-click resume
- [x] Live session tracking follows each agent across `/new`, `/clear`, and `/resume` (OSC 7501, Copilot `inuse.<pid>.lock`, or unambiguous folder match), updating titles unless hand-renamed and moving old sessions back to **Previous**
- [x] Exclusive-claim sibling session exclusion prevents multi-tab same-project agents (`agy`, Junie, Copilot, OpenCode) from grabbing the same session

## Launchers

- [x] Launcher pills above Archived (8 defaults, individually toggleable in Settings), wrapping to width
- [x] Real logo or tinted fallback glyph; not-installed logos dimmed; hover tooltip shows name + command
- [x] Click runs the launcher in the active tab's cwd; missing launcher opens a PowerShell tab explaining it is not installed

## Archived

- [x] Archived footer row with chevron and count; drawer slides up (150 ms ease-out); Esc or close control dismisses
- [x] Empty drawer states there are no archived sessions
- [x] Restore reopens command tabs via their program or others via profile keeping saved name; Delete confirms Yes / No

## Chrome

- [x] Drag the right edge to resize (220–420 px, saved on drag stop)
- [x] `Ctrl+Shift+B` toggles sidebar; `Ctrl+Shift+O` switches to Files
- [x] Focusable controls draw the keyboard focus ring
