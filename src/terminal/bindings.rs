use alacritty_terminal::term::TermMode;
use egui::{Key, Modifiers};

#[derive(Clone, Debug)]
pub enum KeyAction {
    Bytes(Vec<u8>),
    Copy,
    Paste,
    None,
}

/// Encode a Win32 console key event using the Windows virtual-key and set-1 scan codes.
pub fn win32_input_bytes(
    key: Key,
    physical_key: Option<Key>,
    unicode: Option<char>,
    pressed: bool,
    modifiers: Modifiers,
) -> Vec<u8> {
    let key = physical_key.unwrap_or(key);
    let (vk, scan, enhanced) = match key {
        Key::A => (0x41, 0x1e, false),
        Key::B => (0x42, 0x30, false),
        Key::C => (0x43, 0x2e, false),
        Key::D => (0x44, 0x20, false),
        Key::E => (0x45, 0x12, false),
        Key::F => (0x46, 0x21, false),
        Key::G => (0x47, 0x22, false),
        Key::H => (0x48, 0x23, false),
        Key::I => (0x49, 0x17, false),
        Key::J => (0x4a, 0x24, false),
        Key::K => (0x4b, 0x25, false),
        Key::L => (0x4c, 0x26, false),
        Key::M => (0x4d, 0x32, false),
        Key::N => (0x4e, 0x31, false),
        Key::O => (0x4f, 0x18, false),
        Key::P => (0x50, 0x19, false),
        Key::Q => (0x51, 0x10, false),
        Key::R => (0x52, 0x13, false),
        Key::S => (0x53, 0x1f, false),
        Key::T => (0x54, 0x14, false),
        Key::U => (0x55, 0x16, false),
        Key::V => (0x56, 0x2f, false),
        Key::W => (0x57, 0x11, false),
        Key::X => (0x58, 0x2d, false),
        Key::Y => (0x59, 0x15, false),
        Key::Z => (0x5a, 0x2c, false),
        Key::Num0 => (0x30, 0x0b, false),
        Key::Num1 => (0x31, 0x02, false),
        Key::Num2 => (0x32, 0x03, false),
        Key::Num3 => (0x33, 0x04, false),
        Key::Num4 => (0x34, 0x05, false),
        Key::Num5 => (0x35, 0x06, false),
        Key::Num6 => (0x36, 0x07, false),
        Key::Num7 => (0x37, 0x08, false),
        Key::Num8 => (0x38, 0x09, false),
        Key::Num9 => (0x39, 0x0a, false),
        Key::Colon | Key::Semicolon => (0xba, 0x27, false),
        Key::Comma => (0xbc, 0x33, false),
        Key::Backslash | Key::Pipe => (0xdc, 0x2b, false),
        Key::Slash | Key::Questionmark => (0xbf, 0x35, false),
        Key::OpenBracket | Key::OpenCurlyBracket => (0xdb, 0x1a, false),
        Key::CloseBracket | Key::CloseCurlyBracket => (0xdd, 0x1b, false),
        Key::Backtick => (0xc0, 0x29, false),
        Key::Minus => (0xbd, 0x0c, false),
        Key::Period => (0xbe, 0x34, false),
        Key::Plus | Key::Equals => (0xbb, 0x0d, false),
        Key::Quote => (0xde, 0x28, false),
        Key::Exclamationmark => (0x31, 0x02, false),
        Key::Backspace => (0x08, 0x0e, false),
        Key::Tab => (0x09, 0x0f, false),
        Key::Enter => (0x0d, 0x1c, false),
        Key::Escape => (0x1b, 0x01, false),
        Key::Space => (0x20, 0x39, false),
        Key::F1 => (0x70, 0x3b, false),
        Key::F2 => (0x71, 0x3c, false),
        Key::F3 => (0x72, 0x3d, false),
        Key::F4 => (0x73, 0x3e, false),
        Key::F5 => (0x74, 0x3f, false),
        Key::F6 => (0x75, 0x40, false),
        Key::F7 => (0x76, 0x41, false),
        Key::F8 => (0x77, 0x42, false),
        Key::F9 => (0x78, 0x43, false),
        Key::F10 => (0x79, 0x44, false),
        Key::F11 => (0x7a, 0x57, false),
        Key::F12 => (0x7b, 0x58, false),
        Key::ArrowLeft => (0x25, 0x4b, true),
        Key::ArrowUp => (0x26, 0x48, true),
        Key::ArrowRight => (0x27, 0x4d, true),
        Key::ArrowDown => (0x28, 0x50, true),
        Key::Home => (0x24, 0x47, true),
        Key::End => (0x23, 0x4f, true),
        Key::Insert => (0x2d, 0x52, true),
        Key::Delete => (0x2e, 0x53, true),
        Key::PageUp => (0x21, 0x49, true),
        Key::PageDown => (0x22, 0x51, true),
        _ => (0, 0, false),
    };
    let unicode = if pressed {
        unicode
            .or(match key {
                Key::Backspace => Some('\x08'),
                Key::Tab => Some('\t'),
                Key::Enter => Some('\r'),
                Key::Escape => Some('\x1b'),
                Key::Space if !modifiers.ctrl && !modifiers.alt => Some(' '),
                _ => None,
            })
            .or_else(|| {
                if modifiers.ctrl && !modifiers.alt && !modifiers.shift {
                    if key == Key::Space {
                        Some('\0')
                    } else {
                        ctrl_char(key).map(char::from)
                    }
                } else {
                    None
                }
            })
    } else {
        None
    };
    // ConPTY reads a VK=0 record as a NUL keypress (PSReadLine draws `^@`).
    if vk == 0 {
        return unicode.map_or_else(Vec::new, |ch| win32_text_bytes(ch, modifiers));
    }
    let mut control_state = 0;
    if modifiers.alt {
        control_state |= 0x0002;
    }
    if modifiers.ctrl {
        control_state |= 0x0008;
    }
    if modifiers.shift {
        control_state |= 0x0010;
    }
    if enhanced {
        control_state |= 0x0100;
    }
    unicode
        .map(|ch| ch.encode_utf16(&mut [0; 2]).to_vec())
        .unwrap_or_else(|| vec![0])
        .into_iter()
        .flat_map(|unicode| win32_sequence(vk, scan, unicode, pressed, control_state))
        .collect()
}

pub fn win32_text_bytes(unicode: char, modifiers: Modifiers) -> Vec<u8> {
    let mut control_state = 0;
    if modifiers.alt {
        control_state |= 0x0002;
    }
    if modifiers.ctrl {
        control_state |= 0x0008;
    }
    if modifiers.shift {
        control_state |= 0x0010;
    }
    unicode
        .encode_utf16(&mut [0; 2])
        .iter()
        .flat_map(|unit| win32_sequence(0, 0, *unit, true, control_state))
        .collect()
}

pub fn is_modifier_key(key: Key) -> bool {
    matches!(
        key,
        Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::AltLeft
            | Key::AltRight
            | Key::SuperLeft
            | Key::SuperRight
    )
}

/// Tracks win32 key presses sent to one pane; a release is sent only after its own press.
pub fn admit_win32_key(
    pressed_keys: &mut std::collections::HashSet<Key>,
    key: Key,
    pressed: bool,
    bytes: &[u8],
) -> bool {
    if pressed {
        if bytes.is_empty() {
            return false;
        }
        pressed_keys.insert(key);
        true
    } else {
        pressed_keys.remove(&key) && !bytes.is_empty()
    }
}

fn win32_sequence(
    vk: u32,
    scan: u32,
    unicode: u16,
    pressed: bool,
    control_state: u32,
) -> Vec<u8> {
    format!(
        "\x1b[{vk};{scan};{unicode};{};{control_state};1_",
        u8::from(pressed)
    )
    .into_bytes()
}

/// Map egui key events to PTY bytes (Alacritty-compatible sequences).
pub fn map_key(key: Key, modifiers: Modifiers, mode: TermMode, pressed: bool) -> KeyAction {
    if !pressed {
        return KeyAction::None;
    }
    if key == Key::Tab && modifiers.alt {
        return KeyAction::None;
    }

    // Copy / Paste (Windows: Ctrl+Shift+C/V)
    if modifiers.command && modifiers.shift && key == Key::C {
        return KeyAction::Copy;
    }
    if modifiers.command && modifiers.shift && key == Key::V {
        return KeyAction::Paste;
    }

    if modifiers.ctrl && !modifiers.alt && !modifiers.shift {
        if key == Key::Space {
            return KeyAction::Bytes(vec![0x00]);
        }
        if let Some(b) = ctrl_char(key) {
            return KeyAction::Bytes(vec![b]);
        }
    }

    let app = mode.contains(TermMode::APP_CURSOR);

    let esc = |s: &str| KeyAction::Bytes(s.as_bytes().to_vec());
    let ch = |c: char| KeyAction::Bytes(c.to_string().into_bytes());

    match (key, modifiers.shift, modifiers.alt, modifiers.ctrl) {
        (Key::Enter, _, _, _) => ch('\r'),
        (Key::Backspace, _, false, _) => ch('\x7f'),
        (Key::Backspace, _, true, _) => esc("\x1b\x7f"),
        (Key::Tab, false, _, _) => ch('\t'),
        (Key::Tab, true, _, _) => esc("\x1b[Z"),
        (Key::Escape, _, _, _) => ch('\x1b'),
        (Key::Insert, _, _, _) => esc("\x1b[2~"),
        (Key::Delete, _, _, false) => esc("\x1b[3~"),
        (Key::Delete, _, _, true) => esc("\x1b[3;5~"),
        (Key::PageUp, _, _, _) => esc("\x1b[5~"),
        (Key::PageDown, _, _, _) => esc("\x1b[6~"),
        (Key::Home, _, _, false) if app => esc("\x1bOH"),
        (Key::Home, _, _, false) => esc("\x1b[H"),
        (Key::End, _, _, false) if app => esc("\x1bOF"),
        (Key::End, _, _, false) => esc("\x1b[F"),
        (Key::ArrowUp, false, false, false) if app => esc("\x1bOA"),
        (Key::ArrowUp, false, false, false) => esc("\x1b[A"),
        (Key::ArrowDown, false, false, false) if app => esc("\x1bOB"),
        (Key::ArrowDown, false, false, false) => esc("\x1b[B"),
        (Key::ArrowRight, false, false, false) if app => esc("\x1bOC"),
        (Key::ArrowRight, false, false, false) => esc("\x1b[C"),
        (Key::ArrowLeft, false, false, false) if app => esc("\x1bOD"),
        (Key::ArrowLeft, false, false, false) => esc("\x1b[D"),
        (Key::ArrowUp, s, a, c) => arrow("A", s, a, c),
        (Key::ArrowDown, s, a, c) => arrow("B", s, a, c),
        (Key::ArrowRight, s, a, c) => arrow("C", s, a, c),
        (Key::ArrowLeft, s, a, c) => arrow("D", s, a, c),
        (Key::F1, _, _, _) => esc("\x1bOP"),
        (Key::F2, _, _, _) => esc("\x1bOQ"),
        (Key::F3, _, _, _) => esc("\x1bOR"),
        (Key::F4, _, _, _) => esc("\x1bOS"),
        (Key::F5, _, _, _) => esc("\x1b[15~"),
        (Key::F6, _, _, _) => esc("\x1b[17~"),
        (Key::F7, _, _, _) => esc("\x1b[18~"),
        (Key::F8, _, _, _) => esc("\x1b[19~"),
        (Key::F9, _, _, _) => esc("\x1b[20~"),
        (Key::F10, _, _, _) => esc("\x1b[21~"),
        (Key::F11, _, _, _) => esc("\x1b[23~"),
        (Key::F12, _, _, _) => esc("\x1b[24~"),
        _ => KeyAction::None,
    }
}

/// Bytes for a Ctrl+V the program should see. Kitty's disambiguate / report-all flags
/// replace the raw control character; otherwise it stays 0x16.
/// shortcut: modifyOtherKeys is not stored (alacritty's Term drops it), track that mode when an app needs it.
pub(crate) fn ctrl_v_bytes(mode: TermMode) -> Vec<u8> {
    let kitty = mode.intersects(
        TermMode::DISAMBIGUATE_ESC_CODES | TermMode::REPORT_ALL_KEYS_AS_ESC,
    );
    if !kitty {
        return vec![0x16];
    }
    // 'v' is 118, shifted 'V' is 86, ctrl is modifier 5, press is event type 1.
    let mut seq = String::from("\u{1b}[118");
    if mode.contains(TermMode::REPORT_ALTERNATE_KEYS) {
        seq.push_str(":86");
    }
    seq.push_str(";5");
    if mode.contains(TermMode::REPORT_EVENT_TYPES) {
        seq.push_str(":1");
    }
    seq.push('u');
    seq.into_bytes()
}

fn arrow(letter: &str, shift: bool, alt: bool, ctrl: bool) -> KeyAction {
    let mut mod_n = 1;
    if shift {
        mod_n += 1;
    }
    if alt {
        mod_n += 2;
    }
    if ctrl {
        mod_n += 4;
    }
    if mod_n == 1 {
        KeyAction::Bytes(format!("\x1b[{letter}").into_bytes())
    } else {
        KeyAction::Bytes(format!("\x1b[1;{mod_n}{letter}").into_bytes())
    }
}

fn ctrl_char(key: Key) -> Option<u8> {
    let c = match key {
        Key::A => 0x01,
        Key::B => 0x02,
        Key::C => 0x03,
        Key::D => 0x04,
        Key::E => 0x05,
        Key::F => 0x06,
        Key::G => 0x07,
        Key::H => 0x08,
        Key::I => 0x09,
        Key::J => 0x0a,
        Key::K => 0x0b,
        Key::L => 0x0c,
        Key::M => 0x0d,
        Key::N => 0x0e,
        Key::O => 0x0f,
        Key::P => 0x10,
        Key::Q => 0x11,
        Key::R => 0x12,
        Key::S => 0x13,
        Key::T => 0x14,
        Key::U => 0x15,
        Key::V => 0x16,
        Key::W => 0x17,
        Key::X => 0x18,
        Key::Y => 0x19,
        Key::Z => 0x1a,
        Key::OpenBracket => 0x1b,
        Key::Backslash => 0x1c,
        Key::CloseBracket => 0x1d,
        _ => return None,
    };
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(key: Key, modifiers: Modifiers, mode: TermMode) -> Vec<u8> {
        match map_key(key, modifiers, mode, true) {
            KeyAction::Bytes(b) => b,
            other => panic!("{key:?} gave {other:?}"),
        }
    }

    #[test]
    fn app_cursor_switches_arrows_home_end_to_ss3() {
        let none = Modifiers::NONE;
        let (app, normal) = (TermMode::APP_CURSOR, TermMode::empty());
        for (key, app_seq, normal_seq) in [
            (Key::ArrowUp, "\x1bOA", "\x1b[A"),
            (Key::ArrowDown, "\x1bOB", "\x1b[B"),
            (Key::ArrowRight, "\x1bOC", "\x1b[C"),
            (Key::ArrowLeft, "\x1bOD", "\x1b[D"),
            (Key::Home, "\x1bOH", "\x1b[H"),
            (Key::End, "\x1bOF", "\x1b[F"),
        ] {
            assert_eq!(bytes(key, none, app), app_seq.as_bytes());
            assert_eq!(bytes(key, none, normal), normal_seq.as_bytes());
        }
    }

    #[test]
    fn modified_arrows_use_csi_1_mod() {
        let mode = TermMode::APP_CURSOR;
        assert_eq!(bytes(Key::ArrowUp, Modifiers::CTRL, mode), b"\x1b[1;5A");
        assert_eq!(bytes(Key::ArrowLeft, Modifiers::SHIFT, mode), b"\x1b[1;2D");
        assert_eq!(bytes(Key::ArrowRight, Modifiers::ALT, mode), b"\x1b[1;3C");
    }

    #[test]
    fn ctrl_v_is_legacy_byte_unless_kitty_flags() {
        assert_eq!(ctrl_v_bytes(TermMode::empty()), vec![0x16]);
        assert_eq!(ctrl_v_bytes(TermMode::DISAMBIGUATE_ESC_CODES), b"\x1b[118;5u");
        assert_eq!(
            ctrl_v_bytes(
                TermMode::REPORT_ALL_KEYS_AS_ESC
                    | TermMode::REPORT_ALTERNATE_KEYS
                    | TermMode::REPORT_EVENT_TYPES
            ),
            b"\x1b[118:86;5:1u"
        );
    }

    #[test]
    fn ctrl_space_is_nul_and_alt_backspace_is_esc_del() {
        let mode = TermMode::empty();
        assert_eq!(bytes(Key::Space, Modifiers::CTRL, mode), vec![0x00]);
        assert_eq!(bytes(Key::Backspace, Modifiers::ALT, mode), b"\x1b\x7f");
        assert_eq!(bytes(Key::Backspace, Modifiers::NONE, mode), b"\x7f");
    }

    #[test]
    fn win32_input_mode_encodes_control_and_modified_keys() {
        assert_eq!(
            win32_input_bytes(Key::Backspace, None, None, true, Modifiers::CTRL),
            b"\x1b[8;14;8;1;8;1_"
        );
        assert_eq!(
            win32_input_bytes(Key::ArrowLeft, None, None, true, Modifiers::CTRL),
            b"\x1b[37;75;0;1;264;1_"
        );
        assert_eq!(
            win32_input_bytes(Key::Enter, None, None, true, Modifiers::SHIFT),
            b"\x1b[13;28;13;1;16;1_"
        );
        assert_eq!(
            win32_input_bytes(Key::Enter, None, None, true, Modifiers::ALT),
            b"\x1b[13;28;13;1;2;1_"
        );
        assert_eq!(
            win32_input_bytes(Key::A, None, Some('a'), true, Modifiers::NONE),
            b"\x1b[65;30;97;1;0;1_"
        );
        assert_eq!(
            win32_text_bytes('ñ', Modifiers::NONE),
            b"\x1b[0;0;241;1;0;1_"
        );
        assert_eq!(
            win32_input_bytes(Key::A, None, None, false, Modifiers::NONE),
            b"\x1b[65;30;0;0;0;1_"
        );
    }

    #[test]
    fn win32_input_mode_encodes_escape_tab_and_ctrl_unicode() {
        assert_eq!(
            win32_input_bytes(Key::Escape, None, None, true, Modifiers::NONE),
            b"\x1b[27;1;27;1;0;1_"
        );
        assert_eq!(
            win32_input_bytes(Key::Escape, None, None, false, Modifiers::NONE),
            b"\x1b[27;1;0;0;0;1_"
        );
        assert_eq!(
            win32_input_bytes(Key::Tab, None, None, true, Modifiers::NONE),
            b"\x1b[9;15;9;1;0;1_"
        );
        assert_eq!(
            win32_input_bytes(Key::C, None, None, true, Modifiers::CTRL),
            b"\x1b[67;46;3;1;8;1_"
        );
        assert!(matches!(
            map_key(Key::Tab, Modifiers::ALT, TermMode::empty(), true),
            KeyAction::None
        ));
    }

    #[test]
    fn win32_bare_modifiers_send_nothing_but_unmapped_text_survives() {
        for (key, modifiers) in [
            (Key::ControlLeft, Modifiers::CTRL),
            (Key::ControlRight, Modifiers::CTRL),
            (Key::AltLeft, Modifiers::ALT),
            (Key::ShiftLeft, Modifiers::SHIFT),
            (Key::SuperLeft, Modifiers::NONE),
        ] {
            assert!(is_modifier_key(key));
            for pressed in [true, false] {
                assert!(
                    win32_input_bytes(key, Some(key), None, pressed, modifiers).is_empty(),
                    "{key:?} pressed={pressed}"
                );
            }
        }
        assert_eq!(
            win32_input_bytes(Key::F20, None, Some('ñ'), true, Modifiers::NONE),
            win32_text_bytes('ñ', Modifiers::NONE)
        );
    }

    #[test]
    fn win32_release_is_sent_only_after_its_press() {
        let mut keys = std::collections::HashSet::new();
        let a_down = win32_input_bytes(Key::A, None, Some('a'), true, Modifiers::NONE);
        let a_up = win32_input_bytes(Key::A, None, None, false, Modifiers::NONE);
        assert!(!admit_win32_key(&mut keys, Key::A, false, &a_up), "orphan release");
        assert!(admit_win32_key(&mut keys, Key::A, true, &a_down));
        assert!(admit_win32_key(&mut keys, Key::A, false, &a_up));
        assert!(!admit_win32_key(&mut keys, Key::A, false, &a_up), "release sent twice");
        assert!(!admit_win32_key(&mut keys, Key::ControlLeft, true, &[]));
        assert!(!admit_win32_key(&mut keys, Key::ControlLeft, false, &[]));
    }
}
