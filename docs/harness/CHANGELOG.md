# Changelog (harness)

Digest for agents. User-facing history: `CHANGELOG.md` at the repo root.

## [Unreleased]

### Prompt 51

- **Settings:** full-page layout (`settings.rs`, `settings_pages.rs`, `settings_controls.rs`) with left nav (seven categories, search, dot-matrix **SETTINGS**), ~84 config rows across Appearance → Updates & About, live preview, window opacity (70–100 %) and backdrop (None / Mica / Acrylic), **Start with Windows** (HKCU Run), Files viewer rows, per-launcher toggles, and Updates actions (check now, config path, open logs).
- **Keyboard:** 24 rebindable chords (`shortcuts::ROW_COUNT`), two-column table, click-to-rebind with Esc cancel, per-row and Reset all, **Ctrl+Tab** Next/previous vs Most recent; overrides in `config.toml` `[shortcuts]`; app-chord guard blocks rebound keys from the PTY.
- **Design** (`docs/harness/DESIGN.md`): settings page anatomy and control kit.
- **Testing / shots:** `settings_content_stays_inside_the_panel` at 900 / 1280 / 1920; `ankar.exe --screenshot` pages (`docs/harness/screenshots.md`). Mockup checklist in `docs/settings.md`.
- **RAM** (`docs/ram.md` § prompt 51): 3-tab idle not verified (agent could not confirm three shells); target unchanged vs prompt 50 / § prompt 48 (**91.1** MB private for 3 tabs).

### Prompt 50

- **Design** (`docs/harness/DESIGN.md`): identity (black + outline; gray only hover/selected), motion rules, segmented controls, menus/popups, Home cards + launcher grid.
- **Chrome**: `settings_controls` (segmented, toggles, menus); restyled context menus/popups; Home launcher grid and outline project cards; sliding segment thumbs and sidebar motion (`motion.rs`).
- **RAM** (`docs/ram.md` § prompt 50): 3-tab protocol not driven (SendKeys denied in agent shell); 1-tab fresh isolated config **113.0** MB Private, **93.0** WS, **0%** CPU over 10 s.

### Prompt 49

- **Sidebar:** pure black (`#000`) flush column; dot-matrix **SESSIONS** / **FILES** title restored; no title-row or footer-band divider lines; round hide toggle; filter-pill status glyphs match rows; **Archived** archive-box icon.
- **Title bar:** round **Show sidebar** toggle beside **ANKAR** when the column is hidden; wider tab pills (`TAB_PILL_MIN` 140).

### Prompt 48

- **Sidebar:** flush column; top row Sessions/Files pill and hide toggle; full-width **New session**
  pill with directory picker; no **SESSIONS** title; ~20 px row logos; `2m · working` subtitles;
  hover pin/archive; wrapping launcher pills (logo + name); **Archived** drawer. `docs/sidebar.md`
  checklist (all items ticked).
- **Layout guard:** sidebar overflow checked against the flush **panel** rect (220 / 280 / 340), not the
  clip rect alone (`sidebar_content_stays_inside_the_panel`).
- **Home / chrome:** opening a file from Home Files routes the viewer via `home_file_viewer_tab_index`;
  inbox bell redrawn; logo/footer edge spacing.
- **RAM** (`docs/ram.md` § prompt 48): 3 PowerShell tabs idle **91.1** MB Private.

### Prompt 42

- **RAM / binary** (`docs/ram.md`): release Private MB Home 80.5, 1 tab 83.6, 3 tabs 96.3, 10 tabs
  141.2; idle CPU ~0.8% of one core; `ankar.exe` 12.1 MiB (0.1.2 / build r15).
- **Viewer memory**: syntect syntax set and theme dropped on the highlight thread after colouring
  (~4.5 MB less on a large viewer file; Home / 1 / 3 tab idle essentially flat).
- **Architecture**: `docs/harness/REVIEW.md`; tab strip, caption buttons, chromeless edge resize moved
  to `src/tab_bar.rs` (`app.rs` 2908→2034 lines); stale `allow(dead_code)` on `ShellProfile.kind` removed.
- **Terminal links** (`terminal/links.rs`): quoted paths with spaces; bare relative files with optional
  `:line[:col]`; URL trailing `) ] ; , .` trim with balanced parens/brackets; http(s) + existing local
  allowlist unchanged; unit tests.