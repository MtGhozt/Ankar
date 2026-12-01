//! Ankar-wide keyboard chords: match, consume, and list for the settings UI.

use egui::{Key, Modifiers};

/// True when this key event is an app chord that must not reach the PTY.
pub fn is_app_chord(modifiers: Modifiers, key: Key, pressed: bool, ankar_celldump: bool) -> bool {
    if !pressed {
        return false;
    }
    let cmd = Modifiers::COMMAND;
    let cs = Modifiers::COMMAND | Modifiers::SHIFT;
    let alt = Modifiers::ALT;
    if modifiers.matches_logically(cmd) {
        match key {
            Key::Tab | Key::Num0 | Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4
            | Key::Num5 | Key::Num6 | Key::Num7 | Key::Num8 | Key::Num9 | Key::Comma
            | Key::K | Key::Equals | Key::Plus | Key::Minus => return true,
            _ => {}
        }
    }
    if modifiers.matches_logically(cs) {
        match key {
            Key::I | Key::T | Key::W | Key::K | Key::B | Key::F | Key::O | Key::L | Key::P
            | Key::N | Key::S | Key::D | Key::E | Key::Z | Key::Tab => return true,
            Key::G if ankar_celldump => return true,
            _ => {}
        }
    }
    if modifiers.matches_logically(alt) {
        matches!(
            key,
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
        )
    } else {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutEntry {
    pub group: &'static str,
    pub label: &'static str,
    pub chord: &'static str,
}

/// Rows for the Shortcuts tab (only bindings that exist in `src/app.rs`).
pub fn reference_shortcuts() -> &'static [ShortcutEntry] {
    const ROWS: &[ShortcutEntry] = &[
        ShortcutEntry { group: "Tabs & splits", label: "New session", chord: "Ctrl+Shift+T" },
        ShortcutEntry { group: "Tabs & splits", label: "Close tab", chord: "Ctrl+Shift+W" },
        ShortcutEntry { group: "Tabs & splits", label: "Split vertical", chord: "Ctrl+Shift+D" },
        ShortcutEntry { group: "Tabs & splits", label: "Split horizontal", chord: "Ctrl+Shift+E" },
        ShortcutEntry { group: "Tabs & splits", label: "Toggle pane zoom", chord: "Ctrl+Shift+Z" },
        ShortcutEntry { group: "Tabs & splits", label: "Rename tab", chord: "Double-click tab title" },
        ShortcutEntry { group: "Tabs & splits", label: "Reorder tabs", chord: "Drag tab" },
        ShortcutEntry { group: "Tabs & splits", label: "Next tab", chord: "Ctrl+Tab" },
        ShortcutEntry { group: "Tabs & splits", label: "Previous tab", chord: "Ctrl+Shift+Tab" },
        ShortcutEntry { group: "Tabs & splits", label: "Jump to tab 1–9", chord: "Ctrl+1 … Ctrl+9" },
        ShortcutEntry { group: "Navigation & search", label: "Command palette", chord: "Ctrl+K" },
        ShortcutEntry { group: "Navigation & search", label: "Command palette", chord: "Ctrl+Shift+K" },
        ShortcutEntry { group: "Navigation & search", label: "Scrollback search", chord: "Ctrl+Shift+F" },
        ShortcutEntry { group: "Navigation & search", label: "Files sidebar", chord: "Ctrl+Shift+O" },
        ShortcutEntry { group: "Navigation & search", label: "Open link or file:line", chord: "Ctrl+Click" },
        ShortcutEntry { group: "Navigation & search", label: "Toggle sidebar", chord: "Ctrl+Shift+B" },
        ShortcutEntry { group: "Navigation & search", label: "Focus session search", chord: "Ctrl+Shift+L" },
        ShortcutEntry { group: "Navigation & search", label: "Next pane", chord: "Alt+→ / Alt+↓" },
        ShortcutEntry { group: "Navigation & search", label: "Previous pane", chord: "Alt+← / Alt+↑" },
        ShortcutEntry { group: "Views", label: "Agent usage stats", chord: "Ctrl+Shift+I" },
        ShortcutEntry { group: "Views", label: "Settings", chord: "Ctrl+," },
        ShortcutEntry { group: "Other", label: "Pin active session", chord: "Ctrl+Shift+P" },
        ShortcutEntry { group: "Other", label: "New tab menu", chord: "Ctrl+Shift+N" },
        ShortcutEntry { group: "Other", label: "Save workspace", chord: "Ctrl+Shift+S" },
        ShortcutEntry { group: "Other", label: "Zoom in", chord: "Ctrl+=" },
        ShortcutEntry { group: "Other", label: "Zoom out", chord: "Ctrl+-" },
        ShortcutEntry { group: "Other", label: "Reset zoom", chord: "Ctrl+0" },
    ];
    ROWS
}

/// Like [`egui::InputState::consume_key`], but also matches by physical key.
pub fn consume_chord(i: &mut egui::InputState, mods: Modifiers, key: Key) -> bool {
    if i.consume_key(mods, key) {
        return true;
    }
    let mut hit = false;
    i.events.retain(|e| {
        let is_match = matches!(e, egui::Event::Key { physical_key: Some(k), pressed: true, modifiers, .. }
            if *k == key && modifiers.matches_logically(mods));
        hit |= is_match;
        !is_match
    });
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Context;

    fn chord_hit(modifiers: Modifiers, key: Key) -> bool {
        let ev = egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        };
        let dump = std::env::var("ANKAR_CELLDUMP").ok().as_deref() == Some("1");
        if !is_app_chord(modifiers, key, true, dump) {
            return false;
        }
        let ctx = Context::default();
        let raw = egui::RawInput {
            events: vec![ev],
            ..Default::default()
        };
        let mut left = 1usize;
        ctx.begin_pass(raw);
        ctx.input_mut(|i| {
            let _ = consume_chord(i, modifiers, key);
            left = i.events.len();
        });
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
        left == 0
    }

    #[test]
    fn ctrl_shift_k_is_app_chord_and_consumable() {
        let cs = Modifiers {
            ctrl: true,
            shift: true,
            command: true,
            ..Default::default()
        };
        assert!(chord_hit(cs, Key::K));
    }

    #[test]
    fn ctrl_k_is_app_chord_and_consumable() {
        let cmd = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        assert!(!cmd.shift);
        assert!(chord_hit(cmd, Key::K));
    }

    #[test]
    fn ctrl_comma_is_app_chord_and_consumable() {
        let cmd = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        assert!(chord_hit(cmd, Key::Comma));
    }

    #[test]
    fn plain_k_is_not_app_chord() {
        assert!(!is_app_chord(Modifiers::NONE, Key::K, true, false));
    }
}