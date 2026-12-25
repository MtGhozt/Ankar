# Lessons

Workflow mistakes that cost time, as rules. Product bugs live in `ERRORS.md`.

## Files from PowerShell broke the build

`Set-Content`, `Out-File` and `>` write UTF-16 or a BOM. Use the editor tools: UTF-8 without BOM,
LF. Check `git ls-files --eol` if a file shows as `crlf`.

## Visual fixes claimed but never seen

Several prompts shipped green tests while the real window still overflowed, used wrong fills, or
had a dead menu. A UI step is done only after `ankar.exe --screenshot` (`docs/harness/screenshots.md`)
or a manual run shows the symptom gone, compared to the mockup element by element (fills, rules,
icons, glyphs). Otherwise report "not verified by eye". Headless guards catch regressions only.

## Approved UI moved

Only change the UI a task lists. Layout tests in `app`, `sidebar` and `layout_guard` lock it.

## Layout guards must measure the panel, in every language

Clip rects are bigger than the visible card, and an English-only guard missed Spanish clipping.
After chrome changes, extend `src/layout_guard.rs`: compare to the panel rect, run En and Es.

## Build artefacts are not in `target\`

The sandbox sets `CARGO_TARGET_DIR`. Look for `ankar.exe` and `conpty.dll` under
`$env:CARGO_TARGET_DIR\release\`, or you test an old build.

## The gate was green only in release

`cargo test` runs in debug where egui asserts fire. Headless tests clear `textures_delta`.

## Token budget burned by long chats and unpinned subagents

Follow AGENTS.md Budget mode. Subagents only `ankar-step` / `ankar-hard`; they never run
`cargo fmt` on the repo. Stage only the files the step edited (`git add -A` grabs untracked
`docs/prompts` and WIP from parallel chats).

## Release CI

`windows-latest` has no NSIS (install it as `release.yml` does), and makensis does not create
`OutFile`'s folder (keep the `New-Item dist` step).

## PowerShell `[void]` ate the measurement

`[void](f ...)` drops the whole success stream. Print results with `Write-Host`.

## A fix is verified in the running app, not in a helper test

Prompt 52 chased a helper-test story while the real cause was a popup sizing pass. Reproduce the
reported symptom in the app before and after the fix.

## win32-input-mode is on in plain shells

ConPTY itself sends DECSET 9001 at startup, so a plain PowerShell tab uses win32 key records, not
only TUIs. An unmapped key (bare Ctrl/Alt) must never be written: VK=0 reads as a NUL keypress.

## First-run RAM reads include NVIDIA's shader compiler

On a newly built exe or fresh sandbox `%LOCALAPPDATA%`, the first OpenGL launch compiles shaders
in `nvgpucomp64.dll` and retains ~50 MB of driver heap for that process lifetime. Warm the cache
with one throwaway launch in the same session before reading steady-state RAM.
