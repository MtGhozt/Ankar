# Screenshots

Dev-only capture so a later step can compare the window to a mockup. Not listed in `--help`. A normal launch never takes this path and does not save config or sessions on the way out.

```text
ankar.exe --screenshot <out.png> --page <home|terminal|settings/<section>> [--size 1280x720] [--sidebar on|off] [--lang es|en] [--open-menu <name>] [--sidebar-view sessions|files] [--demo-tabs N] [--scroll PX]
```

- `--page home` shows Home.
- `--page terminal` shows a terminal tab (sessions are not restored).
- `--page settings/<section>` opens that Settings category: appearance, terminal, sessions, notifications, keyboard, files, updates. `shortcuts` opens Keyboard. Any other leaf opens Appearance.
- `--lang es|en` forces UI language for the capture (does not write config).
- `--open-menu` opens a menu for capture:
  - `session-context` — active session row context menu (sidebar, terminal page).
  - `new-tab-profiles` — tab-bar **+** profiles menu.
  - `font-picker` — Settings → Appearance terminal font select list.
  - `language` — Settings → Appearance UI language select list.
  - `stats` — usage panel open on the **Today** range (Home).
  - `inbox` — notifications popup with one demo “finished working” row (terminal page).
  - `term-search` — terminal search bar open with query `err` and regex enabled.
  - `viewer` — opens `Cargo.toml` in the focused terminal pane's viewer.
  - `close-confirm` — centered close-confirmation dialog with sample data (`OpenCode` working).
  - `update` — centered update screen with sample release notes (`## Instalar` stripped).
  - `history` — sidebar project tree with an open OpenCode row and expanded sample **Previous** / **Anteriores** list.
  - `usage` — top bar with sample Antigravity (green), Copilot (yellow) and OpenCode (grey) usage icons and Antigravity's detail popover open below the icon.
  - `palette` — Ctrl+K command palette open with sample archived session data.
- `--sidebar-projects expanded|collapsed` expands or collapses project groups for the capture.
- `--sidebar-view sessions|files` forces the sidebar column title/switch (default sessions).
- `--demo-tabs N` opens `N` shell tabs (default 1). Used for tab-strip and RAM baselines. Does not restore or save `sessions.json`.
- `--scroll PX` sets the Settings rows vertical scroll offset in pixels (Appearance preview over header checks).
- Default size is 1280x720 logical pixels. Default sidebar is on. A settings page hides the sessions sidebar and fills the area under the tab bar.
- The window paints two frames, then egui `request_screenshot` writes a PNG (the `image` crate already in the build) and the process exits.

Example:

```text
target\release\ankar.exe --screenshot docs\harness\shots\home.png --page home --size 1280x720
target\release\ankar.exe --screenshot docs\harness\shots\52\before-settings-language-es.png --page settings/appearance --lang es --open-menu language --sidebar off
```

Pixels are not a mockup match. The file only has to be a real Ankar window.