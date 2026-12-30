//! Native-voice trigger buttons for agent tabs (Antigravity, Claude Code) rendered in the
//! top tab bar beside the usage-limit icons. Sends the agent's own shortcut/slash command
//! into the active PTY (zero extra RAM, never overlaps terminal text).

use crate::i18n::{t, Key, Language};
use crate::terminal::bindings::{
    kitty_key_bytes, map_key, win32_input_bytes, win32_text_bytes, KeyAction, KeyEventKind,
};
use alacritty_terminal::term::TermMode;
use egui::{Color32, CornerRadius, Modifiers, Pos2, Rect, Shape, Stroke, Vec2};
use std::f32::consts::PI;

const ICON_STROKE: f32 = 1.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceAgent {
    Antigravity,
    Claude,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceCapabilities {
    pub record_prompt: bool,
    pub voice_chat: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceAction {
    RecordPrompt,
    VoiceChat,
}

impl VoiceAgent {
    pub fn from_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "antigravity" | "agy" => Some(Self::Antigravity),
            "claude" => Some(Self::Claude),
            _ => None,
        }
    }

    pub const fn capabilities(self) -> VoiceCapabilities {
        match self {
            Self::Antigravity => VoiceCapabilities {
                record_prompt: true,
                voice_chat: true,
            },
            Self::Claude => VoiceCapabilities {
                record_prompt: true,
                voice_chat: false,
            },
        }
    }

    pub const fn button_count(self) -> usize {
        let caps = self.capabilities();
        caps.record_prompt as usize + caps.voice_chat as usize
    }
}

/// Detect whether this pane runs a native-voice agent.
/// If the pane itself reports another agent (e.g. `opencode`), never fall back to the tab's agent.
pub fn detect_for_pane(
    session_agent: Option<&str>,
    tab_agent: Option<&str>,
    tab_detected: Option<&str>,
    allow_tab_fallback: bool,
) -> Option<VoiceAgent> {
    if let Some(name) = session_agent.map(str::trim).filter(|s| !s.is_empty()) {
        return VoiceAgent::from_name(name);
    }
    if !allow_tab_fallback {
        return None;
    }
    tab_agent
        .and_then(VoiceAgent::from_name)
        .or_else(|| tab_detected.and_then(VoiceAgent::from_name))
}

pub fn tooltip(agent: VoiceAgent, action: VoiceAction, lang: Language) -> &'static str {
    match (agent, action) {
        (VoiceAgent::Antigravity, VoiceAction::RecordPrompt) => t(lang, Key::VoiceRecordPrompt),
        (VoiceAgent::Antigravity, VoiceAction::VoiceChat) => t(lang, Key::VoiceChat),
        (VoiceAgent::Claude, VoiceAction::RecordPrompt) => t(lang, Key::VoiceInput),
        (VoiceAgent::Claude, VoiceAction::VoiceChat) => t(lang, Key::VoiceChat),
    }
}

fn legacy_key_bytes(key: egui::Key, mode: TermMode) -> Vec<u8> {
    match map_key(key, Modifiers::NONE, mode, true) {
        KeyAction::Bytes(bytes) => bytes,
        _ => Vec::new(),
    }
}

fn encode_key(key: egui::Key, win32_input_mode: bool, mode: TermMode) -> Vec<u8> {
    if win32_input_mode {
        let ch = (key == egui::Key::Enter).then_some('\r');
        let mut out = win32_input_bytes(key, None, ch, true, Modifiers::NONE);
        out.extend(win32_input_bytes(key, None, None, false, Modifiers::NONE));
        return out;
    }
    if mode.intersects(TermMode::KITTY_KEYBOARD_PROTOCOL) {
        let mut out = kitty_key_bytes(key, None, None, KeyEventKind::Press, Modifiers::NONE, mode)
            .unwrap_or_else(|| legacy_key_bytes(key, mode));
        if mode.contains(TermMode::REPORT_EVENT_TYPES) {
            if let Some(rel) =
                kitty_key_bytes(key, None, None, KeyEventKind::Release, Modifiers::NONE, mode)
            {
                out.extend(rel);
            }
        }
        return out;
    }
    legacy_key_bytes(key, mode)
}

fn encode_slash_command(cmd: &str, win32_input_mode: bool, mode: TermMode) -> Vec<u8> {
    let mut out = Vec::with_capacity(cmd.len() + 16);
    if win32_input_mode {
        for ch in cmd.chars() {
            out.extend(win32_text_bytes(ch, Modifiers::NONE));
        }
    } else {
        out.extend_from_slice(cmd.as_bytes());
    }
    out.extend(encode_key(egui::Key::Enter, win32_input_mode, mode));
    out
}

/// PTY bytes to send when the user clicks a voice button for `agent`.
pub fn action_bytes(
    agent: VoiceAgent,
    action: VoiceAction,
    win32_input_mode: bool,
    mode: TermMode,
) -> Vec<u8> {
    match (agent, action) {
        (VoiceAgent::Antigravity, VoiceAction::RecordPrompt) => {
            encode_key(egui::Key::F5, win32_input_mode, mode)
        }
        (VoiceAgent::Antigravity, VoiceAction::VoiceChat) => {
            encode_slash_command("/voice", win32_input_mode, mode)
        }
        (VoiceAgent::Claude, VoiceAction::RecordPrompt) => {
            encode_slash_command("/voice", win32_input_mode, mode)
        }
        (VoiceAgent::Claude, VoiceAction::VoiceChat) => Vec::new(),
    }
}

pub fn paint_mic_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(ICON_STROKE, color);
    let capsule = Rect::from_center_size(center + Vec2::new(0.0, -2.0), Vec2::new(5.0, 7.4));
    painter.rect_stroke(capsule, CornerRadius::same(3), stroke, egui::StrokeKind::Middle);

    // U-shaped cradle arc beneath the capsule (angles 0..=PI in screen coordinates).
    let cradle_center = center + Vec2::new(0.0, -0.5);
    let r = 4.2;
    let arc: Vec<Pos2> = (0..=8)
        .map(|i| {
            let a = PI * i as f32 / 8.0;
            cradle_center + Vec2::new(a.cos() * r, a.sin() * r)
        })
        .collect();
    painter.add(Shape::line(arc, stroke));

    let stem_top = Pos2::new(center.x, cradle_center.y + r);
    let stem_bot = Pos2::new(center.x, stem_top.y + 2.1);
    painter.line_segment([stem_top, stem_bot], stroke);
    painter.line_segment(
        [
            Pos2::new(center.x - 2.4, stem_bot.y),
            Pos2::new(center.x + 2.4, stem_bot.y),
        ],
        stroke,
    );
}

pub fn paint_headset_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(ICON_STROKE, color);
    let arch_center = center + Vec2::new(0.0, 0.2);
    let r = 4.8;
    // Top headband semicircle (angles PI..=2*PI in screen coordinates).
    let arch: Vec<Pos2> = (0..=10)
        .map(|i| {
            let a = PI + PI * i as f32 / 10.0;
            arch_center + Vec2::new(a.cos() * r, a.sin() * r)
        })
        .collect();
    painter.add(Shape::line(arch, stroke));

    let ear_l = Rect::from_center_size(
        Pos2::new(arch_center.x - r, arch_center.y + 1.3),
        Vec2::new(2.2, 4.0),
    );
    let ear_r = Rect::from_center_size(
        Pos2::new(arch_center.x + r, arch_center.y + 1.3),
        Vec2::new(2.2, 4.0),
    );
    painter.rect_stroke(ear_l, CornerRadius::same(1), stroke, egui::StrokeKind::Middle);
    painter.rect_stroke(ear_r, CornerRadius::same(1), stroke, egui::StrokeKind::Middle);

    // Boom microphone from right earcup down toward bottom-center.
    let boom = vec![
        Pos2::new(ear_r.center().x, ear_r.bottom()),
        Pos2::new(ear_r.center().x - 0.8, arch_center.y + 5.0),
        Pos2::new(center.x + 0.6, arch_center.y + 5.2),
    ];
    painter.add(Shape::line(boom, stroke));
    painter.circle_filled(Pos2::new(center.x + 0.2, arch_center.y + 5.2), 1.1, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_for_pane_handles_native_agents_splits_and_other_agents() {
        assert_eq!(
            detect_for_pane(Some("agy"), None, None, false),
            Some(VoiceAgent::Antigravity)
        );
        assert_eq!(
            detect_for_pane(Some("Antigravity"), None, None, false),
            Some(VoiceAgent::Antigravity)
        );
        assert_eq!(
            detect_for_pane(Some("claude"), None, None, false),
            Some(VoiceAgent::Claude)
        );
        assert_eq!(
            detect_for_pane(Some("opencode"), Some("Antigravity"), None, true),
            None
        );
        assert_eq!(
            detect_for_pane(None, Some("Antigravity"), None, true),
            Some(VoiceAgent::Antigravity)
        );
        assert_eq!(
            detect_for_pane(None, Some("Antigravity"), None, false),
            None
        );
        assert_eq!(
            detect_for_pane(None, Some("opencode"), None, true),
            None
        );

        assert_eq!(VoiceAgent::Antigravity.button_count(), 2);
        assert_eq!(VoiceAgent::Claude.button_count(), 1);
    }

    #[test]
    fn action_bytes_encodes_legacy_kitty_and_win32_modes() {
        assert_eq!(
            action_bytes(VoiceAgent::Antigravity, VoiceAction::RecordPrompt, false, TermMode::empty()),
            b"\x1b[15~"
        );
        assert_eq!(
            action_bytes(VoiceAgent::Antigravity, VoiceAction::VoiceChat, false, TermMode::empty()),
            b"/voice\r"
        );
        assert_eq!(
            action_bytes(VoiceAgent::Claude, VoiceAction::RecordPrompt, false, TermMode::empty()),
            b"/voice\r"
        );
        assert!(
            action_bytes(VoiceAgent::Claude, VoiceAction::VoiceChat, false, TermMode::empty()).is_empty()
        );

        let kitty_all = TermMode::REPORT_ALL_KEYS_AS_ESC | TermMode::REPORT_EVENT_TYPES;
        let f5_kitty = action_bytes(VoiceAgent::Antigravity, VoiceAction::RecordPrompt, false, kitty_all);
        assert_eq!(f5_kitty, b"\x1b[15~\x1b[15;1:3~");
        let voice_kitty = action_bytes(VoiceAgent::Antigravity, VoiceAction::VoiceChat, false, kitty_all);
        assert_eq!(voice_kitty, b"/voice\x1b[13u\x1b[13;1:3u");

        let f5_w32 = action_bytes(VoiceAgent::Antigravity, VoiceAction::RecordPrompt, true, kitty_all);
        assert_eq!(f5_w32, b"\x1b[116;63;0;1;0;1_\x1b[116;63;0;0;0;1_");
        let voice_w32 = action_bytes(VoiceAgent::Antigravity, VoiceAction::VoiceChat, true, TermMode::empty());
        assert!(voice_w32.ends_with(b"\x1b[13;28;13;1;0;1_\x1b[13;28;0;0;0;1_"));
    }
}
