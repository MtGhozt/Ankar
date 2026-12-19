# Roadmap

Open work, most important first. Remove items when done (shipped history is in `CHANGELOG.md`,
behaviour in `FEATURES.md`).

## Verify by eye (written, never seen running)

- Explorer folder context **Open in Ankar** after install with that component enabled.
- Silent uninstall: `Ankar-Setup-<version>.exe /S`, then uninstall from Settings — install tree
  removed; `%APPDATA%\ankar` kept.
- 0.1.3 QoL: font zoom toast, window restore on a second monitor.
- Spanish Settings rows after the clipping fix (prompt 62).

## Next

- Viewer pane as a real layout leaf (splits the focused pane, not the whole tab); persist its ratio.
- `dir_picker::list` still reads the directory on the UI thread (open and each navigation).
- Signed installer (Authenticode / SignPath) so SmartScreen stops warning.

## Ideas (not scheduled)

- Warp-style command blocks (the input history).

## Leftovers

- Window pops were not reproduced. Minimized or tiny frames never resize the terminals; a DPI
  change applies the new grid at once. If pops remain, the log says when.
- Discard all keeps untracked files (`git reset --hard`); revert deletes one untracked file.
- Inbox lists agent-done and non-zero exits only; agents have no "needs input" report.
- Sidebar has no Idle filter pill: the filter bar keeps a fixed natural width.
- Status: a TUI that keeps printing while idle stays Working until `waiting_timeout_secs`.
- RAM: 10-tab idle exceeds the 3-tab goal (141.2 MB private); 3-tab idle is 91.1 MB
  (`docs/ram.md`). The glow/GL window step (~64 MB on the test GPU) has no further cut.
- Spec says palette on Ctrl+K; the binding is Ctrl+Shift+K (Ctrl+K belongs to shells).
- Group keys are case-sensitive; collapsed groups saved in lowercase need re-collapsing.
- Stats AGENTS subline shows "N agents" — no real concurrency metric yet.
- Ankar / cursor-agent have no token metadata; filtering by them leaves token charts at zero.
