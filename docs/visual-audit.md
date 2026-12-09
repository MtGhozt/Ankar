# Visual audit (prompt 50, step 6)

Checked against `docs/harness/DESIGN.md` and the identity rule: everything sits on `#000`; controls are black with a 1 px `#262626` outline; `#181818` is selected or hovered only; no gray filled cards or panels at rest; red (`NEEDS`) only when something needs you (plus the title-bar Close control and the update pill). Not verified by eye.

Layout guard widths 220 / 280 / 340 were not changed.

## Fixed

| Screen | What was wrong | Change |
|---|---|---|
| Zoom toast, config toast | `#181818` fill, radius 6 | Black fill, `RADIUS_CARD`, 1 px `BORDER` |
| Pane ZOOM chip | `#111` fill, radius 4 | Black at rest, `SURFACE_2` on hover, `RADIUS_PILL` |
| Find bar | `#111` fill, radius 4 | Black, `RADIUS_INPUT`; match buttons use `RADIUS_ROW` |
| Open-link dialog | `#181818` fill, radius 6 | Black, `RADIUS_POPUP` |
| Paste dialog and its pills | Card `#111`; pills `#181818` at rest | Black card; pills black, `#181818` only on hover |
| Home prompt | `#111` fill | Black, existing outline |
| Home launcher cells | Radius 12 (not a capsule) | `RADIUS_PILL`, still black until hover |
| Dir picker "Open here" | `#181818` fill, no stroke | Black, 1 px outline, `#181818` on hover |
| Inbox filter chip and rows | Chip `#111` and radius 4; row hover radius 4 | Black pill; row hover `RADIUS_ROW` |
| Changes Commit chip, confirm, file heads | `#111` or `#181818` at rest; confirm was a washed red | Black plus outline; destructive confirm is solid `NEEDS` |
| Stats KPI cards, chart boxes, range track | `#111` fill at rest; track had no outline | Black fill, 1 px outline; selected range still inverts |
| Stats delta badges | `#181818` / `#111` pills, radius 4 | Black capsules with a 1 px outline |
| Stats agent rows | Hover/selected radius 4 | `RADIUS_ROW` |
| Usage heatmap | Busiest cell used `NEEDS` | Gray ramp only |
| File-drop overlay | `#111` scrim | Black scrim; dashed outline stays `TEXT` |

## Open

Settings is listed only. Do not restyle it here (prompt 51). `src/settings_controls.rs` is in-progress and was not committed.

| Screen | Issue | Why it stays open |
|---|---|---|
| Settings preview | Diff sample uses green `#3DDC97`. Frame radius is 8, not `RADIUS_CARD` (14). | Prompt 51 owns Settings. |
| Settings nav | Row radius 8, not `RADIUS_ROW` (6). Selected `#181818` is fine. | Same. |
| Settings swatches | Blue `#0F8CEC` and tan `#C4A882` sit outside black / gray / white / needs-red. | Same. They are palette picks, not chrome. |
| Settings controls (WIP) | Shared radius constant is 8. Segment thumbs use radius 6 inside a pill track. Search outline is 10 px. Shortcut chips use radius 4. | Untracked prompt 51 file. Fills already follow the identity rule. |
| egui `Visuals` | `panel_fill`, `window_fill`, and noninteractive widget fills are `SURFACE_1` (`#111`). `BUTTON_BG` is still `SURFACE_2`. Stock buttons (changes Cancel, commit-message Commit) therefore do not get the black-plus-outline treatment. | One theme change restyles every default widget, including Settings. |
| Menus, palette, inbox chrome | `RADIUS_POPUP_CHROME` is 10. DESIGN popups are 14 (`RADIUS_POPUP`). | One constant, but it restyles every menu. Left until it can be seen. |
| Tab track | `#111` track, light active pill. | DESIGN specifies that track. Not a resting gray card. |
| File viewer header | 1 px rule under the path. | Separates the path from the text. Not clearly a leftover sidebar rule. |
| Changes header, action bar, file column | 1 px rules between header, confirm bar, and the file list. | Same: structure, not a stray sidebar divider. |
| Diff hunk rows | Hunk lines fill `SURFACE_1`. | Flattening them removes the only hunk marker. |
| Diff cards | Corner radius is 6 (`RADIUS_ROW`), not `RADIUS_CARD` (14), including the square top when expanded. | Coupled to the hunk body stroke. A radius change needs a look. |
| Update pill | Red wash, no 1 px outline. | DESIGN allows `NEEDS` on the update pill. Outline would be a new treatment. |
| Inbox title | Hard-coded English "Notifications", "This tab", "All tabs", "No notifications". | Copy, not a fill or radius. |
| Terminal grid | Cell colours, cursor blue, and selection come from the terminal palette. | DESIGN excludes `CURSOR`, `TERM_FG`, and `terminal/theme.rs` from these tokens. |

Screens that already match and were not changed: title-bar ANKAR and caption buttons (Close is `NEEDS`), tab pills, sidebar column (`#000`, one right-edge rule, underline search only), session and filter rows, launcher pills, footer chips, command-palette rows (transparent until selected).
