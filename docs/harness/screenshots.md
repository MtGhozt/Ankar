# Screenshots

Dev-only capture so a later step can compare the window to a mockup. Not listed in `--help`. A normal launch never takes this path and does not save config or sessions on the way out.

```text
ankar.exe --screenshot <out.png> --page <home|settings/<section>> [--size 1280x720] [--sidebar on|off]
```

- `--page home` shows Home.
- `--page terminal` shows a terminal tab (sessions are not restored).
- `--page settings/<section>` opens that Settings category: appearance, terminal, sessions, notifications, keyboard, files, updates. `shortcuts` opens Keyboard. Any other leaf opens Appearance.
- Default size is 1280x720 logical pixels. Default sidebar is on. A settings page hides the sessions sidebar and fills the area under the tab bar.
- The window paints two frames, then egui `request_screenshot` writes a PNG (the `image` crate already in the build) and the process exits.

Example:

```text
target\release\ankar.exe --screenshot docs\harness\shots\home.png --page home --size 1280x720
```

Pixels are not a mockup match. The file only has to be a real Ankar window.
