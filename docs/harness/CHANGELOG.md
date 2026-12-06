# Changelog (harness)

Digest for agents. User-facing history: `CHANGELOG.md` at the repo root.

## [Unreleased]

### Prompt 42

- **RAM / binary** (`docs/ram.md`): release Private MB Home 80.5, 1 tab 83.6, 3 tabs 96.3, 10 tabs
  141.2; idle CPU ~0.8% of one core; `ankar.exe` 12.1 MiB (0.1.2 / build r15).
- **Viewer memory**: syntect syntax set and theme dropped on the highlight thread after colouring
  (~4.5 MB less on a large viewer file; Home / 1 / 3 tab idle essentially flat).
- **Architecture**: `docs/harness/REVIEW.md`; tab strip, caption buttons, chromeless edge resize moved
  to `src/tab_bar.rs` (`app.rs` 2908→2034 lines); stale `allow(dead_code)` on `ShellProfile.kind` removed.
- **Terminal links** (`terminal/links.rs`): quoted paths with spaces; bare relative files with optional
  `:line[:col]`; URL trailing `) ] ; , .` trim with balanced parens/brackets; http(s) + existing local
  allowlist unchanged; unit tests.