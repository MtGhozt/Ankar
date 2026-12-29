# Design tokens

Nothing-inspired chrome on pure black. Match the approved Home, Working, and Usage mockups in feel. Colours and radii live in `src/ui_theme.rs`. Red means something needs you. Everything else is black, gray, or white.

## Identity

Everything sits on **`#000000` (`BG`)**. At rest, controls are **black** with a **1 px `#262626` (`BORDER`)** outline — no gray fill on panels, cards, tracks, or popups until interaction.

**`#181818` (`SURFACE_2`)** is only for **selected** or **hovered** state: segmented thumbs, menu row hover, sidebar switch/filter selection, Settings toggles and segments, Home cards and launcher pills on hover. Do not use gray-filled cards or panels at rest.

Legacy **`#111111` (`SURFACE_1`)** remains for a few chrome pieces (e.g. title tab track, some chips) where the mockup still calls for a dark track; new Prompt 50 surfaces follow the black + outline rule above.

`NEEDS` (`#E5312B`) only for "needs you" (see below). `TEXT` / `TEXT_MUTED` / `TEXT_FAINT` for copy. Keyboard focus: white outline at `FOCUS_STROKE` (**1.5 px**), outside the control (`paint_focus_ring`).

### Red means needs you

Use `NEEDS` only for a waiting agent, an error, an unsaved or pinned marker, and the update pill. **Exception:** title-bar **Close** always uses `NEEDS` for the X; on hover the button fill is `NEEDS` and the X is `TEXT`. Minimize and maximize stay neutral. No green success, no blue highlight, no yellow waiting. Focus rings, links, selection, drag marks, and the file-drop outline are `TEXT`.

`CURSOR`, `TERM_FG`, and `terminal/theme.rs` are the terminal palette, not these tokens.

## Motion

Animations are **short (120–250 ms)**, **ease-out** (`motion::ease_out_cubic` or `ctx.animate_*_with_time_and_easing`). Drive them with an explicit **start time** or egui animation ids; call **`request_repaint` only while the animation is still running** so idle CPU and RAM do not drift.

Examples in code: popup open **~120 ms** fade/slide (`apply_popup_open_anim`); menu/hover fills **100 ms** (`hover_fade`); sidebar Sessions/Files and filter **~180 ms** sliding thumb (`seg_pos`); sidebar show/hide **200 ms**; collapsible sections **200 ms** (`open_amount`); dot-matrix view title morph **250 ms** (`paint_morph`); launch loader and toasts only repaint while visible.

There is no always-on decorative motion beyond the working spinner (three static dots in the sidebar unless a session is Active).

## Segmented control

Shared pattern: **outline track** (1 px `BORDER`, 8–12 px corner radius), **black interior**, **`SURFACE_2` thumb** for the selected segment (slides ~180 ms between indices), **hover fade** on non-selected segments only. Labels use `TEXT` when selected, `TEXT_MUTED` otherwise.

| Where | Module | Notes |
|---|---|---|
| Settings (cursor shape, scroll bar, range pills, …) | `settings_controls::segmented` | **~26 px** tall; 8 px outer radius; **~10 px** inner segment pad; `#181818` selected thumb |
| Sidebar Sessions / Files | `sidebar/mod.rs` | Pill track; icon + label; scales down when narrow |
| Sidebar session filters (All / Waiting / …) | `sidebar/mod.rs` | Equal-width segments; label + count; status marks in the label row |

Title tabs use a separate mockup: `#111` track with a light active pill (not the sliding-thumb control).

## Menus and popups

Context menus, dropdowns, and modal chrome use **`popup_chrome_frame`**: **`BG` fill**, 1 px `BORDER`, popup corner radius, light shadow. Open animation: ~120 ms opacity + small upward slide; repaints stop when `t >= 1`.

Menu rows (`menu_row`): fixed height, optional leading icon, label, dim shortcut on the right. Hover uses **`SURFACE_2` via `hover_fade`** (not a permanent gray row). Wired through `show_context_menu` / `show_menu_popup` with `ankar_menu_style` (tight spacing).

Settings dropdowns (`settings_controls::select`) use the same black + bordered trigger; the list is black with bordered frame; selection via egui `selectable_label`.

## Settings page anatomy

Full-page under the tab bar: the sessions sidebar hides while Settings is open (`settings.rs`).

| Region | Size / rule | Content |
|---|---|---|
| Left nav | **200 px** | Dot-matrix **SETTINGS**, subtitle, **Search settings** pill, seven categories (icon + label; Keyboard shows a **29** badge) |
| Nav gap | **28 px** | Black gutter between nav and page |
| Page column | `settings_content_panel`; min **420 px** wide | Category title, one-line subtitle, **Reset section** outline pill (top right on category pages; **Reset all** on Keyboard) |
| Scroll body | Thin floating scroll bar | Dim **uppercase** section labels; rows separated by 1 px `BORDER` hairlines |

Selected nav item: `SURFACE_2` pill. Page background stays `BG`. **Close X** (same as Stats) and **Esc** close Settings unless a shortcut rebind or select popup is open; **Home** in the tab bar also closes Settings that frame. Esc still cancels an in-progress rebind. Global search in the nav jumps to the first matching row label.

Categories map to `settings/<leaf>` for screenshots (`docs/harness/screenshots.md`): appearance, terminal, sessions, notifications, keyboard (`shortcuts` alias), files, updates.

## Settings control kit (`settings_controls.rs`)

Shared kit for every settings row: title left, optional muted subtitle, control right (max **280 px** column). Rest state: `BG` + 1 px `BORDER`; `SURFACE_2` only on selected segments, rebind capture, and toggle knob on.

| Control | Size / radius | Notes |
|---|---|---|
| `row` | **40 px** (no subtitle) / **52 px** (with subtitle) | Hairline under each row |
| `segmented` | **~26 px** tall (`SEG_H`); outer **8 px**; **~10 px** inner segment pad | Same thumb pattern as global segmented table |
| `toggle` | **36×20 px**; knob **6 px** radius | **ON:** `#EDEDED` track, black knob. **OFF:** black track, 1 px `#262626`, `#4A4A4A` knob. **150 ms** slide |
| `select` / outline controls | **~28 px** tall | `select` **140×28**; search pill and outline buttons match `CTRL_H` |
| `slider` | **120×18 px** track; value label right | 1 px track + **6 px** knob |
| `search_pill` / nav search | **28 px** tall; `RADIUS_PILL` | Search icon inset; optional tail count (e.g. **29 shortcuts**) |
| `swatches` | **22 px** circles | Selected swatch gets white ring |
| `key_cap` | **20 px** tall, min **22 px** wide, **4 px** gap, radius **4 px** | Mono keyboard table chips |
| `outline_button` | `RADIUS_PILL` | Icon left of label (Reset section / Reset all) |
| `underline_text` | ~**160 px** | Startup/new-tab custom path, word separators, custom editor; 1 px bottom line |
| `danger_text` | — | **Reset all settings** (red, confirm) on Updates |

Appearance adds a bounded **Preview** box (outline, live caption) above the color/font rows. Keyboard: full-width shortcut search, two-column grouped table, **Ctrl+Tab behavior** segmented row under the table.

## Home surface

Layout (top of scroll): dot-matrix **clock** and greeting, **analog second hand** on the hero ring, prompt row, **Pinned** then **Recent** section headers (uppercase UI), **launcher grid** at the bottom.

**Project cards** (`card_grid`): responsive columns (min width 148 px pinned / 200 px recent, 10 px gap), **68 px** tall, **`RADIUS_CARD` (14 px)**. Rest: black fill + 1 px outline. Hover: `SURFACE_2`. Pinned rows may show a **NEEDS** dot when the session needs you.

**Launcher grid** (`launcher_grid`): responsive columns (min **140 px**, 8 px gap), **40 px** pill rows (logo **22 px** + name). Rest: black + outline (`RADIUS_PILL`). Hover: `SURFACE_2`. Installed launchers run; missing commands open a PowerShell tab with a not-installed message.

Home repaints once per second for the clock; no ConPTY until the prompt submits.

## Colour (reference)

| Token | Hex | Use |
|---|---|---|
| `BG` | `#000000` | window, sidebar column, control fill at rest |
| `SURFACE_1` | `#111111` | legacy dark tracks (tab bar), some chips |
| `SURFACE_2` | `#181818` | hover, selected segment thumb, transient fills only |
| `BORDER` | `#262626` | 1px outlines (`STROKE`) |
| `TEXT` | `#EDEDED` | primary text, success, done |
| `TEXT_MUTED` | `#8C8C8C` | dim |
| `TEXT_FAINT` | `#4A4A4A` | faint |
| `NEEDS` | `#E5312B` | needs you only |

Aliases: `ACCENT`, `WAITING`, `ERROR`, and `FILTER_WAITING_DOT` are `NEEDS`. `OK` and `STATUS_DOT_OK` are `TEXT`. `DIFF_ADD` is `TEXT`. `DIFF_DEL` is `TEXT_MUTED`. `LAUNCHER_BADGE` is `TEXT`. `SEGMENT_ACTIVE` is `SURFACE_2`.

## Radii

| Token | Px | Use |
|---|---|---|
| `RADIUS_CARD` (`RADIUS_POPUP`) | 14 | Home cards, popups |
| `RADIUS_INPUT` (`RADIUS_CTRL`) | 12 | inputs and egui widgets |
| `RADIUS_PILL` (`RADIUS_KBD`) | 127 | chips, launcher pills, short buttons |
| `RADIUS_ROW` | 6 | list rows, menu rows |

Tab bodies stay full-width and square.

## Pills (footer, search, new session)

Short controls use `RADIUS_PILL` where they read as capsules.

| Kind | Fill | Stroke | Selected / active |
|---|---|---|---|
| Outline chip (footer cwd/branch) | transparent or black | 1 px `CHIP_BORDER` | `SURFACE_2` on hover |
| Tab track segment | `#111111` (`SURFACE_1`) | inside track | active tab `#EDEDED` fill, black title text |
| Launcher / sidebar **+** | `BG` | 1 px `BORDER` | hover `SURFACE_2` |
| Settings / stats range | outline like chips | same | selected segment `SURFACE_2` or invert where noted |

Filter pills in the sidebar use the segmented pattern above (not separate outline chips).

Title tabs are width-to-title pills (`TAB_PILL_MIN` **96** … `TAB_PILL_MAX` 220, **31 px** tall) in one centered `#111` track sized to the tab cluster; tabs whose title differs from their project folder show a subtle **9 px** project subtitle underneath, with a faint **1 px** vertical hairline between different projects (hidden beside the active pill); truncated titles ellipsis, then marquee on hover; **+** inside the track. Tab focus ring uses `paint_focus_if_tab_nav` (keyboard Tab only — pointer clicks do not show the ring). Selected pill: black title text; monochrome tab logos tint `#262626` on the light pill.

## Title-bar anatomy

Left cluster: dot-matrix **ANKAR**, then (only while the sidebar column is hidden) the same round panel toggle as the sidebar hide control — black circle, 1 px `BORDER`, muted panel icon, hover `SURFACE_2`, Show-sidebar tooltip.

Centre: cluster-sized `#111` tab track and pills (see **Pills**). Right: changes chip when open, optional update pill, then caption buttons and vector tool icons (**Title-bar tool icons**).

## Sidebar column anatomy

The column is flush to the window (`#000` / `SIDEBAR_BG`), width **220–420** px (persisted). **1 px** `BORDER` on the right edge against the pane only.

- **Title:** dot-matrix **SESSIONS** or **FILES** (UI language, uppercased); switching plays a **550 ms** dot-matrix morph (**Reduced** UI animations snaps instantly); repaints only while animating.
- **Switch:** segmented Sessions / Files (see above) and a black circle hide control.
- **New session:** full-width outline pill; folder segment opens the directory picker.
- **Search:** underline field; filter segmented row (All / Waiting / Working / Idle).
- **List:** dim uppercase UI **project** headers; pinned sessions stay inside their project (top of group, `NEEDS` left accent bar and `NEEDS` pin glyph).
- **Bottom:** wrapping launcher pills; **Archived** drawer.

## Sidebar row anatomy

Session rows are **40 px** tall (`ROW_H`). Logo **~20 px**; subtitle `2m · working`; hover pin/archive; status glyph (working dots, waiting **NEEDS** dot, idle faint dot). **Hover / selected:** inset background; selected `ROW_SELECTED`, hover `ROW_HOVER` (both use `SURFACE_2` tints).

## Title-bar tool icons

Vector strokes: settings gear, agent usage chart, inbox bell. **1.5 px** stroke, **16 px** box, default `TEXT_MUTED`, hover `TEXT`. Inbox red dot when notifications exist.

## Dot-matrix glyph rules

`src/dotmatrix.rs`: **5×7** cells as filled circles. Chrome labels (**ANKAR**, **SESSIONS**, Home clock, stats KPIs). Not for filter words, project headers, launcher names, or tool icons.

## Status words

Shell footer: uppercase dot-matrix **IDLE**, **WAITING**, **WORKING**, or **EXITED**. **Waiting** uses `NEEDS`; others `TEXT`.
