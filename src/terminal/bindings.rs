use alacritty_terminal::term::TermMode;
use egui::{Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEventKind {
    Press,
    Repeat,
    Release,
}

#[derive(Clone, Debug)]
pub enum KeyAction {
    Bytes(Vec<u8>),
    Copy,
    Paste,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModifierSides {
    pub left_ctrl: bool,
    pub right_ctrl: bool,
    pub left_alt: bool,
    pub right_alt: bool,
    pub left_shift: bool,
    pub right_shift: bool,
    pub super_key: bool,
}

impl ModifierSides {
    pub fn from_modifiers(m: Modifiers) -> Self {
        Self {
            left_ctrl: m.ctrl || m.command,
            right_ctrl: false,
            left_alt: m.alt,
            right_alt: false,
            left_shift: m.shift,
            right_shift: false,
            super_key: m.mac_cmd,
        }
    }

    /// Queries Windows left/right modifier state only when encoding a live modified key event.
    pub fn resolve(m: Modifiers) -> Self {
        let mut sides = Self::from_modifiers(m);
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
            };
            if m.ctrl || m.command {
                let lc = is_vk_down(VK_LCONTROL as i32);
                let rc = is_vk_down(VK_RCONTROL as i32);
                if lc || rc {
                    sides.left_ctrl = lc;
                    sides.right_ctrl = rc;
                }
            }
            if m.alt {
                let la = is_vk_down(VK_LMENU as i32);
                let ra = is_vk_down(VK_RMENU as i32);
                if la || ra {
                    sides.left_alt = la;
                    sides.right_alt = ra;
                }
            }
            if m.shift {
                let ls = is_vk_down(VK_LSHIFT as i32);
                let rs = is_vk_down(VK_RSHIFT as i32);
                if ls || rs {
                    sides.left_shift = ls;
                    sides.right_shift = rs;
                }
            }
        }
        sides
    }
}

/// Windows `dwControlKeyState` bits preserving distinct left/right Ctrl and Alt.
pub fn win32_control_key_state(sides: ModifierSides, enhanced: bool) -> u32 {
    let mut state = 0u32;
    if sides.right_alt {
        state |= 0x0001; // RIGHT_ALT_PRESSED
    }
    if sides.left_alt {
        state |= 0x0002; // LEFT_ALT_PRESSED
    }
    if sides.right_ctrl {
        state |= 0x0004; // RIGHT_CTRL_PRESSED
    }
    if sides.left_ctrl {
        state |= 0x0008; // LEFT_CTRL_PRESSED
    }
    if sides.left_shift || sides.right_shift {
        state |= 0x0010; // SHIFT_PRESSED
    }
    if enhanced {
        state |= 0x0100; // ENHANCED_KEY
    }
    state
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumpadKey {
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    Decimal,
    Add,
    Subtract,
    Multiply,
    Divide,
    Enter,
}

impl NumpadKey {
    fn ascii(self) -> char {
        match self {
            Self::Num0 => '0',
            Self::Num1 => '1',
            Self::Num2 => '2',
            Self::Num3 => '3',
            Self::Num4 => '4',
            Self::Num5 => '5',
            Self::Num6 => '6',
            Self::Num7 => '7',
            Self::Num8 => '8',
            Self::Num9 => '9',
            Self::Decimal => '.',
            Self::Add => '+',
            Self::Subtract => '-',
            Self::Multiply => '*',
            Self::Divide => '/',
            Self::Enter => '\r',
        }
    }

    fn deckpam_seq(self) -> &'static [u8] {
        match self {
            Self::Num0 => b"\x1bOp",
            Self::Num1 => b"\x1bOq",
            Self::Num2 => b"\x1bOr",
            Self::Num3 => b"\x1bOs",
            Self::Num4 => b"\x1bOt",
            Self::Num5 => b"\x1bOu",
            Self::Num6 => b"\x1bOv",
            Self::Num7 => b"\x1bOw",
            Self::Num8 => b"\x1bOx",
            Self::Num9 => b"\x1bOy",
            Self::Decimal => b"\x1bOn",
            Self::Enter => b"\x1bOM",
            Self::Multiply => b"\x1bOj",
            Self::Add => b"\x1bOk",
            Self::Subtract => b"\x1bOm",
            Self::Divide => b"\x1bOo",
        }
    }

    fn kitty_codepoint(self) -> u32 {
        match self {
            Self::Num0 => 57399,
            Self::Num1 => 57400,
            Self::Num2 => 57401,
            Self::Num3 => 57402,
            Self::Num4 => 57403,
            Self::Num5 => 57404,
            Self::Num6 => 57405,
            Self::Num7 => 57406,
            Self::Num8 => 57407,
            Self::Num9 => 57408,
            Self::Decimal => 57409,
            Self::Divide => 57410,
            Self::Multiply => 57411,
            Self::Subtract => 57412,
            Self::Add => 57413,
            Self::Enter => 57414,
        }
    }

    fn win32_vk_scan(self) -> (u32, u32, bool) {
        match self {
            Self::Num0 => (0x60, 0x52, false),
            Self::Num1 => (0x61, 0x4f, false),
            Self::Num2 => (0x62, 0x50, false),
            Self::Num3 => (0x63, 0x51, false),
            Self::Num4 => (0x64, 0x4b, false),
            Self::Num5 => (0x65, 0x4c, false),
            Self::Num6 => (0x66, 0x4d, false),
            Self::Num7 => (0x67, 0x47, false),
            Self::Num8 => (0x68, 0x48, false),
            Self::Num9 => (0x69, 0x49, false),
            Self::Multiply => (0x6a, 0x37, false),
            Self::Add => (0x6b, 0x4e, false),
            Self::Subtract => (0x6d, 0x4a, false),
            Self::Decimal => (0x6e, 0x53, false),
            Self::Divide => (0x6f, 0x35, true),
            Self::Enter => (0x0d, 0x1c, true),
        }
    }
}

/// Detects whether a live `egui::Event::Key` originated on the Windows numpad.
pub fn detect_windows_numpad_key(key: Key, physical_key: Option<Key>) -> Option<NumpadKey> {
    #[cfg(windows)]
    {
        let (vk, np) = match physical_key.unwrap_or(key) {
            Key::Num0 => (0x60, NumpadKey::Num0),
            Key::Num1 => (0x61, NumpadKey::Num1),
            Key::Num2 => (0x62, NumpadKey::Num2),
            Key::Num3 => (0x63, NumpadKey::Num3),
            Key::Num4 => (0x64, NumpadKey::Num4),
            Key::Num5 => (0x65, NumpadKey::Num5),
            Key::Num6 => (0x66, NumpadKey::Num6),
            Key::Num7 => (0x67, NumpadKey::Num7),
            Key::Num8 => (0x68, NumpadKey::Num8),
            Key::Num9 => (0x69, NumpadKey::Num9),
            Key::Period => (0x6e, NumpadKey::Decimal),
            Key::Plus => (0x6b, NumpadKey::Add),
            Key::Minus => (0x6d, NumpadKey::Subtract),
            Key::Slash => (0x6f, NumpadKey::Divide),
            _ => return None,
        };
        is_vk_down(vk).then_some(np)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, physical_key);
        None
    }
}

/// Detects unpaired `Event::Text("*")` / `Event::Text(".")` from `NumpadMultiply`/`NumpadDecimal`.
pub fn detect_windows_numpad_text_key(text: &str) -> Option<NumpadKey> {
    #[cfg(windows)]
    {
        match text {
            "*" if is_vk_down(0x6a) => Some(NumpadKey::Multiply),
            "." if is_vk_down(0x6e) => Some(NumpadKey::Decimal),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        None
    }
}

pub fn map_numpad_key(np: NumpadKey, modifiers: Modifiers, mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::APP_KEYPAD) && !modifiers.ctrl && !modifiers.alt && !modifiers.shift {
        return np.deckpam_seq().to_vec();
    }
    vec![np.ascii() as u8]
}

pub fn kitty_numpad_bytes(
    np: NumpadKey,
    kind: KeyEventKind,
    modifiers: Modifiers,
    mode: TermMode,
) -> Option<Vec<u8>> {
    if !mode.intersects(TermMode::KITTY_KEYBOARD_PROTOCOL) {
        return None;
    }
    let report_events = mode.contains(TermMode::REPORT_EVENT_TYPES);
    let report_all = mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC);
    let report_text = mode.contains(TermMode::REPORT_ASSOCIATED_TEXT);
    if kind == KeyEventKind::Release && !report_events {
        return None;
    }
    let mod_bits = kitty_mod_bits(modifiers);
    let non_press = report_events && kind != KeyEventKind::Press;
    if !(report_all || mod_bits != 0 || non_press || mode.contains(TermMode::DISAMBIGUATE_ESC_CODES)) {
        return None;
    }
    let ev_suffix = if report_events {
        match kind {
            KeyEventKind::Press => "",
            KeyEventKind::Repeat => ":2",
            KeyEventKind::Release => ":3",
        }
    } else {
        ""
    };
    let text = (report_text && kind != KeyEventKind::Release && np != NumpadKey::Enter)
        .then(|| np.ascii().to_string());
    Some(format_kitty_csi_u(
        np.kitty_codepoint(),
        None,
        None,
        mod_bits,
        ev_suffix,
        text.as_deref(),
    ))
}

pub fn win32_numpad_bytes(
    np: NumpadKey,
    unicode: Option<char>,
    pressed: bool,
    sides: ModifierSides,
) -> Vec<u8> {
    let (vk, scan, enhanced) = np.win32_vk_scan();
    let ch = pressed.then(|| unicode.unwrap_or_else(|| np.ascii()));
    let control_state = win32_control_key_state(sides, enhanced);
    ch.map(|c| c.encode_utf16(&mut [0; 2]).to_vec())
        .unwrap_or_else(|| vec![0])
        .into_iter()
        .flat_map(|u| win32_sequence(vk, scan, u, pressed, control_state))
        .collect()
}

/// Encode a Win32 console key event using the Windows virtual-key and set-1 scan codes.
pub fn win32_input_bytes(
    key: Key,
    physical_key: Option<Key>,
    unicode: Option<char>,
    pressed: bool,
    modifiers: Modifiers,
) -> Vec<u8> {
    win32_input_bytes_with_sides(
        key,
        physical_key,
        unicode,
        pressed,
        modifiers,
        ModifierSides::from_modifiers(modifiers),
    )
}

pub fn win32_input_bytes_with_sides(
    key: Key,
    physical_key: Option<Key>,
    unicode: Option<char>,
    pressed: bool,
    modifiers: Modifiers,
    sides: ModifierSides,
) -> Vec<u8> {
    let key = physical_key.unwrap_or(key);
    let (vk, scan, enhanced) = win32_vk_scan(key);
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
        return unicode.map_or_else(Vec::new, |ch| win32_text_bytes_with_sides(ch, sides));
    }
    let control_state = win32_control_key_state(sides, enhanced);
    unicode
        .map(|ch| ch.encode_utf16(&mut [0; 2]).to_vec())
        .unwrap_or_else(|| vec![0])
        .into_iter()
        .flat_map(|unicode| win32_sequence(vk, scan, unicode, pressed, control_state))
        .collect()
}

fn win32_vk_scan(key: Key) -> (u32, u32, bool) {
    match key {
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
    }
}

#[cfg(test)]
thread_local! {
    static TEST_VK_DOWN: std::cell::RefCell<Option<Vec<i32>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn with_test_vk_down<R>(vks: &[i32], f: impl FnOnce() -> R) -> R {
    struct Guard(Option<Vec<i32>>);
    impl Drop for Guard {
        fn drop(&mut self) {
            TEST_VK_DOWN.with(|c| *c.borrow_mut() = self.0.take());
        }
    }
    let prev = TEST_VK_DOWN.with(|c| c.borrow_mut().replace(vks.to_vec()));
    let _guard = Guard(prev);
    f()
}

#[cfg(windows)]
fn is_vk_down(vk: i32) -> bool {
    #[cfg(test)]
    if let Some(hit) = TEST_VK_DOWN.with(|c| c.borrow().as_ref().map(|v| v.contains(&vk))) {
        return hit;
    }
    // SAFETY: GetKeyState is a pure Win32 query on the calling thread's key state.
    unsafe { (windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState(vk) as u16 & 0x8000) != 0 }
}

/// True on Windows when `Ctrl+Alt` comes from physical Right Alt (`AltGr`).
pub fn is_windows_altgr_active(modifiers: Modifiers) -> bool {
    #[cfg(windows)]
    {
        modifiers.ctrl
            && modifiers.alt
            && is_vk_down(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RMENU as i32)
    }
    #[cfg(not(windows))]
    {
        let _ = modifiers;
        false
    }
}

fn resolve_altgr_char_fallback(key: Key, physical_key: Option<Key>) -> Option<char> {
    if physical_key == Some(key) {
        return None;
    }
    match key {
        Key::OpenCurlyBracket => Some('{'),
        Key::CloseCurlyBracket => Some('}'),
        Key::OpenBracket => Some('['),
        Key::CloseBracket => Some(']'),
        Key::Pipe => Some('|'),
        Key::Backslash => Some('\\'),
        Key::Backtick => Some('`'),
        Key::Plus => Some('+'),
        Key::Minus => Some('-'),
        Key::Slash => Some('/'),
        Key::Questionmark => Some('?'),
        Key::Exclamationmark => Some('!'),
        Key::Colon => Some(':'),
        Key::Semicolon => Some(';'),
        Key::Quote => Some('\''),
        _ => None,
    }
}

/// Recovers the AltGr character (e.g. `@`, `\`, `|`, `{`, `}`, `[`, `]`, `~`) when
/// `egui-winit` suppressed `Event::Text` because `Ctrl` was held.
/// Uses `ToUnicodeEx` flag `4` so OS dead-key state is never mutated.
pub fn resolve_altgr_char(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> Option<char> {
    if !(modifiers.ctrl && modifiers.alt) {
        return None;
    }
    #[cfg(windows)]
    {
        if is_vk_down(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RMENU as i32) {
            let (vk, scan, _) = win32_vk_scan(physical_key.unwrap_or(key));
            if vk != 0 {
                let mut state = [0u8; 256];
                let ok = unsafe {
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardState(
                        state.as_mut_ptr(),
                    )
                };
                if ok != 0 {
                    // Ensure Ctrl+Alt bits match AltGr for ToUnicodeEx translation.
                    state[windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL as usize] |= 0x80;
                    state[windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_MENU as usize] |= 0x80;
                    if modifiers.shift {
                        state[windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT as usize] |= 0x80;
                    }
                    let mut buf = [0u16; 8];
                    let layout = unsafe {
                        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout(0)
                    };
                    let n = unsafe {
                        windows_sys::Win32::UI::Input::KeyboardAndMouse::ToUnicodeEx(
                            vk,
                            scan,
                            state.as_ptr(),
                            buf.as_mut_ptr(),
                            buf.len() as i32,
                            4,
                            layout,
                        )
                    };
                    if n == 1 {
                        if let Some(ch) = char::from_u32(buf[0] as u32) {
                            if !ch.is_control() {
                                return Some(ch);
                            }
                        }
                    }
                }
            }
        }
    }
    resolve_altgr_char_fallback(key, physical_key)
}

pub fn win32_text_bytes(unicode: char, modifiers: Modifiers) -> Vec<u8> {
    win32_text_bytes_with_sides(unicode, ModifierSides::from_modifiers(modifiers))
}

pub fn win32_text_bytes_with_sides(unicode: char, sides: ModifierSides) -> Vec<u8> {
    let control_state = win32_control_key_state(sides, false);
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

/// Full Kitty keyboard protocol encoder supporting progressive enhancement flags
/// 1 (disambiguate), 2 (event types), 4 (alternate keys), 8 (report all), and 16 (associated text).
/// Returns `None` when the key should fall through to legacy encoding / `Event::Text`.
pub fn kitty_key_bytes(
    key: Key,
    physical_key: Option<Key>,
    text: Option<&str>,
    kind: KeyEventKind,
    modifiers: Modifiers,
    mode: TermMode,
) -> Option<Vec<u8>> {
    if !mode.intersects(TermMode::KITTY_KEYBOARD_PROTOCOL) {
        return None;
    }
    let disambiguate = mode.contains(TermMode::DISAMBIGUATE_ESC_CODES);
    let report_events = mode.contains(TermMode::REPORT_EVENT_TYPES);
    let report_alt = mode.contains(TermMode::REPORT_ALTERNATE_KEYS);
    let report_all = mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC);
    let report_text = mode.contains(TermMode::REPORT_ASSOCIATED_TEXT);

    if kind == KeyEventKind::Release && !report_events {
        return None;
    }

    // AltGr composed text must pass through as text rather than Ctrl+Alt+<key>.
    if modifiers.ctrl
        && modifiers.alt
        && text.is_some_and(|t| !t.is_empty() && t.chars().all(|c| !c.is_control()))
    {
        return None;
    }

    let mod_bits = kitty_mod_bits(modifiers);
    let ev_suffix = if report_events {
        match kind {
            KeyEventKind::Press => "",
            KeyEventKind::Repeat => ":2",
            KeyEventKind::Release => ":3",
        }
    } else {
        ""
    };

    let phys = physical_key.unwrap_or(key);
    if is_modifier_key(phys) {
        if !report_all {
            return None;
        }
        let cp = kitty_modifier_codepoint(phys)?;
        return Some(format_kitty_csi_u(cp, None, None, mod_bits, ev_suffix, None));
    }

    // Legacy CSI letter keys (arrows, Home/End, F1/F2/F4).
    if let Some(letter) = kitty_csi_letter(key) {
        let out = if mod_bits == 0 && ev_suffix.is_empty() {
            format!("\x1b[{letter}")
        } else {
            format!("\x1b[1;{}{ev_suffix}{letter}", 1 + mod_bits)
        };
        return Some(out.into_bytes());
    }
    // Legacy CSI tilde keys.
    if let Some(num) = kitty_csi_tilde(key) {
        let out = if mod_bits == 0 && ev_suffix.is_empty() {
            format!("\x1b[{num}~")
        } else {
            format!("\x1b[{num};{}{ev_suffix}~", 1 + mod_bits)
        };
        return Some(out.into_bytes());
    }

    let non_press = report_events && kind != KeyEventKind::Press;
    // Functional CSI u keys.
    if let Some(cp) = kitty_special_codepoint(key) {
        let encode = match key {
            Key::Escape => disambiguate || report_all || non_press,
            Key::Enter | Key::Tab | Key::Backspace => report_all || mod_bits != 0 || non_press,
            Key::Space => {
                report_all || modifiers.ctrl || modifiers.command || modifiers.alt || non_press
            }
            _ => false,
        };
        if !encode {
            return None;
        }
        let assoc = (report_text && kind != KeyEventKind::Release).then(|| {
            if key == Key::Space && !modifiers.ctrl && !modifiers.command && !modifiers.alt {
                text.filter(|t| !t.is_empty()).unwrap_or(" ")
            } else {
                ""
            }
        });
        let assoc = assoc.filter(|t| !t.is_empty());
        return Some(format_kitty_csi_u(cp, None, None, mod_bits, ev_suffix, assoc));
    }

    let base = kitty_base_char(key)?;
    let has_ctrl_alt = modifiers.ctrl || modifiers.command || modifiers.alt;
    if !(report_all || has_ctrl_alt || non_press) {
        return None;
    }

    let (shifted, base_layout) = if report_alt {
        let shifted = if modifiers.shift {
            text.and_then(|t| {
                let mut cs = t.chars();
                let c = cs.next()?;
                (cs.next().is_none() && c != base).then_some(c as u32)
            })
            .or_else(|| kitty_shifted_ascii(base).map(|c| c as u32))
        } else {
            None
        };
        let layout = physical_key
            .filter(|&pk| pk != key)
            .and_then(kitty_base_char)
            .filter(|&bc| bc != base)
            .map(|c| c as u32);
        (shifted, layout)
    } else {
        (None, None)
    };

    let fallback_text;
    let assoc = if report_text && kind != KeyEventKind::Release {
        if let Some(t) = text.filter(|t| !t.is_empty() && t.chars().all(|c| !c.is_control())) {
            Some(t)
        } else if !has_ctrl_alt {
            let ch = if modifiers.shift {
                kitty_shifted_ascii(base).unwrap_or(base)
            } else {
                base
            };
            fallback_text = ch.to_string();
            Some(fallback_text.as_str())
        } else {
            None
        }
    } else {
        None
    };

    Some(format_kitty_csi_u(
        base as u32,
        shifted,
        base_layout,
        mod_bits,
        ev_suffix,
        assoc,
    ))
}

fn kitty_mod_bits(m: Modifiers) -> u32 {
    (if m.shift { 1 } else { 0 })
        | (if m.alt { 2 } else { 0 })
        | (if m.ctrl || m.command { 4 } else { 0 })
        | (if m.mac_cmd { 8 } else { 0 })
}

fn format_kitty_csi_u(
    codepoint: u32,
    shifted: Option<u32>,
    base_layout: Option<u32>,
    mod_bits: u32,
    ev_suffix: &str,
    assoc_text: Option<&str>,
) -> Vec<u8> {
    let mut seq = format!("\x1b[{codepoint}");
    match (shifted, base_layout) {
        (Some(s), Some(b)) => seq.push_str(&format!(":{s}:{b}")),
        (Some(s), None) => seq.push_str(&format!(":{s}")),
        (None, Some(b)) => seq.push_str(&format!("::{b}")),
        (None, None) => {}
    }
    let has_mods_or_ev = mod_bits != 0 || !ev_suffix.is_empty();
    if has_mods_or_ev || assoc_text.is_some() {
        seq.push(';');
        if has_mods_or_ev {
            seq.push_str(&format!("{}{ev_suffix}", 1 + mod_bits));
        }
    }
    if let Some(t) = assoc_text {
        seq.push(';');
        for (i, ch) in t.chars().enumerate() {
            if i > 0 {
                seq.push(':');
            }
            seq.push_str(&(ch as u32).to_string());
        }
    }
    seq.push('u');
    seq.into_bytes()
}

fn kitty_modifier_codepoint(key: Key) -> Option<u32> {
    match key {
        Key::ShiftLeft => Some(57441),
        Key::ControlLeft => Some(57442),
        Key::AltLeft => Some(57443),
        Key::SuperLeft => Some(57444),
        Key::ShiftRight => Some(57447),
        Key::ControlRight => Some(57448),
        Key::AltRight => Some(57449),
        Key::SuperRight => Some(57450),
        _ => None,
    }
}

fn kitty_csi_letter(key: Key) -> Option<char> {
    match key {
        Key::ArrowUp => Some('A'),
        Key::ArrowDown => Some('B'),
        Key::ArrowRight => Some('C'),
        Key::ArrowLeft => Some('D'),
        Key::Home => Some('H'),
        Key::End => Some('F'),
        Key::F1 => Some('P'),
        Key::F2 => Some('Q'),
        Key::F4 => Some('S'),
        _ => None,
    }
}

fn kitty_csi_tilde(key: Key) -> Option<u16> {
    match key {
        Key::Insert => Some(2),
        Key::Delete => Some(3),
        Key::PageUp => Some(5),
        Key::PageDown => Some(6),
        Key::F3 => Some(13),
        Key::F5 => Some(15),
        Key::F6 => Some(17),
        Key::F7 => Some(18),
        Key::F8 => Some(19),
        Key::F9 => Some(20),
        Key::F10 => Some(21),
        Key::F11 => Some(23),
        Key::F12 => Some(24),
        _ => None,
    }
}

fn kitty_special_codepoint(key: Key) -> Option<u32> {
    match key {
        Key::Escape => Some(27),
        Key::Enter => Some(13),
        Key::Tab => Some(9),
        Key::Backspace => Some(127),
        Key::Space => Some(32),
        _ => None,
    }
}

fn kitty_base_char(key: Key) -> Option<char> {
    match key {
        Key::A => Some('a'), Key::B => Some('b'), Key::C => Some('c'), Key::D => Some('d'),
        Key::E => Some('e'), Key::F => Some('f'), Key::G => Some('g'), Key::H => Some('h'),
        Key::I => Some('i'), Key::J => Some('j'), Key::K => Some('k'), Key::L => Some('l'),
        Key::M => Some('m'), Key::N => Some('n'), Key::O => Some('o'), Key::P => Some('p'),
        Key::Q => Some('q'), Key::R => Some('r'), Key::S => Some('s'), Key::T => Some('t'),
        Key::U => Some('u'), Key::V => Some('v'), Key::W => Some('w'), Key::X => Some('x'),
        Key::Y => Some('y'), Key::Z => Some('z'),
        Key::Num0 => Some('0'), Key::Num1 => Some('1'), Key::Num2 => Some('2'),
        Key::Num3 => Some('3'), Key::Num4 => Some('4'), Key::Num5 => Some('5'),
        Key::Num6 => Some('6'), Key::Num7 => Some('7'), Key::Num8 => Some('8'),
        Key::Num9 => Some('9'),
        Key::Comma => Some(','),
        Key::Period => Some('.'),
        Key::Slash => Some('/'),
        Key::Semicolon => Some(';'),
        Key::Quote => Some('\''),
        Key::Backtick => Some('`'),
        Key::OpenBracket => Some('['),
        Key::CloseBracket => Some(']'),
        Key::Backslash => Some('\\'),
        Key::Minus => Some('-'),
        Key::Equals => Some('='),
        Key::Plus => Some('+'),
        _ => None,
    }
}

fn kitty_shifted_ascii(base: char) -> Option<char> {
    if base.is_ascii_lowercase() {
        return Some(base.to_ascii_uppercase());
    }
    match base {
        '1' => Some('!'), '2' => Some('@'), '3' => Some('#'), '4' => Some('$'), '5' => Some('%'),
        '6' => Some('^'), '7' => Some('&'), '8' => Some('*'), '9' => Some('('), '0' => Some(')'),
        '-' => Some('_'), '=' => Some('+'), '[' => Some('{'), ']' => Some('}'), '\\' => Some('|'),
        ';' => Some(':'), '\'' => Some('"'), ',' => Some('<'), '.' => Some('>'), '/' => Some('?'),
        '`' => Some('~'),
        _ => None,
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

    #[test]
    fn kitty_encodes_disambiguate_events_alternates_report_all_and_text() {
        let f1 = TermMode::DISAMBIGUATE_ESC_CODES;
        assert_eq!(kitty_key_bytes(Key::Escape, None, None, KeyEventKind::Press, Modifiers::NONE, f1).as_deref(), Some(b"\x1b[27u".as_slice()));
        // Plain Enter/Tab/Backspace stay legacy under flag 1 alone.
        assert_eq!(kitty_key_bytes(Key::Enter, None, None, KeyEventKind::Press, Modifiers::NONE, f1), None);
        assert_eq!(kitty_key_bytes(Key::Tab, None, None, KeyEventKind::Press, Modifiers::NONE, f1), None);
        assert_eq!(kitty_key_bytes(Key::Backspace, None, None, KeyEventKind::Press, Modifiers::NONE, f1), None);
        // Modified special keys use CSI u under flag 1.
        assert_eq!(kitty_key_bytes(Key::Enter, None, None, KeyEventKind::Press, Modifiers::SHIFT, f1).as_deref(), Some(b"\x1b[13;2u".as_slice()));
        assert_eq!(kitty_key_bytes(Key::Tab, None, None, KeyEventKind::Press, Modifiers::SHIFT, f1).as_deref(), Some(b"\x1b[9;2u".as_slice()));
        assert_eq!(kitty_key_bytes(Key::Backspace, None, None, KeyEventKind::Press, Modifiers::CTRL, f1).as_deref(), Some(b"\x1b[127;5u".as_slice()));
        assert_eq!(kitty_key_bytes(Key::A, None, None, KeyEventKind::Press, Modifiers::CTRL, f1).as_deref(), Some(b"\x1b[97;5u".as_slice()));

        // Event types (flag 2): press omits :1, repeat is :2, release is :3.
        let f12 = f1 | TermMode::REPORT_EVENT_TYPES;
        assert_eq!(kitty_key_bytes(Key::A, None, None, KeyEventKind::Press, Modifiers::CTRL, f12).as_deref(), Some(b"\x1b[97;5u".as_slice()));
        assert_eq!(kitty_key_bytes(Key::A, None, None, KeyEventKind::Repeat, Modifiers::CTRL, f12).as_deref(), Some(b"\x1b[97;5:2u".as_slice()));
        assert_eq!(kitty_key_bytes(Key::A, None, None, KeyEventKind::Release, Modifiers::CTRL, f12).as_deref(), Some(b"\x1b[97;5:3u".as_slice()));
        assert_eq!(kitty_key_bytes(Key::ArrowUp, None, None, KeyEventKind::Release, Modifiers::NONE, f12).as_deref(), Some(b"\x1b[1;1:3A".as_slice()));

        // Alternate keys (flag 4) + report all (flag 8) + associated text (flag 16).
        let all = TermMode::KITTY_KEYBOARD_PROTOCOL;
        assert_eq!(
            kitty_key_bytes(Key::A, None, Some("A"), KeyEventKind::Press, Modifiers::SHIFT, all).as_deref(),
            Some(b"\x1b[97:65;2;65u".as_slice())
        );
        assert_eq!(
            kitty_key_bytes(Key::A, None, Some("a"), KeyEventKind::Press, Modifiers::NONE, all).as_deref(),
            Some(b"\x1b[97;;97u".as_slice())
        );
        assert_eq!(
            kitty_key_bytes(Key::ShiftLeft, Some(Key::ShiftLeft), None, KeyEventKind::Press, Modifiers::SHIFT, all).as_deref(),
            Some(b"\x1b[57441;2u".as_slice())
        );
        // AltGr text is not mis-encoded as Ctrl+Alt+<key>.
        assert_eq!(
            kitty_key_bytes(Key::Num2, Some(Key::Num2), Some("@"), KeyEventKind::Press, Modifiers::CTRL | Modifiers::ALT, all),
            None
        );
        // Win32 input mode wins when active (precedence checked at caller).
        let w32 = win32_input_bytes(Key::Escape, None, None, true, Modifiers::NONE);
        assert!(w32.ends_with(b"_"));
    }

    #[test]
    fn numpad_encoding_normal_deckpam_kitty_and_win32() {
        // Normal mode (DECPNM).
        assert_eq!(map_numpad_key(NumpadKey::Num5, Modifiers::NONE, TermMode::empty()), b"5");
        assert_eq!(map_numpad_key(NumpadKey::Add, Modifiers::NONE, TermMode::empty()), b"+");
        assert_eq!(map_numpad_key(NumpadKey::Enter, Modifiers::NONE, TermMode::empty()), b"\r");

        // Application keypad mode (DECKPAM).
        let app = TermMode::APP_KEYPAD;
        assert_eq!(map_numpad_key(NumpadKey::Num0, Modifiers::NONE, app), b"\x1bOp");
        assert_eq!(map_numpad_key(NumpadKey::Num9, Modifiers::NONE, app), b"\x1bOy");
        assert_eq!(map_numpad_key(NumpadKey::Decimal, Modifiers::NONE, app), b"\x1bOn");
        assert_eq!(map_numpad_key(NumpadKey::Multiply, Modifiers::NONE, app), b"\x1bOj");
        assert_eq!(map_numpad_key(NumpadKey::Add, Modifiers::NONE, app), b"\x1bOk");
        assert_eq!(map_numpad_key(NumpadKey::Subtract, Modifiers::NONE, app), b"\x1bOm");
        assert_eq!(map_numpad_key(NumpadKey::Divide, Modifiers::NONE, app), b"\x1bOo");
        assert_eq!(map_numpad_key(NumpadKey::Enter, Modifiers::NONE, app), b"\x1bOM");

        // Kitty mode: 57399..=57414 with events & associated text.
        let all = TermMode::KITTY_KEYBOARD_PROTOCOL;
        assert_eq!(kitty_numpad_bytes(NumpadKey::Num0, KeyEventKind::Press, Modifiers::NONE, all).as_deref(), Some(b"\x1b[57399;;48u".as_slice()));
        assert_eq!(kitty_numpad_bytes(NumpadKey::Add, KeyEventKind::Release, Modifiers::NONE, all).as_deref(), Some(b"\x1b[57413;1:3u".as_slice()));
        assert_eq!(kitty_numpad_bytes(NumpadKey::Enter, KeyEventKind::Press, Modifiers::SHIFT, all).as_deref(), Some(b"\x1b[57414;2u".as_slice()));

        // Win32 input mode: exact VKs and ENHANCED_KEY for Divide / Enter.
        let none = ModifierSides::default();
        assert_eq!(win32_numpad_bytes(NumpadKey::Num0, None, true, none), b"\x1b[96;82;48;1;0;1_");
        assert_eq!(win32_numpad_bytes(NumpadKey::Add, None, true, none), b"\x1b[107;78;43;1;0;1_");
        assert_eq!(win32_numpad_bytes(NumpadKey::Subtract, None, true, none), b"\x1b[109;74;45;1;0;1_");
        assert_eq!(win32_numpad_bytes(NumpadKey::Multiply, None, true, none), b"\x1b[106;55;42;1;0;1_");
        assert_eq!(win32_numpad_bytes(NumpadKey::Decimal, None, true, none), b"\x1b[110;83;46;1;0;1_");
        assert_eq!(win32_numpad_bytes(NumpadKey::Divide, None, true, none), b"\x1b[111;53;47;1;256;1_");
        assert_eq!(win32_numpad_bytes(NumpadKey::Enter, None, true, none), b"\x1b[13;28;13;1;256;1_");
    }

    #[test]
    fn modifier_sides_map_left_right_and_altgr_bits() {
        let rc_ra = ModifierSides { right_ctrl: true, right_alt: true, ..Default::default() };
        assert_eq!(win32_control_key_state(rc_ra, false), 0x0004 | 0x0001);
        let altgr = ModifierSides { left_ctrl: true, right_alt: true, ..Default::default() };
        assert_eq!(win32_control_key_state(altgr, false), 0x0008 | 0x0001);
        let lc_la_s = ModifierSides { left_ctrl: true, left_alt: true, right_shift: true, ..Default::default() };
        assert_eq!(win32_control_key_state(lc_la_s, true), 0x0008 | 0x0002 | 0x0010 | 0x0100);
        assert_eq!(
            win32_input_bytes_with_sides(Key::Num2, Some(Key::Num2), Some('@'), true, Modifiers::CTRL | Modifiers::ALT, altgr),
            b"\x1b[50;3;64;1;9;1_"
        );
    }
}
