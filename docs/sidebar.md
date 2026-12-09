# Sidebar features (origin/main)

Inventory of sidebar behaviour on `origin/main` (`src/sidebar.rs`, `src/files.rs`, `src/launchers.rs`, and the sidebar width / profile menu in `src/app.rs`). Step 3 ticks each box when that behaviour is back.

Step 2 shell (partial): the column is flush to the left edge (width clamps 220–420). The hide toggle is in the sidebar top row, not beside ANKAR. New session is a full-width outline pill (label, chord, folder segment). The SESSIONS title is gone. Rows, launchers, and archived are still the previous chrome.

## New session

- [ ] New session row: pen icon, "New session" label, and the chord `Ctrl+Shift+T` (shrinks to `⇧^T`, then drops, when the label would collide)
- [ ] Clicking New session opens a tab with the default shell profile in the active directory
- [ ] Right-click New session: "New session in folder"
- [ ] Folder-plus button beside New session (tooltip "New session in folder") toggles the directory picker
- [ ] Directory picker: search field, arrow keys, Enter, Ctrl+Enter for a new session, Esc, "Open here", and a hint line; choosing a folder spawns a terminal or a launcher there
- [ ] Ctrl+Shift+N opens the profile menu (shell profiles, launchers, recent directories); Esc closes it

## Sessions / Files

- [ ] Sessions | Files icon switch at the top of the column, with hover tips
- [ ] Files view: close X on that row hides the whole sidebar
- [ ] Files tree opens at the active tab's cwd and follows that tab; parent, home, current-tab folder, and refresh
- [ ] Browse-only tree; gitignored names are dimmed
- [ ] Right-click a folder: "New terminal here", one "Open <launcher> here" per launcher, "Reveal in Explorer", "Copy path"
- [ ] Right-click a file: the same menu with the parent as cwd, plus "Open"
- [ ] Spawning uses `open_tab` / `run_launcher` (WSL profiles rewrite to `/mnt/<drive>/…`; PowerShell, cmd, and launchers keep the Windows path)

## Search and filters

- [ ] Search field with a search icon and the "Search agents" hint
- [ ] Ctrl+Shift+L focuses search; the chord chip shows while the field is hovered or focused
- [ ] Esc while search is focused clears the query and drops focus
- [ ] Clicking the search row focuses the field
- [ ] Search matches the shown name, title, command, and project key (case-insensitive)
- [ ] Filter pills All / Waiting / Working, each with a live count
- [ ] Clicking a pill filters the list to that status (All shows every session)

## Groups and rows

- [ ] Sessions are grouped by the project folder (git root, else cwd); a drive root shows as `C:`
- [ ] Pinned sessions sit in a Pinned group first; that header does not collapse
- [ ] Project groups follow, pinned projects first, then alphabetical
- [ ] Clicking a project header collapses or expands it; the set is saved in config
- [ ] A collapsed group hides its rows
- [ ] Group titles ellipsize to the column
- [ ] Clicking a row selects that session and leaves Home
- [ ] The selected row uses the selected fill; hover uses the hover fill
- [ ] Double-click a row to rename; the context menu also has Rename
- [ ] Rename is an inline field: Enter or blur commits a non-empty name (title follows), Esc cancels
- [ ] Context menu: Rename, Pin or Unpin, Archive, Close
- [ ] Hovering a row shows pin and archive buttons (tooltips Pin/Unpin and Archive)
- [ ] Pin moves the session into the pinned block and is saved with pinned session names
- [ ] Archive removes the session, stores it, and writes `sessions.json`
- [ ] Close removes the session
- [ ] Relative time on the title line (`s` / `m` / `h` / `d`), refreshed about once a second
- [ ] Subtitle: activity when it is not a path, otherwise Working / Idle / Waiting / Done / Exited (code)
- [ ] Status badge on the agent icon: idle has none, working is a spinner, waiting and finished are dots
- [ ] Agent logo, or a fallback icon, on the row
- [ ] A working row asks for a repaint so the spinner keeps moving
- [ ] The session list scrolls inside the column

## Launchers

- [ ] Launcher row above Archived, one button per configured launcher (eight by default)
- [ ] Icon from the logo atlas, or a tinted fallback glyph; not-installed icons are dimmed
- [ ] Installed launchers show a green ring on the icon
- [ ] Hover tooltip is the launcher name plus its command
- [ ] Hover draws a highlight behind the icon
- [ ] Click runs the launcher in the active tab's cwd
- [ ] A missing launcher opens a PowerShell tab that says it is not installed
- [ ] Pitch shrinks so the row stays on a narrow column

## Archived

- [ ] Archived footer row: archive icon, "Archived", and the count when there is at least one
- [ ] Clicking the row opens or closes the drawer
- [ ] The drawer slides up over the session list (150 ms ease-out)
- [ ] Header "Archived (N)", a close control, and Esc close the drawer
- [ ] Empty drawer says there are no archived sessions
- [ ] Each archived row can restore (command tabs reopen via their program; others via the profile and keep the saved name)
- [ ] Delete asks Yes / No; Yes removes the archived session

## Chrome

- [ ] Drag the right edge to resize the column; width clamps to 180–420 px and is saved when the drag stops
- [ ] Sidebar toggle in the tab bar (Ctrl+Shift+B) shows or hides the column
- [ ] Focusable controls draw the keyboard focus ring
- [ ] Ctrl+Shift+O switches to the Files sidebar
