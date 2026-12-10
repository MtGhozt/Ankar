# Polish 52 — baseline (step 0) + after shots (step 8)

Before shots from step 0; after shots under `docs/harness/shots/52/` from step 8 `--screenshot` runs (`ANKAR_CONFIG_DIR` temp config).

| id | item | before shot(s) | after shot | status | note |
|---|---|---|---|---|---|
| F1 | Right-click session row → no menu (sidebar + Home) | `before-terminal-sidebar-es.png`; CLI `--open-menu session-context` forced: `before-session-menu-es.png` | `after-session-menu-es.png` | done | `Popup::width(180)`; menu anchored at pointer. `--open-menu session-context --lang es`. |
| F2 | Settings **Inicio**/Home tab click does not leave Settings | `before-settings-appearance-es.png` | `after-appearance-es.png` | done | Tab click closes Settings same frame. |
| F3 | Settings has no close X / Esc | `before-settings-appearance-es.png` | `after-appearance-es.png` | done | Close X like Stats; Esc closes unless rebind or select popup is open. |
| F4 | **+** profiles menu glued to right window edge | `before-new-tab-profiles-es.png` | `after-new-tab-profiles-es.png` | done | Menu under **+**, clamped in window. |
| F5 | Profiles menu does not close on outside click or Esc | `before-new-tab-profiles-es.png` | `after-new-tab-profiles-es.png` | done | Outside click and Esc dismiss chrome popups. |
| F6 | Stale agent tab after agent exits | — | N/A (still) | done | Child exit reverts name, icon, Idle; no stable agent child in `--screenshot`. |
| F7 | Closing group/tab one frame late | — | N/A (still) | done | Close on press frame; timing not shown in a PNG. |
| F8 | Updates **Buscar actualizaciones ahora** plain dim text; check-on-start toggle | `before-settings-updates-es.png` | `after-updates-es.png`, `after-settings-updates-en.png` | done | Check-now outline pill + spinner; startup toggle unchanged. |
| F9 | Home RECENT duplicate identical cards | `before-home-es.png` | `after-home-es.png` | done | One card per project key. |
| L1 | Hard-coded English in Settings nav / chrome with ES UI | `before-settings-appearance-es.png`, `before-settings-updates-es.png` | `after-appearance-es.png`, `after-updates-es.png` | done | Settings strings via `i18n::Key`; nav follows `config.language` each frame. |
| L2 | Language select shows None / wrong label | `before-settings-language-es.png` | `after-appearance-es.png` | done | Language row `endonym`; backdrop uses translated Ninguno/Mica/Acrílico. |
| L3 | Language select popup width | `before-settings-language-es.png` | `after-appearance-en.png` | done | Select popup min-width matches control and labels. |
| C1 | On/off toggles look the same | `before-settings-terminal-es.png`, `before-settings-updates-es.png` | `after-settings-terminal-en.png`, `after-settings-updates-en.png` | done | ON `#EDEDED` + black knob; OFF black + `#262626` + `#4A4A4A` knob; 150 ms slide. |
| C2 | Segmented control too tall | `before-settings-appearance-es.png` (nav segments) | `after-settings-appearance-en.png` | done | ~26 px pill, 10 px segment pad, `#181818` inset selected. |
| C3 | Key caps uneven | `before-settings-keyboard-es.png` | `after-keyboard-es.png`, `after-settings-keyboard-en.png` | done | 20 px mono chips, min 22 px, 4 px gap. |
| C4 | Search placeholders cut off | `before-settings-appearance-es.png` | `after-settings-appearance-en.png` | done | Search pill hints/icons vertically centered. |
| C5 | Settings header scroll overlap | `before-settings-appearance-es.png` | `after-settings-appearance-en.png` | done | Scroll clipped below title/subtitle/reset. |
| C6 | Word separators subtitle | `before-settings-terminal-es.png` | `after-settings-terminal-en.png` | done | Localized example subtitle on Terminal row. |
| FP1 | Font picker huge file-name list | `before-font-picker-es.png` | `after-font-picker.png`, `after-font-picker-es.png` | done | Family names via `term_fonts`; search; Monospace first; Hack checked. |
| S1 | Filter label vertical drop inconsistency | `before-terminal-sidebar-es.png` | `after-filters-en-220.png`, `after-filters-es-220.png`, `after-filters-en-420.png` | done | All labels on or all off bar-wide; 6 px label–count gap. |
| S2 | Sessions / Files morph animation | — | N/A (animation) | done | 250 ms dot-matrix morph; **Reduced** → cross-fade. No still captures mid-morph. |
| S3 | Files icon centering | — | `after-sidebar-files-en.png` | done | `--sidebar-view files`. |
| S4 | Stats +% badge overlaps ring | — | `after-stats-home.png` | done | `--open-menu stats` on Home. Badge may be absent until stats load. |
| S5 | Settings icon looks like sun not cog | `before-terminal-sidebar-es.png`, `before-home-es.png` | `after-cog-terminal.png` | done | Title-bar cog: ring teeth + center hole. |
| T1 | Tab focus ring after mouse click | `before-tabs-demo-3-es.png` | `after-tabs-demo-opencode-en.png` | done | `paint_focus_if_tab_nav` — keyboard tab nav only. |
| T2 | OpenCode logo invisible on selected pill | `before-tabs-demo-3-es.png` | `after-tabs-demo-opencode-en.png` | done | `--demo-tabs` junie/opencode; monochrome logos `#262626` on selected pill. |
| T3 | Tab min width 140 too wide | `before-tabs-demo-3-es.png` | `after-tabs-demo-opencode-en.png` | done | Min 96 px, max 220 px; content-sized width. |
| T4 | Git Bash profile missing | `before-settings-terminal-es.png`, `before-new-tab-profiles-es.png` | `after-new-tab-profiles-en.png` | done | Git Bash when `bash.exe` is found (registry or default path). |
| R1 | RAM baseline 1 vs 3 tabs Private/WS | — | N/A (numbers) | measured | 1 tab 83.3 Private / 79.3 WS; 3 tabs 92.3 / 82.1. `ANKAR_CONFIG_DIR` + `--demo-tabs`. `docs/ram.md` § Prompt 52. |