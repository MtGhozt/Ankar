# Design tokens

Nothing-inspired chrome. Match the approved Home, Working, and Usage mockups in feel. Colours and radii live in `src/ui_theme.rs`. Red means something needs you. Everything else is black, gray, or white.

## Colour

| Token | Hex | Use |
|---|---|---|
| `BG` | `#000000` | window, sidebar column |
| `SURFACE_1` | `#111111` | cards, inputs, chips |
| `SURFACE_2` | `#181818` | hover, raised, selected |
| `BORDER` | `#262626` | 1px lines (`STROKE`), or no border |
| `TEXT` | `#EDEDED` | primary text, success, done |
| `TEXT_MUTED` | `#8C8C8C` | dim |
| `TEXT_FAINT` | `#4A4A4A` | faint |
| `NEEDS` | `#E5312B` | needs you only |

Aliases: `ACCENT`, `WAITING`, `ERROR`, and `FILTER_WAITING_DOT` are `NEEDS`. `OK` and `STATUS_DOT_OK` are `TEXT`. `DIFF_ADD` is `TEXT`. `DIFF_DEL` is `TEXT_MUTED`. `LAUNCHER_BADGE` is `TEXT`.

### Red means needs you

Use `NEEDS` only for a waiting agent, an error, an unsaved or pinned marker, and the update pill. **Exception:** the title-bar window **Close** control always uses `NEEDS` for the X; on hover the button fill is `NEEDS` and the X is `TEXT` (`#EDEDED`). Minimize and maximize stay neutral. No green success, no blue highlight, no yellow waiting. Focus rings, links, selection, drag marks, and the file-drop outline are `TEXT`.

`CURSOR` and `TERM_FG` and `terminal/theme.rs` are the terminal palette, not these tokens.

Keyboard focus uses `paint_focus_ring`: white (`TEXT`) outline at `FOCUS_STROKE` (**1.5 px**), outside the control.

## Radii

| Token | Px | Use |
|---|---|---|
| `RADIUS_CARD` (`RADIUS_POPUP`) | 14 | cards, popups |
| `RADIUS_INPUT` (`RADIUS_CTRL`) | 12 | inputs and egui widgets |
| `RADIUS_PILL` (`RADIUS_KBD`) | 127 | chips and short buttons (fully round up to 254px tall) |
| `RADIUS_ROW` | 6 | list rows (unchanged) |

Tab bodies stay full-width and square. There is no always-on motion beyond the working spinner (three static dots in the sidebar; no timer).

## Pills

Short controls use `RADIUS_PILL` (127 px) so they read as capsules up to 254 px tall.

| Kind | Fill | Stroke | Selected / active |
|---|---|---|---|
| Outline chip (footer cwd/branch, filter segment) | transparent or `SURFACE_1` | 1 px `CHIP_BORDER` (`BORDER`) | `SURFACE_2` fill, `TEXT` label |
| Tab track segment | `#111111` (`SURFACE_1`) | inside track, no per-pill border | active tab `#EDEDED` fill, black title text |
| Launcher / sidebar **+** | `BUTTON_BG` | 1 px `BORDER` | hover `SURFACE_2` |
| Settings / stats range | outline like chips | same | invert: light fill, dark text |

Filter pills use the UI font with **label + count** (e.g. **All 3**), wrap to multiple rows (6 px gap) when the sidebar is narrow, and collapse to counts only when a full label row does not fit.

Title tabs are width-to-title pills (`TAB_PILL_MIN` 140 … `TAB_PILL_MAX` 220) in one centered `#111` track sized to the tab cluster (no extra empty dark pill); truncated titles ellipsis, then marquee on hover; **+** lives inside the track.

## Title-bar anatomy

Left cluster: dot-matrix **ANKAR**, then (only while the sidebar column is hidden) the same round panel toggle as the sidebar hide control — black circle, 1 px `BORDER`, muted panel icon, hover `SURFACE_2`, Show-sidebar tooltip; click reopens the column. When the sidebar is visible that control is not in the title bar (hide stays on the sidebar switch row).

Centre: cluster-sized `#111` tab track and pills (see **Pills**). Right: changes chip when open, optional update pill, then caption buttons and vector tool icons (**Title-bar tool icons**).

## Sidebar column anatomy

The column is flush to the window (`#000` / `SIDEBAR_BG`), width **220–420** px (persisted). **1 px** `BORDER` on the right edge against the pane only — no inset card and no horizontal rules under the dot-matrix title or above the launcher / **Archived** bands (search keeps its underline).

- **Title:** dot-matrix **SESSIONS** or **FILES** (UI language, uppercased), laid out with `dotmatrix::measure`. Switching views cross-fades the dots for 200 ms and repaints only during that fade.
- **Switch:** under the title. Sessions / Files pill (`>_` and file glyphs) and a black circle hide control (`BG` fill, 1 px `BORDER`, `TEXT_MUTED` icon, hover `SURFACE_2`). Tooltip closes the whole sidebar.
- **New session:** full-width outline pill (14 px plus, label, chord hint shrinks then drops when tight); folder icon and small chevron open the directory picker; right-click **New session in folder**; profile menu via Ctrl+Shift+N.
- **Search:** underline field, Ctrl+Shift+L; filter pills All / Waiting / Working / Idle (UI label + count). Waiting has a **NEEDS** dot and Working has three dots, same glyphs as the rows. Pills wrap, then count-only when narrow.
- **List:** dim uppercase UI **project** headers with a chevron (not dot-matrix). **Pinned** first; rows scroll in the column.
- **Bottom:** wrapping launcher pills (logo + name, **~20 px** logos, same atlas as Home; faint when not installed). No rules above the launchers or above **Archived**. Archived is an archive-box icon, the label, then the count; it opens the slide-up drawer.

## Sidebar row anatomy

Session rows are **40 px** tall (`ROW_H`). Archived rows use the same geometry.

```
[ 6px inset bg, RADIUS_ROW 6 ]
|←pad→|[ ~20 logo ]|←gap→| title (ellipsis)              | pin / archive (hover) / status |
      |              | subtitle e.g. 2m · working        |                              |
```

- **Logo:** agent atlas entry or fallback glyph, **~20 px** on the left; title ellipsizes beside it.
- **Subtitle:** 11 px-class UI (`SIZE_UI_SMALL`): `{age} ·` + activity (`working`, `idle`, `waiting`, `done`, `exited (code)`), or cwd when that reads better; waiting lines may use **NEEDS**.
- **Row actions** (right): pin and archive on hover; status glyph always (vertically centred). **Working** = three static dots; **Waiting** = filled 3.5 px **NEEDS** circle; **Idle** = **TEXT_FAINT** dot; **Exited** = hollow **TEXT_FAINT** ring. Not the footer dot-matrix word.
- **Hover / selected:** background inset 6 px from the row sides; selected `ROW_SELECTED`, hover `ROW_HOVER`.

## Title-bar tool icons

Vector strokes (not dot-matrix): **settings** = tick-ring gear, **agent usage** = dotted bar chart, **inbox** = redrawn bell (bow + clapper). **1.5 px** stroke (`BAR_ICON_STROKE`), **16 px** inner box, default `TEXT_MUTED`, hover `TEXT` (`#EDEDED`). Inbox keeps a red dot when it has notifications.

## Dot-matrix glyph rules

Implemented in `src/dotmatrix.rs`: **5×7** cells, drawn as filled circles (no font file).

**Dot-matrix only for display text with measured layout:** pick pitch so `measure(text, dot_px).y` fits the target height (often ≥ 16 px); otherwise use uppercase UI type at the same size. Never guess pitch from a fixed cell size alone.
- One line; characters outside A–Z, 0–9, and the small punctuation set render as blank width (same as space).
- **Chrome:** dot-matrix **ANKAR** (title bar), debug **DEV** badge.
- **Stats / usage:** section labels, KPI emphasis, heatmap day letters, and horizontal bar fills use dotted style where the mockups do.
- **Not dot-matrix:** filter pill words, project group titles, launcher glyphs, or title-bar tool icons (see above).

## Status words

Shell footer (right): uppercase dot-matrix **IDLE**, **WAITING**, **WORKING**, or **EXITED** from `session_status_label` (UI language, then uppercased). **Waiting** alone uses `NEEDS`; the other three use `TEXT`. Pitch matches footer chips (`STATUS_WORD_DOT_PX`).

Inbox notification headers use the same uppercase dot-matrix pattern (**WAITING** / **EXITED** above the body line).
