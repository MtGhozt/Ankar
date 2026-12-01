# Changelog

## [Unreleased]

- Installer: NSIS uninstall pages before language selection.
- WSL spawn and footer `cd`: Windows paths like `C:\foo` become `/mnt/c/foo`; PowerShell, cmd,
  and launchers keep the Windows path; UNC and non-drive paths unchanged.
- Scrollback search (Ctrl+Shift+F) on the focused pane; Files sidebar chord is Ctrl+Shift+O.
- Ctrl+Click: open `http(s)` URLs in the browser or existing `file:line` paths in the viewer
  (Ctrl shows pointer and underline; path/URL limits apply).
- Pane zoom (Ctrl+Shift+Z): focused split fills the tab until ZOOM chip, split, focus, or close.
- Tab double-click rename; drag reorder within pinned or unpinned groups; custom titles persist.

## 0.1.0

- Windows terminal on ConPTY and alacritty_terminal: 256/truecolor, box drawing, mouse, resize debounce, zoom, copy/paste, vendored ConPTY for OSC colour queries.
- Tabs with splits, pin/archive, session restore, launcher profiles, status from agents and child processes, notifications inbox.
- Sidebar: sessions by project, search and filters, files tree with spawn actions; file viewer and changes pane with git commit/push/PR.
- Shell footer: cwd picker, branch switch, git change counts; chromeless window, command palette, local usage stats panel.
- No accounts, no telemetry, no network; config and logs under `%APPDATA%\ankar`.