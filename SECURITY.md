# Security

## Supported versions

| Version | Supported |
|---|---|
| 0.4.1 | yes |
| earlier | no |

Security fixes go into the latest release. Older installers are not patched in place.

## Reporting a vulnerability

Use a [GitHub private security advisory](https://github.com/MtGhozt/Ankar/security/advisories/new) on `MtGhozt/Ankar`. Do not open a public issue for a vulnerability that is not fixed yet.

## Threat model

Ankar is a local Windows terminal. It has no accounts and sends no telemetry.

The only network use is an optional check for a newer release on GitHub (`check_updates` in Settings, default on). Turning it off avoids outbound traffic except when you run **Check for updates now** or **Update & Restart**.

Usage stats read local agent metadata only (OpenCode, Antigravity, Copilot CLI, Claude Code, Junie, Cursor, and Ankar's own launcher timings). They are read-only. They never open credential files (`auth.json`, `cli-config.json`), OpenCode's `log/` or `snapshot/`, or Cursor's `store.db`, and never read prompt or message text.

Paste, OSC 52, OSC 8 hyperlinks, and Ctrl+Click are filtered. OSC 52 cannot read the clipboard, and writes are capped. Pasted text drops escape and other control characters. OSC 8 hyperlinks and Ctrl+Click open only `http`/`https` links and existing local files. The multiline-paste confirmation is opt-in (`confirm_multiline_paste`, off by default); sanitizing and bracketed paste work the same either way. Opt-in OSC 133 shell integration (`shell_integration`, default on) injects only a runtime interactive PowerShell prompt hook without touching `$PROFILE` or agent launchers.

Paths, folder names, and launcher commands are separate process arguments, or quoted for that shell, so a name containing `&`, `|`, or similar cannot start a second command. The Home prompt types the line you entered into your shell; it is not wrapped in `cmd /c`.

Installers published with a release are checked by SHA-256 (`dist/SHA256SUMS.txt`).
