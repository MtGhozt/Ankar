//! App chords: defaults, config overrides, and the check that keeps them out of the PTY.

use crate::i18n::{t, Key as StrKey, Language};
use egui::{Key, Modifiers};
use std::collections::BTreeMap;

/// Rebindable actions. Mouse rows are listed but never stored as keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    NewSession,
    CloseTab,
    NextTab,
    PrevTab,
    JumpTab,
    JumpWaitingAgent,
    SplitRight,
    SplitDown,
    NextPane,
    PrevPane,
    TogglePaneZoom,
    CommandPalette,
    ScrollbackSearch,
    PrevCommand,
    NextCommand,
    CopyLastCommandOutput,
    HintMode,
    FilesSidebar,
    ToggleSidebar,
    FocusSessionSearch,
    OpenLink,
    AgentStats,
    Settings,
    PinActive,
    NewTabMenu,
    SaveWorkspace,
    ZoomIn,
    ZoomOut,
    ResetZoom,
}

impl Action {
    /// Holding the chord repeats the action; every other action runs once per press.
    pub fn repeats(self) -> bool {
        matches!(
            self,
            Action::NextTab
                | Action::PrevTab
                | Action::NextPane
                | Action::PrevPane
                | Action::PrevCommand
                | Action::NextCommand
                | Action::ZoomIn
                | Action::ZoomOut
        )
    }

    pub fn id(self) -> &'static str {
        match self {
            Action::NewSession => "new_session",
            Action::CloseTab => "close_tab",
            Action::NextTab => "next_tab",
            Action::PrevTab => "prev_tab",
            Action::JumpTab => "jump_tab",
            Action::JumpWaitingAgent => "jump_waiting_agent",
            Action::SplitRight => "split_right",
            Action::SplitDown => "split_down",
            Action::NextPane => "next_pane",
            Action::PrevPane => "prev_pane",
            Action::TogglePaneZoom => "toggle_pane_zoom",
            Action::CommandPalette => "command_palette",
            Action::ScrollbackSearch => "scrollback_search",
            Action::PrevCommand => "prev_command",
            Action::NextCommand => "next_command",
            Action::CopyLastCommandOutput => "copy_last_command_output",
            Action::HintMode => "hint_mode",
            Action::FilesSidebar => "files_sidebar",
            Action::ToggleSidebar => "toggle_sidebar",
            Action::FocusSessionSearch => "focus_session_search",
            Action::OpenLink => "open_link",
            Action::AgentStats => "agent_stats",
            Action::Settings => "settings",
            Action::PinActive => "pin_active",
            Action::NewTabMenu => "new_tab_menu",
            Action::SaveWorkspace => "save_workspace",
            Action::ZoomIn => "zoom_in",
            Action::ZoomOut => "zoom_out",
            Action::ResetZoom => "reset_zoom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Tabs,
    Nav,
    Views,
    Sessions,
}

impl Group {
    pub fn title(self, lang: Language) -> &'static str {
        match (self, lang) {
            (Group::Tabs, Language::En) => "Tabs & panes",
            (Group::Tabs, Language::Es) => "Pestañas y paneles",
            (Group::Nav, Language::En) => "Navigation",
            (Group::Nav, Language::Es) => "Navegación",
            (Group::Views, Language::En) => "Views",
            (Group::Views, Language::Es) => "Vistas",
            (Group::Sessions, Language::En) => "Sessions & zoom",
            (Group::Sessions, Language::Es) => "Sesiones y zoom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Keys,
    /// Modifiers apply to 1–9. The stored key is ignored.
    Digits,
    Mouse,
}

struct Def {
    action: Action,
    group: Group,
    label: StrKey,
    kind: Kind,
    /// Chords that match, including shift-aliases the old hard-coded check accepted.
    defaults: &'static [&'static str],
    /// Chips shown while the row is still on the default.
    shown: &'static [&'static str],
}

const DEFS: &[Def] = &[
    Def { action: Action::NewSession, group: Group::Tabs, label: StrKey::NewSession, kind: Kind::Keys, defaults: &["Ctrl+Shift+T"], shown: &["Ctrl+Shift+T"] },
    Def { action: Action::CloseTab, group: Group::Tabs, label: StrKey::CloseTab, kind: Kind::Keys, defaults: &["Ctrl+Shift+W"], shown: &["Ctrl+Shift+W"] },
    Def { action: Action::NextTab, group: Group::Tabs, label: StrKey::NextTab, kind: Kind::Keys, defaults: &["Ctrl+Tab"], shown: &["Ctrl+Tab"] },
    Def { action: Action::PrevTab, group: Group::Tabs, label: StrKey::PrevTab, kind: Kind::Keys, defaults: &["Ctrl+Shift+Tab"], shown: &["Ctrl+Shift+Tab"] },
    Def { action: Action::JumpTab, group: Group::Tabs, label: StrKey::JumpTab, kind: Kind::Digits, defaults: &["Ctrl+1"], shown: &["Ctrl+1"] },
    Def { action: Action::JumpWaitingAgent, group: Group::Tabs, label: StrKey::JumpWaitingAgent, kind: Kind::Keys, defaults: &["Ctrl+Shift+U"], shown: &["Ctrl+Shift+U"] },
    Def { action: Action::SplitRight, group: Group::Tabs, label: StrKey::SplitVertical, kind: Kind::Keys, defaults: &["Ctrl+Shift+D"], shown: &["Ctrl+Shift+D"] },
    Def { action: Action::SplitDown, group: Group::Tabs, label: StrKey::SplitHorizontal, kind: Kind::Keys, defaults: &["Ctrl+Shift+E"], shown: &["Ctrl+Shift+E"] },
    Def { action: Action::NextPane, group: Group::Tabs, label: StrKey::NextPane, kind: Kind::Keys, defaults: &["Alt+Right", "Alt+Down"], shown: &["Alt+Right", "Alt+Down"] },
    Def { action: Action::PrevPane, group: Group::Tabs, label: StrKey::PrevPane, kind: Kind::Keys, defaults: &["Alt+Left", "Alt+Up"], shown: &["Alt+Left", "Alt+Up"] },
    Def { action: Action::TogglePaneZoom, group: Group::Tabs, label: StrKey::TogglePaneZoom, kind: Kind::Keys, defaults: &["Ctrl+Shift+Z"], shown: &["Ctrl+Shift+Z"] },
    Def { action: Action::AgentStats, group: Group::Views, label: StrKey::AgentUsageStats, kind: Kind::Keys, defaults: &["Ctrl+Shift+I"], shown: &["Ctrl+Shift+I"] },
    Def { action: Action::Settings, group: Group::Views, label: StrKey::Settings, kind: Kind::Keys, defaults: &["Ctrl+,"], shown: &["Ctrl+,"] },
    Def { action: Action::CommandPalette, group: Group::Nav, label: StrKey::CommandPalette, kind: Kind::Keys, defaults: &["Ctrl+K", "Ctrl+Shift+K"], shown: &["Ctrl+K", "Ctrl+Shift+K"] },
    Def { action: Action::ScrollbackSearch, group: Group::Nav, label: StrKey::ScrollbackSearch, kind: Kind::Keys, defaults: &["Ctrl+Shift+F"], shown: &["Ctrl+Shift+F"] },
    Def { action: Action::PrevCommand, group: Group::Nav, label: StrKey::PrevCommand, kind: Kind::Keys, defaults: &["Ctrl+Shift+Up"], shown: &["Ctrl+Shift+Up"] },
    Def { action: Action::NextCommand, group: Group::Nav, label: StrKey::NextCommand, kind: Kind::Keys, defaults: &["Ctrl+Shift+Down"], shown: &["Ctrl+Shift+Down"] },
    Def { action: Action::CopyLastCommandOutput, group: Group::Nav, label: StrKey::CopyLastCommandOutput, kind: Kind::Keys, defaults: &[], shown: &[] },
    Def { action: Action::HintMode, group: Group::Nav, label: StrKey::HintMode, kind: Kind::Keys, defaults: &["Ctrl+Shift+Space"], shown: &["Ctrl+Shift+Space"] },
    Def { action: Action::FilesSidebar, group: Group::Nav, label: StrKey::FilesSidebar, kind: Kind::Keys, defaults: &["Ctrl+Shift+O"], shown: &["Ctrl+Shift+O"] },
    Def { action: Action::ToggleSidebar, group: Group::Nav, label: StrKey::ToggleSidebar, kind: Kind::Keys, defaults: &["Ctrl+Shift+B"], shown: &["Ctrl+Shift+B"] },
    Def { action: Action::FocusSessionSearch, group: Group::Nav, label: StrKey::FocusSessionSearch, kind: Kind::Keys, defaults: &["Ctrl+Shift+L"], shown: &["Ctrl+Shift+L"] },
    Def { action: Action::OpenLink, group: Group::Nav, label: StrKey::OpenLink, kind: Kind::Mouse, defaults: &[], shown: &[] },
    Def { action: Action::PinActive, group: Group::Sessions, label: StrKey::PinActive, kind: Kind::Keys, defaults: &["Ctrl+Shift+P"], shown: &["Ctrl+Shift+P"] },
    Def { action: Action::NewTabMenu, group: Group::Sessions, label: StrKey::NewTabMenu, kind: Kind::Keys, defaults: &["Ctrl+Shift+N"], shown: &["Ctrl+Shift+N"] },
    Def { action: Action::SaveWorkspace, group: Group::Sessions, label: StrKey::SaveWorkspace, kind: Kind::Keys, defaults: &["Ctrl+Shift+S"], shown: &["Ctrl+Shift+S"] },
    Def { action: Action::ZoomIn, group: Group::Sessions, label: StrKey::ZoomIn, kind: Kind::Keys, defaults: &["Ctrl+=", "Ctrl+Plus", "Ctrl+Shift+=", "Ctrl+Shift+Plus"], shown: &["Ctrl+="] },
    Def { action: Action::ZoomOut, group: Group::Sessions, label: StrKey::ZoomOut, kind: Kind::Keys, defaults: &["Ctrl+-", "Ctrl+Shift+-"], shown: &["Ctrl+-"] },
    Def { action: Action::ResetZoom, group: Group::Sessions, label: StrKey::ResetZoom, kind: Kind::Keys, defaults: &["Ctrl+0", "Ctrl+Shift+0"], shown: &["Ctrl+0"] },
];

pub const ROW_COUNT: usize = DEFS.len();

pub struct Binding {
    pub action: Action,
    pub group: Group,
    pub rebindable: bool,
    pub custom: bool,
    pub chips: Vec<Vec<String>>,
    kind: Kind,
    chords: Vec<Chord>,
}

pub struct Keymap {
    rows: Vec<Binding>,
}

pub fn label(action: Action, lang: Language) -> String {
    if action == Action::OpenLink {
        return match lang {
            Language::En => "Open link".into(),
            Language::Es => "Abrir enlace".into(),
        };
    }
    let key = DEFS.iter().find(|d| d.action == action).map(|d| d.label).unwrap_or(StrKey::Settings);
    t(lang, key).into()
}

/// `overrides` stores only changed rows (`action id` → chord strings). Missing key = default.
pub fn keymap(overrides: &BTreeMap<String, Vec<String>>) -> Keymap {
    let rows = DEFS.iter().map(|def| resolve(def, overrides)).collect();
    Keymap { rows }
}

fn resolve(def: &Def, overrides: &BTreeMap<String, Vec<String>>) -> Binding {
    let custom = overrides.contains_key(def.action.id());
    let chords = if def.kind == Kind::Mouse {
        Vec::new()
    } else if let Some(list) = overrides.get(def.action.id()) {
        list.iter().filter_map(|s| parse_chord(s)).collect()
    } else {
        def.defaults.iter().filter_map(|s| parse_chord(s)).collect()
    };
    let chips = if def.kind == Kind::Mouse {
        vec![vec!["Ctrl".into(), "Click".into()]]
    } else if def.kind == Kind::Digits {
        let mods = chords.first().copied().unwrap_or(Chord { ctrl: true, shift: false, alt: false, key: Key::Num1 });
        vec![mod_chips(mods, "1 .. 9")]
    } else if custom {
        chords.iter().map(|c| chord_chips(*c)).collect()
    } else {
        def.shown.iter().filter_map(|s| parse_chord(s).map(chord_chips)).collect()
    };
    Binding {
        action: def.action,
        group: def.group,
        rebindable: def.kind != Kind::Mouse,
        custom,
        chips,
        kind: def.kind,
        chords,
    }
}

pub fn is_altgr_suppress(modifiers: Modifiers) -> bool {
    crate::terminal::bindings::is_windows_altgr_active(modifiers)
}

#[cfg(test)]
fn is_altgr_suppress_with(modifiers: Modifiers, right_alt_down: bool) -> bool {
    modifiers.ctrl && modifiers.alt && right_alt_down
}

impl Keymap {
    pub fn rows(&self) -> &[Binding] {
        &self.rows
    }

    pub fn is_app_chord(&self, modifiers: Modifiers, key: Key, pressed: bool, dump: bool) -> bool {
        if !pressed || is_altgr_suppress(modifiers) {
            return false;
        }
        if dump && key == Key::G && mods_match(&Chord { ctrl: true, shift: true, alt: false, key: Key::G }, &modifiers) {
            return true;
        }
        self.owner(modifiers, key).is_some()
    }

    /// First chord this frame that belongs to the map. The event is removed; key repeats of
    /// one-shot actions are removed without returning them.
    pub fn poll(&self, i: &mut egui::InputState) -> Option<(Action, Key)> {
        'scan: loop {
            for row in &self.rows {
                if let Some((key, repeat)) = self.consume_event(i, row.action) {
                    if repeat && !row.action.repeats() {
                        continue 'scan;
                    }
                    return Some((row.action, key));
                }
            }
            return None;
        }
    }

    /// Removes one chord for `action` if it is in this frame.
    pub fn consume(&self, i: &mut egui::InputState, action: Action) -> Option<Key> {
        self.consume_event(i, action)
            .filter(|(_, repeat)| !repeat || action.repeats())
            .map(|(key, _)| key)
    }

    fn consume_event(&self, i: &mut egui::InputState, action: Action) -> Option<(Key, bool)> {
        let row = self.rows.iter().find(|r| r.action == action)?;
        match row.kind {
            Kind::Mouse => None,
            Kind::Digits => {
                let template = *row.chords.first()?;
                (1..=9).find_map(|n| {
                    let key = digit_key(n);
                    let chord = Chord { key, ..template };
                    consume_chord_event(i, chord.egui(), key).map(|repeat| (key, repeat))
                })
            }
            Kind::Keys => row.chords.iter().find_map(|chord| {
                consume_chord_event(i, chord.egui(), chord.key).map(|repeat| (chord.key, repeat))
            }),
        }
    }

    /// `None` when `chord` is free or already belongs to `action`.
    pub fn conflict(&self, action: Action, chord: Chord) -> Option<Action> {
        for candidate in expand(action, chord) {
            if let Some(owner) = self.owner_chord(candidate) {
                if owner != action {
                    return Some(owner);
                }
            }
        }
        None
    }

    fn owner(&self, modifiers: Modifiers, key: Key) -> Option<Action> {
        if is_altgr_suppress(modifiers) {
            return None;
        }
        self.rows.iter().find_map(|row| row.hit(modifiers, key).then_some(row.action))
    }

    fn owner_chord(&self, chord: Chord) -> Option<Action> {
        let mods = chord.egui();
        self.owner(mods, chord.key)
    }
}

impl Binding {
    pub fn shortcut_label(&self) -> String {
        self.chips
            .iter()
            .map(|c| c.join("+"))
            .collect::<Vec<_>>()
            .join(" / ")
    }

    fn hit(&self, modifiers: Modifiers, key: Key) -> bool {
        match self.kind {
            Kind::Mouse => false,
            Kind::Digits => {
                let Some(template) = self.chords.first() else { return false };
                key_digit(key).is_some() && mods_match(&Chord { key, ..*template }, &modifiers)
            }
            Kind::Keys => self.chords.iter().any(|c| c.key == key && mods_match(c, &modifiers)),
        }
    }
}

/// shortcut: jump-to-tab rebind keeps keys 1–9 and takes modifiers from the pressed chord.
pub fn store_rebind(action: Action, chord: Chord) -> Vec<String> {
    if action == Action::JumpTab {
        vec![format_chord(&Chord { key: Key::Num1, ..chord })]
    } else {
        vec![format_chord(&chord)]
    }
}

fn expand(action: Action, chord: Chord) -> Vec<Chord> {
    if action == Action::JumpTab {
        (1..=9).map(|n| Chord { key: digit_key(n), ..chord }).collect()
    } else {
        vec![chord]
    }
}

pub fn parse_chord(s: &str) -> Option<Chord> {
    let parts: Vec<&str> = s.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    let mut key = None;
    for (i, part) in parts.iter().enumerate() {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmd" | "command" => ctrl = true,
            "shift" => shift = true,
            "alt" => alt = true,
            _ => {
                if i + 1 != parts.len() {
                    return None;
                }
                key = Key::from_name(part);
            }
        }
    }
    Some(Chord { ctrl, shift, alt, key: key? })
}

pub fn format_chord(c: &Chord) -> String {
    let mut parts = Vec::new();
    if c.ctrl {
        parts.push("Ctrl");
    }
    if c.shift {
        parts.push("Shift");
    }
    if c.alt {
        parts.push("Alt");
    }
    parts.push(key_token(c.key));
    parts.join("+")
}

fn key_token(key: Key) -> &'static str {
    match key {
        Key::Comma => ",",
        Key::Equals => "=",
        Key::Plus => "Plus",
        Key::Minus => "-",
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        other => other.name(),
    }
}

fn key_chip(key: Key) -> &'static str {
    match key {
        Key::ArrowLeft => "←",
        Key::ArrowRight => "→",
        Key::ArrowUp => "↑",
        Key::ArrowDown => "↓",
        Key::Plus => "+",
        other => key_token(other),
    }
}

fn chord_chips(c: Chord) -> Vec<String> {
    mod_chips(c, key_chip(c.key))
}

fn mod_chips(c: Chord, key: &str) -> Vec<String> {
    let mut parts = Vec::new();
    if c.ctrl {
        parts.push("Ctrl".into());
    }
    if c.shift {
        parts.push("Shift".into());
    }
    if c.alt {
        parts.push("Alt".into());
    }
    parts.push(key.into());
    parts
}

fn mods_match(chord: &Chord, m: &Modifiers) -> bool {
    let ctrl = m.ctrl || m.command || m.mac_cmd;
    ctrl == chord.ctrl && m.shift == chord.shift && m.alt == chord.alt
}

impl Chord {
    fn egui(self) -> Modifiers {
        Modifiers {
            alt: self.alt,
            shift: self.shift,
            command: self.ctrl,
            ..Default::default()
        }
    }
}

pub fn digit(key: Key) -> Option<u8> {
    key_digit(key)
}

fn key_digit(key: Key) -> Option<u8> {
    match key {
        Key::Num1 => Some(1),
        Key::Num2 => Some(2),
        Key::Num3 => Some(3),
        Key::Num4 => Some(4),
        Key::Num5 => Some(5),
        Key::Num6 => Some(6),
        Key::Num7 => Some(7),
        Key::Num8 => Some(8),
        Key::Num9 => Some(9),
        _ => None,
    }
}

fn digit_key(n: u8) -> Key {
    match n {
        1 => Key::Num1,
        2 => Key::Num2,
        3 => Key::Num3,
        4 => Key::Num4,
        5 => Key::Num5,
        6 => Key::Num6,
        7 => Key::Num7,
        8 => Key::Num8,
        _ => Key::Num9,
    }
}

/// Like [`egui::InputState::consume_key`], but also matches by physical key.
pub fn consume_chord(i: &mut egui::InputState, mods: Modifiers, key: Key) -> bool {
    consume_chord_event(i, mods, key).is_some()
}

/// `Some(true)` when every press of the chord this frame was a key repeat.
fn consume_chord_event(i: &mut egui::InputState, mods: Modifiers, key: Key) -> Option<bool> {
    let mut repeat_only = None;
    i.events.retain(|e| {
        let egui::Event::Key { key: logical, physical_key, pressed: true, repeat, modifiers } = e
        else {
            return true;
        };
        let hit = !is_altgr_suppress(*modifiers)
            && (*logical == key || *physical_key == Some(key))
            && modifiers.matches_logically(mods);
        if hit {
            repeat_only = Some(repeat_only.unwrap_or(true) && *repeat);
        }
        !hit
    });
    repeat_only
}

/// The next non-modifier key, consumed. Escape is left for the caller.
pub fn take_chord(i: &mut egui::InputState) -> Option<Chord> {
    let found = i.events.iter().find_map(|e| match e {
        egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. }
            if *key != Key::Escape && !is_modifier(*key) =>
        {
            Some((*key, *modifiers))
        }
        _ => None,
    })?;
    let chord = Chord {
        ctrl: found.1.ctrl || found.1.command || found.1.mac_cmd,
        shift: found.1.shift,
        alt: found.1.alt,
        key: found.0,
    };
    if consume_chord(i, chord.egui(), chord.key) {
        Some(chord)
    } else {
        None
    }
}

fn is_modifier(key: Key) -> bool {
    crate::terminal::bindings::is_modifier_key(key)
        || matches!(key.name(), "Control" | "Shift" | "Alt" | "Meta" | "Ctrl")
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Context;

    fn mods(ctrl: bool, shift: bool, alt: bool) -> Modifiers {
        Modifiers {
            ctrl,
            shift,
            alt,
            command: ctrl,
            ..Default::default()
        }
    }

    fn press(map: &Keymap, modifiers: Modifiers, key: Key) -> Option<Action> {
        poll_once(map, modifiers, key, false).0
    }

    /// Polls one key press (held from a previous frame when `repeat`); returns the action and
    /// whether the event is gone afterwards. egui derives `repeat` from its own key-down state.
    fn poll_once(map: &Keymap, modifiers: Modifiers, key: Key, repeat: bool) -> (Option<Action>, bool) {
        let ev = egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat,
            modifiers,
        };
        let ctx = Context::default();
        let frames = if repeat { 2 } else { 1 };
        let mut got = (None, false);
        for _ in 0..frames {
            ctx.begin_pass(egui::RawInput { events: vec![ev.clone()], ..Default::default() });
            ctx.input_mut(|i| {
                got.0 = map.poll(i).map(|(a, _)| a);
                got.1 = i.events.is_empty();
            });
            let mut out = ctx.end_pass();
            out.textures_delta.clear();
        }
        got
    }

    #[test]
    fn held_one_shot_chords_are_consumed_without_repeating() {
        let map = keymap(&BTreeMap::new());
        let cs = mods(true, true, false);
        assert_eq!(poll_once(&map, cs, Key::T, true), (None, true), "new tab repeat");
        assert_eq!(poll_once(&map, cs, Key::W, true), (None, true), "close tab repeat");
        assert_eq!(poll_once(&map, cs, Key::U, true), (None, true), "jump waiting agent repeat");
        assert_eq!(poll_once(&map, cs, Key::Space, true), (None, true), "hint mode repeat");
        assert_eq!(poll_once(&map, cs, Key::Space, false).0, Some(Action::HintMode));
        assert_eq!(poll_once(&map, cs, Key::T, false).0, Some(Action::NewSession));
        let ctrl = mods(true, false, false);
        assert_eq!(poll_once(&map, ctrl, Key::Tab, true), (Some(Action::NextTab), true));
    }

    #[test]
    fn chord_parse_format_round_trip() {
        for s in ["Ctrl+Shift+T", "Ctrl+Shift+U", "Ctrl+Shift+Space", "Ctrl+Tab", "Ctrl+Shift+Tab", "Alt+Right", "Alt+Down", "Ctrl+,", "Ctrl+=", "Ctrl+-", "Ctrl+0", "Ctrl+K", "Ctrl+Plus", "Shift+Ctrl+T"] {
            let c = parse_chord(s).unwrap_or_else(|| panic!("parse {s}"));
            let back = format_chord(&c);
            assert_eq!(parse_chord(&back), Some(c), "{s} -> {back}");
            if !s.starts_with("Shift+") {
                assert_eq!(back, s);
            } else {
                assert_eq!(back, "Ctrl+Shift+T");
            }
        }
    }

    #[test]
    fn conflict_names_the_other_action() {
        let map = keymap(&BTreeMap::new());
        let chord = parse_chord("Ctrl+Shift+T").unwrap();
        assert_eq!(map.conflict(Action::CloseTab, chord), Some(Action::NewSession));
        assert_eq!(map.conflict(Action::NewSession, chord), None);
        let digit = parse_chord("Ctrl+1").unwrap();
        assert_eq!(map.conflict(Action::CloseTab, digit), Some(Action::JumpTab));
        let jump = parse_chord("Ctrl+Shift+U").unwrap();
        assert_eq!(map.conflict(Action::JumpWaitingAgent, jump), None);
        assert!(map.is_app_chord(mods(true, true, false), Key::U, true, false));
        assert_eq!(press(&map, mods(true, true, false), Key::U), Some(Action::JumpWaitingAgent));
        let hints = parse_chord("Ctrl+Shift+Space").unwrap();
        assert_eq!(map.conflict(Action::HintMode, hints), None);
        assert!(map.is_app_chord(mods(true, true, false), Key::Space, true, false));
        assert_eq!(press(&map, mods(true, true, false), Key::Space), Some(Action::HintMode));
        let prev_cmd = parse_chord("Ctrl+Shift+Up").unwrap();
        let next_cmd = parse_chord("Ctrl+Shift+Down").unwrap();
        assert_eq!(map.conflict(Action::PrevCommand, prev_cmd), None);
        assert_eq!(map.conflict(Action::NextCommand, next_cmd), None);
        assert_eq!(poll_once(&map, mods(true, true, false), Key::ArrowUp, true), (Some(Action::PrevCommand), true));
        assert_eq!(poll_once(&map, mods(true, true, false), Key::ArrowDown, true), (Some(Action::NextCommand), true));
        assert!(is_altgr_suppress_with(mods(true, false, true), true));
        assert!(!is_altgr_suppress_with(mods(true, false, true), false));
    }

    #[test]
    fn rebind_takes_effect_and_the_old_default_is_not_captured() {
        let mut over = BTreeMap::new();
        over.insert(Action::NewSession.id().into(), vec!["Ctrl+Shift+Y".into()]);
        let map = keymap(&over);
        let cs = mods(true, true, false);
        assert_eq!(press(&map, cs, Key::Y), Some(Action::NewSession));
        assert_eq!(press(&map, cs, Key::T), None);
        assert!(map.is_app_chord(cs, Key::Y, true, false));
        assert!(!map.is_app_chord(cs, Key::T, true, false), "old default must reach the PTY");
        assert!(!map.is_app_chord(Modifiers::NONE, Key::K, true, false));
    }

    #[test]
    fn take_chord_ignores_left_right_modifier_keys() {
        for key in [
            Key::ControlLeft,
            Key::ControlRight,
            Key::ShiftLeft,
            Key::ShiftRight,
            Key::AltLeft,
            Key::AltRight,
            Key::SuperLeft,
            Key::SuperRight,
        ] {
            let ctx = Context::default();
            let ev = egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers: mods(true, false, false),
            };
            ctx.begin_pass(egui::RawInput { events: vec![ev], ..Default::default() });
            let got = ctx.input_mut(take_chord);
            let mut out = ctx.end_pass();
            out.textures_delta.clear();
            assert_eq!(got, None, "{key:?} must not be captured as a shortcut");
        }
        let ctx = Context::default();
        let ev = egui::Event::Key {
            key: Key::Y,
            physical_key: Some(Key::Y),
            pressed: true,
            repeat: false,
            modifiers: mods(true, true, false),
        };
        ctx.begin_pass(egui::RawInput { events: vec![ev], ..Default::default() });
        let got = ctx.input_mut(take_chord);
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
        assert_eq!(got, Some(Chord { ctrl: true, shift: true, alt: false, key: Key::Y }));
    }
}
