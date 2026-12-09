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

Use `NEEDS` only for a waiting agent, an error, an unsaved or pinned marker, and the update pill. No green success, no blue highlight, no yellow waiting. Focus rings, links, selection, drag marks, and the file-drop outline are `TEXT`.

`CURSOR` and `TERM_FG` and `terminal/theme.rs` are the terminal palette, not these tokens.

Keyboard focus uses `paint_focus_ring`: white (`TEXT`) outline at `FOCUS_STROKE` (**1.5 px**), outside the control.

## Radii

| Token | Px | Use |
|---|---|---|
| `RADIUS_CARD` (`RADIUS_POPUP`) | 14 | cards, popups |
| `RADIUS_INPUT` (`RADIUS_CTRL`) | 12 | inputs and egui widgets |
| `RADIUS_PILL` (`RADIUS_KBD`) | 127 | chips and short buttons (fully round up to 254px tall) |
| `RADIUS_ROW` | 6 | list rows (unchanged) |

Tab bodies stay full-width and square. The pill tab cluster in the mockup is a later layout step. There is no always-on motion beyond the existing working spinner.
