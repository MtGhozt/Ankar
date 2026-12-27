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

- Persist the viewer split ratio across restarts; viewer host and scrollback remain runtime-only.
- Signed installer (Authenticode / SignPath) so SmartScreen stops warning.

## Ideas (not scheduled)

- Warp-style command blocks (the input history).

## Leftovers

- Window pops were not reproduced. Minimized or tiny frames never resize the terminals; a DPI
  change applies the new grid at once. If pops remain, the log says when.
- Discard all keeps untracked files (`git reset --hard`); revert deletes one untracked file.
- Status: a TUI that keeps printing while idle stays Working until `waiting_timeout_secs`.
- RAM: 10-tab idle exceeds the 3-tab goal (141.2 MB private); v0.4.0 warm 3-tab idle is **75.7 MB**
  Private (`docs/ram.md`). The glow/GL window step (~64 MB on the test GPU) has no further cut.
- Stats AGENTS subline shows "N agents" — no real concurrency metric yet.
- Agents without local token metadata (cursor-agent, Ankar-only tabs) show "Tokens not available" when filtered and a muted exclusion note in totals and MODELS.
