# Lessons

How agents should work on this repo. One entry per workflow mistake that cost time. Newest last.
Product bugs live in `ERRORS.md`.

Format per entry: date, title, what happened, rule to follow now (1–3 lines).

## 2026-11-25 — PowerShell wrote UTF-16 files

Files written from the shell broke the build or showed garbage accents because `Set-Content`, `Out-File`, and `>` on Windows PowerShell write UTF-16 or add a BOM.

Write and edit files with the editor tools only. AGENTS.md: UTF-8 without BOM, LF.

## 2026-11-25 — Warp is AGPL

Warp's source is AGPL; Ankar is MIT. Pasting Warp code for a matching look is not allowed.

Copy the idea (layout, behaviour) and write our own code. AGENTS.md hard rule.

## 2026-11-25 — Heavy work on the UI thread

Opening files or big folders stuttered because reads and highlighting ran inside the frame.

Keep file load, syntect, git, and dialogs off the UI thread. Review any `fs::` or `Command` reachable from `ui()`.

## 2026-11-25 — Visual fixes claimed but never seen

Prompt 14 reported Junie dark and Copilot fixed; in the real app neither was true. (Ctrl+Shift+T was fine; Matias used Ctrl+Alt+T.)

Never claim something visual works unless you saw it. List what was not verified by eye in the report.

## 2026-11-25 — Approved UI moved

09b9bb1 and prompt 14 rearranged the tab bar and sidebar after Matias had approved full-width tabs with Sessions/Files top-left.

Only change the UI a task lists. Layout tests in `app` and `sidebar` guard the approved chrome.

## 2026-11-25 — build.rs copied into the wrong folder

The ConPTY copy step succeeded but nothing appeared beside `ankar.exe` because the sandbox redirects `CARGO_TARGET_DIR` and Cargo nests build-script `OUT_DIR` paths.

After copy steps, look under `$env:CARGO_TARGET_DIR`, not `target\`, for `ankar.exe` and `conpty.dll`.

## 2026-11-25 — Logging must write a file

Release builds have no console, so env_logger on stderr alone left "no log file" when debugging.

Logs always go to `%APPDATA%\ankar\ankar-log.txt` (debug builds may use Ankar-dev; see ERRORS.md). Use that path in bug reports.

## 2026-11-25 — The gate was green only in release

`cargo test` panicked on "Dropped TexturesDelta" in headless app tests; release-only checks hid it.

The gate runs `cargo test` in debug. Headless tests must clear `textures_delta` before dropping output (TESTING.md).

## 2026-11-25 — One long chat ate the token budget

Prompt 16 burned a large share of monthly Cursor usage: many steps in one chat, full cargo output pasted, wide file reads, extra passes nobody asked for.

Follow AGENTS.md Token budget: coordinator + `ankar-step` / `ankar-hard`, quiet gate, narrow reads, ≤10-line step reports.

## 2026-11-25 — Unpinned subagent used the wrong model

Prompt 19's inherit subagent ran on Grok 4.7 High Fast because the type was not pinned.

Coordinator must pin `ankar-step` or `ankar-hard`. No unpinned subagents and no High/Fast variants.

## 2026-11-25 — Stale `target\release\ankar.exe` after the gate

Manual runs of `target\release\ankar.exe` looked like an old build because the sandbox puts artifacts under a temp `cargo-target` tree.

After the gate, run `$env:CARGO_TARGET_DIR\release\ankar.exe` when verifying the binary.

## 2026-11-25 — Subagents ran `cargo fmt` on the whole repo

A docs-only step reformatted unrelated Rust files.

Subagents do not run `cargo fmt` on the repo. Touch only files listed in the step.

## 2026-11-25 — `git add -A` staged untracked harness trees

`git add -A` would have committed untracked `docs/prompts`, `docs/design`, or examples.

`git add` only the files edited in the step.

## 2026-11-30 — NSIS missing on `windows-latest`

The release workflow could not build the installer because Windows Server 2025 images do not ship NSIS.

Do not assume preinstalled NSIS on CI; match `.github/workflows/release.yml` (Chocolatey install) or pin `windows-2022`.

## 2026-12-06 — PowerShell `[void]` ate the measurement

A RAM script printed its table with `Write-Output` from a function, then called that function as `[void](Measure-Idle ...)`. `[void]` drops the whole success stream, so the numbers never showed and the scenarios had to be measured again.

Print results with `Write-Host`, or let the function's output reach the caller. Do not wrap the call in `[void]` if that output is the result.

## 2026-12-06 — Release workflow could not write the installer

The v0.1.2 CI run failed with makensis "Can't open output file" because `dist` is gitignored and makensis does not create OutFile's directory (fixed in `aeef86c`).

Keep the `New-Item dist` step before makensis in `release.yml`. Never point `OutFile` at a directory the workflow does not create.

## 2026-12-09 — Tests passed but UI overflowed; added headless layout guard

Prompt 47 shipped sidebar and title-bar polish; `cargo test` was green but filter pills, icons, and settings header still drew past panel clips in the real window.

After chrome layout changes, add or extend `src/layout_guard.rs` (shapes inside clip rects, galley non-overlap, 16 px title-bar icon boxes) and run it in the gate.

## 2026-12-09 — Clip-rect layout checks hid overflow; measure against the panel rect

Prompt 48 flush sidebar chrome drew past the card while `layout_guard` stayed green.

The sidebar column clip is not the same as the flush panel rect; comparing widgets to `clip_rect` misses overflow in the gutter.

Measure sidebar shapes, widgets, and galleys against the panel rect (widths **220 / 280 / 340** in `sidebar_content_stays_inside_the_panel`).

## 2026-12-09 — Matched structure, missed details

Prompt 49 got the sidebar layout and title bar in place but shipped wrong fills, leftover divider lines, and icon mismatches until compared to the mockup pixel-by-pixel.

Before calling a UI step done, compare against the approved mockup image element by element: background colour, rules/lines, icons, and glyphs — not just control placement.

## 2026-12-09 — Parallel chats left dirty WIP on the tree

Prompt 44's cursor-blink step landed while another chat still had untracked `settings_controls.rs` and in-progress settings/home edits; commits could have picked up the wrong paths.

Finish or stash unrelated WIP before a multi-step prompt; `git status` and stage only files the step names. Do not rely on untracked modules until that step adds them.

## 2026-12-09 — Gray means selected: controls at rest are black with an outline

Prompt 50 chrome reused `#111` fills on panels and cards at rest; the mockup rule is black + 1 px `#262626` with `#181818` only for hover or selection.

At rest: `BG` fill and `BORDER` stroke. Use `SURFACE_2` only while hovered or selected (segment thumb, menu row, card hover). See `docs/harness/DESIGN.md` identity section.

## 2026-12-10 — Look at the pixels

Prompt 51 settings matched structure in code and tests but missed mockup details until release `--screenshot` PNGs were compared to `docs/harness/shots/06-settings.png` and `07-settings-keyboard.png`.

Every UI step ends with a screenshot compared to the mockup (`docs/harness/screenshots.md`), element by element — not only headless layout guards.

## 2026-12-10 — APPDATA does not isolate Ankar config

A RAM run set `APPDATA` to a temp folder and still opened the real `sessions.json` (known-folder roaming ignores that variable), then autosave wrote an extra tab into it.

Set `ANKAR_CONFIG_DIR` to a temp `ankar` directory. Do not point a measurement at `%APPDATA%\ankar`.

## 2026-12-10 — A fix is verified in the running app, not in a helper test

Prompt 52 step 1 chased a Prompt 50 helper-test narrative for the missing session menu. In the real window the popup id was open; the bug was egui's sizing pass growing `Popup` to the window width so clicks missed the rows (`Popup::width(180)`).

Ship UI fixes only after `--screenshot` or a manual run shows the reported symptom gone. Headless widget tests guard regressions; they do not replace verifying the running app.
