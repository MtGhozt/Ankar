# Design tokens

Nothing-inspired chrome. Match the approved Home, Working, and Usage mockups in feel. Colours and radii live in `src/ui_theme.rs`. Red means something needs you. Everything else is black, gray, or white.

## Colour

| Token | Hex | Use |
|---|---|---|
| `BG` | `#000000` | window |
| `SURFACE_1` | `#111111` | cards, inputs, chips, sidebar |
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

Filter pills wrap to multiple rows (6 px gap) when the sidebar is narrow; labels collapse to counts only when a full **All N / Waiting N / Working N** row does not fit. **All** always uses the UI font; **Waiting** and **Working** use dot-matrix for the word when the uncollapsed row fits.

Title tabs are width-to-title pills (`TAB_PILL_MIN` 72 … `TAB_PILL_MAX` 220) in one centered `#111` track; **+** lives inside the track.

## Sidebar row anatomy

Session rows are **40 px** tall (`ROW_H`). Archived rows use the same geometry.

```
[ 6px inset bg, RADIUS_ROW 6 ]
|←10.67→|[ 26.7 icon box, 18 glyph ]|←~4→| title (ellipsis)     | optional pin/archive on hover |
        |                            | subtitle (cwd / status)  | status glyph ● (right inset 12) |
```

- **Icon:** agent logo or `FONT_ICONS` glyph, centered in the 26.7 box; text starts at **42.67** px from the left edge.
- **Subtitle:** 11 px-class UI (`SIZE_UI_SMALL`); agent tabs show a dim cwd or a red **NEEDS** waiting line; plain shells show cwd in `TEXT_MUTED`.
- **Status glyph** (right, vertically centered): **Working** = three small static dots; **Waiting** = filled 3.5 px `NEEDS` circle; **Idle** = filled `TEXT_FAINT`; **Exited** = hollow `TEXT_FAINT` ring. Not the footer dot-matrix word.
- **Hover / selected:** background inset 6 px from the row sides; selected uses `ROW_SELECTED`, hover `ROW_HOVER`.

Section and group titles: uppercase dot-matrix when they fit the height rule; accented project names stay in the proportional UI font.

## Dot-matrix glyph rules

Implemented in `src/dotmatrix.rs`: **5×7** cells, drawn as filled circles (no font file).

- Use dot-matrix only when `measure(text, dot_px).y >= 16.0`; otherwise uppercase with the UI font.
- One line; characters outside A–Z, 0–9, and the small punctuation set render as blank width (same as space).
- **Launcher strip:** 7×7 monochrome bitmaps inside outline pills (OpenCode, Cursor, Junie, Copilot, PowerShell, WSL, or first letter); installed = `TEXT`, missing = `TEXT_FAINT`. No badge ring.
- **Chrome:** dot-matrix **ANKAR** (title bar), gear / chart / inbox icons (~7 px tall in 22 px targets), filter **WAITING** / **WORKING** words when uncollapsed, debug **DEV** badge.
- **Stats / usage:** section labels, KPI emphasis, heatmap day letters, and horizontal bar fills use dotted style where the mockups do.

## Status words

Shell footer (right): uppercase dot-matrix **IDLE**, **WAITING**, **WORKING**, or **EXITED** from `session_status_label` (UI language, then uppercased). **Waiting** alone uses `NEEDS`; the other three use `TEXT`. Pitch matches footer chips (`STATUS_WORD_DOT_PX`).

Inbox notification headers use the same uppercase dot-matrix pattern (**WAITING** / **EXITED** above the body line).
