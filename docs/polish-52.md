# Polish 52 — baseline (step 0)

Before shots only; fix in later steps. Paths are under `docs/harness/shots/52/`.

| id | item | before shot(s) | after shot | status | note |
|---|---|---|---|---|---|
| F1 | Right-click session row → no menu (sidebar + Home) | `before-terminal-sidebar-es.png`; CLI `--open-menu session-context` forced: `before-session-menu-es.png` | | fixed in code | Widget test right-clicks the real row and pins. Not verified by eye. |
| F2 | Settings **Inicio**/Home tab click does not leave Settings | `before-settings-appearance-es.png` | | fixed in code | Tab click closes Settings the same frame. Not verified by eye. |
| F3 | Settings has no close X / Esc | `before-settings-appearance-es.png` | | fixed in code | Close X matches the Stats X; Esc closes unless a rebind or popup is open. Not verified by eye. |
| F4 | **+** profiles menu glued to right window edge | `before-new-tab-profiles-es.png` | | fixed in code | Menu anchors under the **+** and clamps inside the window. Not verified by eye. |
| F5 | Profiles menu does not close on outside click or Esc | `before-new-tab-profiles-es.png` | | fixed in code | Outside click and Esc dismiss the profiles menu and the other chrome popups. Not verified by eye. |
| F6 | Stale agent tab after agent exits | | | fixed in code | Child exit reverts name, icon and Idle. Pinned tabs still have no close X. Not verified by eye. |
| F7 | Closing group/tab one frame late | | | fixed in code | Close applies on the press frame and requests a repaint. Not verified by eye. |
| F8 | Updates **Buscar actualizaciones ahora** plain dim text; check-on-start toggle | `before-settings-updates-es.png` | | fixed in code | Check-now is an outline pill with a spinner and a result line. Startup toggle was already there. Not verified by eye. |
| F9 | Home RECENT duplicate identical cards | `before-home-es.png` | | fixed in code | One card per project key. Not verified by eye. |
| L1 | Hard-coded English in Settings nav / chrome with ES UI | `before-settings-appearance-es.png`, `before-settings-updates-es.png` | `after-appearance-es.png`, `after-updates-es.png` | fixed in code | Settings strings route through `i18n::Key`; nav uses `config.language` each frame. Not verified by eye. |
| L2 | Language select shows None / wrong label | `before-settings-language-es.png` | `after-appearance-es.png` | fixed in code | Language row shows `endonym`; backdrop uses translated Ninguno/Mica/Acrílico. Not verified by eye. |
| L3 | Language select popup width | `before-settings-language-es.png` | `after-appearance-en.png` | fixed in code | Select popup min-width matches control and option labels. Not verified by eye. |
| C1 | On/off toggles look the same | `before-settings-terminal-es.png`, `before-settings-updates-es.png` | `after-settings-terminal-en.png`, `after-settings-updates-en.png` | fixed in code | ON `#EDEDED` track + black knob; OFF black track + `#4A4A4A` knob; 150 ms slide. Not verified by eye. |
| C2 | Segmented control too tall | `before-settings-appearance-es.png` (nav segments) | `after-settings-appearance-en.png` | fixed in code | ~26 px pill, 10 px segment pad, `#181818` inset selected. Not verified by eye. |
| C3 | Key caps uneven | `before-settings-keyboard-es.png` | `after-settings-keyboard-en.png` | fixed in code | 20 px mono chips, min 22 px, 4 px gap. Not verified by eye. |
| C4 | Search placeholders cut off | `before-settings-appearance-es.png` | `after-settings-appearance-en.png` | fixed in code | Search pill hints/icons vertically centered. Not verified by eye. |
| C5 | Settings header scroll overlap | `before-settings-appearance-es.png` | `after-settings-appearance-en.png` | fixed in code | Scroll clipped below title/subtitle/reset. Not verified by eye. |
| C6 | Word separators subtitle | `before-settings-terminal-es.png` | `after-settings-terminal-en.png` | fixed in code | Localized example subtitle on Terminal row. Not verified by eye. |
| FP1 | Font picker huge file-name list | `before-font-picker-es.png` | `after-font-picker.png`, `after-font-picker-es.png` | fixed in code | Family names, search, Monospace/Monoespaciada, Hack checked. Other sits further down the scroll. |
| S1 | Filter label vertical drop inconsistency | `before-terminal-sidebar-es.png` | `after-filters-en-220.png`, `after-filters-es-220.png`, `after-filters-en-420.png` | fixed in code | One bar-wide labels-on/labels-off; 6 px between label and count. Not verified by eye. |
| S2 | Sessions / Files morph animation | | | fixed in code | 250 ms dot-matrix morph; Reduced → cross-fade. Morph not captured in a still shot. Not verified by eye. |
| S3 | Files icon centering | | `after-sidebar-files-en.png` | fixed in code | `--sidebar-view files` capture; small optical nudge on the file glyph. Not verified by eye. |
| S4 | Stats +% badge overlaps ring | | `after-stats-home.png` | fixed in code | `--open-menu stats`; ring sits below badge (±8 px). Badge may be absent until stats load. Not verified by eye. |
| S5 | Settings icon looks like sun not cog | `before-terminal-sidebar-es.png`, `before-home-es.png` | `after-cog-terminal.png` | fixed in code | Title-bar cog: ring teeth + center hole. Not verified by eye. |
| T1 | Tab focus ring after mouse click | `before-tabs-demo-3-es.png` | `after-tabs-demo-opencode-en.png` | fixed in code | Tab nav uses `paint_focus_if_tab_nav` (highlighted only); pointer clicks do not request focus. Not verified by eye. |
| T2 | OpenCode logo invisible on selected pill | `before-tabs-demo-3-es.png` | `after-tabs-demo-opencode-en.png` | fixed in code | Demo tabs name junie/opencode; monochrome logos tint `#262626` on selected pill. Not verified by eye. |
| T3 | Tab min width 140 too wide | `before-tabs-demo-3-es.png` | `after-tabs-demo-opencode-en.png` | fixed in code | Min pill 96 px; content-sized up to 220 px; opencode grows without ellipsis. Not verified by eye. |
| T4 | Git Bash profile missing | `before-settings-terminal-es.png`, `before-new-tab-profiles-es.png` | `after-new-tab-profiles-en.png` | fixed in code | Git Bash listed when `bash.exe` is found (registry InstallPath or default path). Not verified by eye. |
| R1 | RAM baseline 1 vs 3 tabs Private/WS | | | measured | 1 tab 83.3 Private / 79.3 WS; 3 tabs 92.3 / 82.1. Under 100 MB Private. `ANKAR_CONFIG_DIR` + `--demo-tabs`. See `docs/ram.md` prompt 52. |