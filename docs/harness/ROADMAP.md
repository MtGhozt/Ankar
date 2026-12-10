# Roadmap

Open work, most important first. Remove items when done (and add them to FEATURES.md).

## Done (0.1.1–0.1.2)

- Per-user NSIS installer (English / Español), `scripts\build-dist.cmd`, SHA256SUMS.
- CLI: `ankar [PATH]`, `--version`, `--help`.
- Optional GitHub update check, tab-bar pill, **Update & Restart** (WinHTTP download, CNG SHA-256, `/S /RELAUNCH`, temp cleanup).
- Installer PATH via `ankar --path-add` / `--path-remove` (long PATH safe; `PathComponent` for silent updates).
- Paste / OSC / Ctrl+Click hardening; broken `config.toml` left on disk with a toast.
- Shell prompt reports cwd (tab, sidebar, footer follow `cd` without `$PROFILE` edits).
- Home tab, UI language (en/es), debug `%APPDATA%\Ankar-dev`.

## Done (0.1.3)

- Home prompt spacing/layout gap (design review).
- Agent usage × close (like viewer/changes); loading skeletons instead of a blank page.
- Agent-usage chart section titles and table headers follow UI language.
- Icon tooltips with matching keyboard shortcut (EN/ES).
- Modal focus: Tab ring, Enter, Esc in Settings, palette, multiline-paste confirm, update popover; terminal Tab unchanged.
- Terminal font zoom (Ctrl+=/-/0, Ctrl+wheel, persist); window restore via `window.json`.
- **Update & Restart:** verified 0.1.2 → 0.1.3 on GitHub (2026-12-07): download, SHA-256, `/S /RELAUNCH`, session restore.

## Done (0.1.4)

- Viewer `file:line` jump scrolls the line to about one-third down the pane (not flush to the top).
- Git branch/changed-file chips refresh on Win32 directory changes (work tree + `.git`, debounced) instead of a 5 s poll.
- Terminal cursor blinks while the pane is focused (`cursor_blink` in Settings; solid when idle or host disables blink).
- Tab bar keyboard focus rings on tabs and title-bar controls.
- File viewer takes keyboard focus so keys work without clicking the pane first.

## Verify by eye (written, never seen running)
- Explorer folder context **Open in Ankar** after install with that component enabled.
- Silent uninstall: `Ankar-Setup-<version>.exe /S` install, then uninstall from Settings — install tree removed; `%APPDATA%\ankar` kept.
- **0.1.3 QoL / a11y:** Home prompt spacing, stats × and load placeholders, tooltip chords, modal focus rings, font zoom toast, window restore on a second monitor — not verified in prompt 40.

## QoL and accessibility

- Viewer pane as a real layout leaf (splits the focused pane, not the whole tab); persist its ratio.

## Done (prompt 42 — RAM / audit)

- `docs/ram.md` release baseline (Home / 1 / 3 / 10 tabs, stats + viewer scenarios;
  12.1 MiB `ankar.exe`).
- Viewer drops syntect grammar set after colouring (−4.5 MB on large file).
- `docs/harness/REVIEW.md`; tab strip → `src/tab_bar.rs` (`app.rs` slimmed).

## Done (0.2.0 — visual redesign)

- Design tokens (`ui_theme.rs`), dot-matrix status, chrome/tab bar, Home, agent usage, and remaining surfaces (settings, palette, viewer, changes, paste confirm, update popover) aligned to `docs/harness/DESIGN.md`. Not verified by eye end-to-end.

## Done (prompt 46 — redesign polish)

- Tab bar title pills, sidebar overflow fixes, footer/status dot-matrix words, dotted stats bars, drag-drop overlay; `DESIGN.md` anatomy + `docs/ram.md` § prompt 46 idle readings. Not verified by eye end-to-end.

## Done (prompt 47 — chrome layout)

- Sidebar UI-font filter pills, measured **SESSIONS**, UI project headers, coloured launchers,
  centred row actions. Title bar cluster track, tab marquee, vector 16 px tool icons. Settings
  measured header and off toggles. `layout_guard.rs` headless clip/galley guard. Not verified by eye.

## Done (prompt 48 — sidebar rebuild)

- Flush sidebar shell (Sessions/Files + hide, New session pill + picker, no **SESSIONS** title,
  ~20 px logos, `2m · working` subtitles, launcher pills with names, Archived drawer).
  `layout_guard` sidebar pass uses the panel rect (220/280/340). Files-from-Home viewer routing,
  bell icon, edge spacing. `docs/sidebar.md` checklist; `docs/ram.md` § prompt 48 idle 3-tab
  reading. Not verified by eye.

## Done (prompt 52 — polish)

Session menu, Settings navigation/close, chrome popups, agent tab revert, i18n settings, toggles/segments/key caps, font picker (`term_fonts`), sidebar filters/morph/stats/cog, tab focus and widths, Git Bash profile, RAM with `ANKAR_CONFIG_DIR`. Checklist and shots: `docs/polish-52.md`, `docs/harness/shots/52/`.

## Done (prompt 43 — idle CPU / RAM / links)

- Unfocused and minimized idle CPU ~0% (job completion port, no idle repaint timer;
  `docs/ram.md` § Idle CPU 2026-12-06).
- Startup RAM checkpoints; window icon decoded at 256 px (~4 MB;
  `docs/ram.md` § Startup checkpoints 2026-12-06).
- Quoted spaced paths as Ctrl+Click links; viewer jump-to-line gray fade; leave-Ankar dialog
  only for deceptive URLs.

## Authenticode / SignPath

- Signed installer so SmartScreen stops warning on first run.

## Ideas (not scheduled)

- Warp-style command blocks (the input history).

## Leftovers

- Window pops were not reproduced. Guard in place: minimized or tiny frames never resize the
  terminals; a DPI change applies the new grid at once. If pops remain, the log says when.
- Git facts come from a Win32 directory watch (work tree and `.git`), debounced, plus a 60 s focused fallback. No watcher crate.
- Discard all keeps untracked files (`git reset --hard`); revert deletes one untracked file.
- Inbox lists agent-done and non-zero exits only; agents have no "needs input" report.
- Sidebar has no Idle filter pill: the filter bar keeps a fixed natural width.
- Status: a TUI that keeps printing while idle stays Working until `waiting_timeout_secs`.
- RAM: 10-tab idle exceeds the 3-tab goal (141.2 MB private); see `docs/ram.md` § baseline 2026-12-06.
  Prompt 48 re-ran 3-tab idle (**91.1** MB private, § prompt 48); glow/GL window step (~64 MB on
  the test GPU) has no further cut documented.
- Spec says palette on Ctrl+K; the binding is Ctrl+Shift+K (Ctrl+K belongs to shells).
- Group keys are case-sensitive now; collapsed groups saved in lowercase need re-collapsing.
- Stats AGENTS subline shows "N agents" — no real concurrency metric yet.
- Ankar / cursor-agent have no token metadata; filtering by them leaves token charts at zero.