# Sidebar features (origin/main)

Inventory of sidebar behaviour on `origin/main` (`src/sidebar.rs`, `src/files.rs`, `src/launchers.rs`, and the sidebar width / profile menu in `src/app.rs`). Step 3 ticks each box when that behaviour is back.

The column is flush to the left edge (width clamps 220–420). The hide toggle is in the sidebar top row. New session is a full-width outline pill. Rows, launchers, and archived follow the mockup: 20 px logos, `2m · working` subtitles, wrapping launcher pills, archived drawer with a count.

## New session

- [x] New session row: pen icon, "New session" label, and the chord `Ctrl+Shift+T` (shrinks to `⇧^T`, then drops, when the label would collide)
- [x] Clicking New session opens a tab with the default shell profile in the active directory
- [x] Right-click New session: "New session in folder"
- [x] Folder-plus button beside New session (tooltip "New session in folder") toggles the directory picker
- [x] Directory picker: search field, arrow keys, Enter, Ctrl+Enter for a new session, Esc, "Open here", and a hint line; choosing a folder spawns a terminal or a launcher there
- [x] Ctrl+Shift+N opens the profile menu (shell profiles, launchers, recent directories); Esc closes it

## Sessions / Files

- [x] Sessions | Files icon switch at the top of the column, with hover tips
- [x] Files view: the top-row hide control hides the whole sidebar
- [x] Files tree opens at the active tab's cwd and follows that tab; parent, home, current-tab folder, and refresh
- [x] Browse-only tree; gitignored names are dimmed
- [x] Right-click a folder: "New terminal here", one "Open <launcher> here" per launcher, "Reveal in Explorer", "Copy path"
- [x] Right-click a file: the same menu with the parent as cwd, plus "Open"
- [x] Spawning uses `open_tab` / `run_launcher` (WSL profiles rewrite to `/mnt/<drive>/…`; PowerShell, cmd, and launchers keep the Windows path)

## Search and filters

- [x] Search field with a search icon and the "Search agents" hint
- [x] Ctrl+Shift+L focuses search; the chord chip shows while the field is hovered or focused
- [x] Esc while search is focused clears the query and drops focus
- [x] Clicking the search row focuses the field
- [x] Search matches the shown name, title, command, and project key (case-insensitive)
- [x] Filter pills All / Waiting / Working, each with a live count
- [x] Clicking a pill filters the list to that status (All shows every session)

## Groups and rows

- [x] Sessions are grouped by the project folder (git root, else cwd); a drive root shows as `C:`
- [x] Pinned sessions sit in a Pinned group first; that header does not collapse
- [x] Project groups follow, pinned projects first, then alphabetical
- [x] Clicking a project header collapses or expands it; the set is saved in config
- [x] A collapsed group hides its rows
- [x] Group titles are small dim uppercase with a chevron, and ellipsize to the column
- [x] Clicking a row selects that session and leaves Home
- [x] The selected row uses `#181818`; hover uses the hover fill
- [x] Double-click a row to rename; the context menu also has Rename
- [x] Rename is an inline field: Enter or blur commits a non-empty name (title follows), Esc cancels
- [x] Context menu: Rename, Pin or Unpin, Archive, Close
- [x] Hovering a row shows pin and archive buttons (tooltips Pin/Unpin and Archive)
- [x] Pin moves the session into the pinned block and is saved with pinned session names
- [x] Archive removes the session, stores it, and writes `sessions.json`
- [x] Close removes the session
- [x] Relative time in the subtitle (`2m · working`, `s` / `m` / `h` / `d`), refreshed about once a second
- [x] Subtitle: `{age} ·` activity when it is not a path, otherwise working / idle / waiting / done / exited (code)
- [x] Status glyph on the right, vertically centred: idle is a gray dot, working is three static dots, waiting is a red dot, finished is a ring. Hover replaces it with pin and archive
- [x] Agent logo (~20 px), or a fallback icon, on the left of the row
- [x] Status glyphs are static. The subtitle clock repaints about once a second
- [x] The session list scrolls inside the column

## Launchers

- [x] Launcher pills above Archived, one per configured launcher (eight by default), wrapping to the width
- [x] Real logo (~20 px, same atlas as Home), or a tinted fallback glyph; not-installed logos are dimmed
- [x] No badge ring on launcher icons (a ring drew past the glyph)
- [x] Hover tooltip is the launcher name plus its command
- [x] Hover draws a highlight behind the pill
- [x] Click runs the launcher in the active tab's cwd
- [x] A missing launcher opens a PowerShell tab that says it is not installed
- [x] A pill wider than the row ellipsizes; pills stay inside the column

## Archived

- [x] Archived footer row: chevron, "Archived", and the count when there is at least one
- [x] Clicking the row opens or closes the drawer
- [x] The drawer slides up over the session list (150 ms ease-out)
- [x] Header "Archived (N)", a close control, and Esc close the drawer
- [x] Empty drawer says there are no archived sessions
- [x] Each archived row can restore (command tabs reopen via their program; others via the profile and keep the saved name)
- [x] Delete asks Yes / No; Yes removes the archived session

## Chrome

- [x] Drag the right edge to resize the column; width clamps to 220–420 px and is saved when the drag stops
- [x] Ctrl+Shift+B shows or hides the column; the control sits on the sidebar top row
- [x] Focusable controls draw the keyboard focus ring
- [x] Ctrl+Shift+O switches to the Files sidebar
