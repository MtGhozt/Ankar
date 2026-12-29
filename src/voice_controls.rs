//! Floating native-voice trigger pill for agent panes (Antigravity, Claude Code).
//! Sends the agent's own keyboard shortcut or slash command into the PTY (zero extra RAM).

use crate::i18n::{t, Key, Language};
use crate::terminal::bindings::{
    kitty_key_bytes, map_key, win32_input_bytes, win32_text_bytes, KeyAction, KeyEventKind,
};
use crate::ui_theme;
use alacritty_terminal::term::TermMode;
use egui::{Color32, CornerRadius, CursorIcon, Modifiers, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use std::f32::consts::PI;

const PILL_H: f32 = 26.0;
const BTN_SIZE: f32 = 20.0;
const PAD: f32 = 3.0;
const GAP: f32 = 2.0;
const RIGHT_INSET: f32 = 10.0;
const BOTTOM_INSET: f32 = 28.0;
const ICON_STROKE: f32 = 1.35;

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoicePillLayout {
    pub rect: Rect,
    pub record_btn: Rect,
    pub voice_chat_btn: Option<Rect>,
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

/// Bottom-right floating pill geometry inside `pane`. Returns `None` when the pane is too small.
pub fn pill_layout(pane: Rect, agent: VoiceAgent) -> Option<VoicePillLayout> {
    if pane.width() < 180.0 || pane.height() < 80.0 {
        return None;
    }
    let caps = agent.capabilities();
    if !caps.record_prompt {
        return None;
    }
    let count = if caps.voice_chat { 2.0 } else { 1.0 };
    let width = PAD * 2.0 + BTN_SIZE * count + GAP * (count - 1.0);
    let top = (pane.bottom() - BOTTOM_INSET - PILL_H).max(pane.top() + 8.0);
    let left = (pane.right() - RIGHT_INSET - width).max(pane.left() + 8.0);
    let rect = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, PILL_H));
    let record_btn = Rect::from_min_size(
        Pos2::new(rect.left() + PAD, rect.top() + PAD),
        Vec2::splat(BTN_SIZE),
    );
    let voice_chat_btn = caps.voice_chat.then(|| {
        Rect::from_min_size(
            Pos2::new(record_btn.right() + GAP, rect.top() + PAD),
            Vec2::splat(BTN_SIZE),
        )
    });
    Some(VoicePillLayout {
        rect,
        record_btn,
        voice_chat_btn,
    })
}

fn paint_mic_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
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

fn paint_headset_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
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

/// Paint the floating voice pill in the foreground layer and return any clicked action.
pub fn paint_pill(
    ui: &Ui,
    pane: Rect,
    session_id: u64,
    agent: VoiceAgent,
    lang: Language,
) -> Option<VoiceAction> {
    let layout = pill_layout(pane, agent)?;
    let mut clicked = None;
    egui::Area::new(egui::Id::unique(("ankar_voice_pill", session_id)))
        .order(egui::Order::Foreground)
        .fixed_pos(layout.rect.min)
        .default_size(layout.rect.size())
        .interactable(true)
        .movable(false)
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(layout.rect.size(), Sense::hover());
            let shift = rect.min - layout.rect.min;
            let rec_rect = layout.record_btn.translate(shift);
            let painter = ui.painter();
            painter.rect_filled(
                rect,
                CornerRadius::same(ui_theme::RADIUS_PILL),
                ui_theme::BG.gamma_multiply(0.92),
            );
            painter.rect_stroke(
                rect,
                CornerRadius::same(ui_theme::RADIUS_PILL),
                Stroke::new(1.0, ui_theme::CHIP_BORDER),
                egui::StrokeKind::Inside,
            );

            let rec_tip = match agent {
                VoiceAgent::Antigravity => t(lang, Key::VoiceRecordPrompt),
                VoiceAgent::Claude => t(lang, Key::VoiceInput),
            };
            let rec_resp = ui
                .interact(
                    rec_rect,
                    egui::Id::unique(("voice_rec", session_id)),
                    Sense::click(),
                )
                .on_hover_text(rec_tip);
            if rec_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                painter.circle_filled(rec_rect.center(), BTN_SIZE * 0.5, ui_theme::SURFACE_SEL);
            }
            let rec_color = if rec_resp.hovered() {
                ui_theme::TEXT
            } else {
                ui_theme::TEXT_MUTED
            };
            paint_mic_icon(painter, rec_rect.center(), rec_color);
            if rec_resp.clicked() {
                clicked = Some(VoiceAction::RecordPrompt);
            }

            if let Some(chat_rect) = layout.voice_chat_btn.map(|r| r.translate(shift)) {
                let chat_resp = ui
                    .interact(
                        chat_rect,
                        egui::Id::unique(("voice_chat", session_id)),
                        Sense::click(),
                    )
                    .on_hover_text(t(lang, Key::VoiceChat));
                if chat_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    painter.circle_filled(chat_rect.center(), BTN_SIZE * 0.5, ui_theme::SURFACE_SEL);
                }
                let chat_color = if chat_resp.hovered() {
                    ui_theme::TEXT
                } else {
                    ui_theme::TEXT_MUTED
                };
                paint_headset_icon(painter, chat_rect.center(), chat_color);
                if chat_resp.clicked() {
                    clicked = Some(VoiceAction::VoiceChat);
                }
            }
        });
    clicked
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
        // Pane running another agent never falls back to tab_agent.
        assert_eq!(
            detect_for_pane(Some("opencode"), Some("Antigravity"), None, true),
            None
        );
        // Tab fallback works for launcher/command panes, not split plain-shell panes.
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

        assert_eq!(
            VoiceAgent::Antigravity.capabilities(),
            VoiceCapabilities {
                record_prompt: true,
                voice_chat: true,
            }
        );
        assert_eq!(
            VoiceAgent::Claude.capabilities(),
            VoiceCapabilities {
                record_prompt: true,
                voice_chat: false,
            }
        );
    }

    #[test]
    fn action_bytes_encodes_legacy_kitty_and_win32_modes() {
        // Legacy VT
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

        // Kitty REPORT_ALL_KEYS + REPORT_EVENT_TYPES
        let kitty_all = TermMode::REPORT_ALL_KEYS_AS_ESC | TermMode::REPORT_EVENT_TYPES;
        let f5_kitty = action_bytes(VoiceAgent::Antigravity, VoiceAction::RecordPrompt, false, kitty_all);
        assert_eq!(f5_kitty, b"\x1b[15~\x1b[15;1:3~");
        let voice_kitty = action_bytes(VoiceAgent::Antigravity, VoiceAction::VoiceChat, false, kitty_all);
        assert_eq!(voice_kitty, b"/voice\x1b[13u\x1b[13;1:3u");

        // win32-input-mode takes precedence
        let f5_w32 = action_bytes(VoiceAgent::Antigravity, VoiceAction::RecordPrompt, true, kitty_all);
        assert_eq!(f5_w32, b"\x1b[116;63;0;1;0;1_\x1b[116;63;0;0;0;1_");
        let voice_w32 = action_bytes(VoiceAgent::Antigravity, VoiceAction::VoiceChat, true, TermMode::empty());
        assert!(voice_w32.ends_with(b"\x1b[13;28;13;1;0;1_\x1b[13;28;0;0;0;1_"));
    }

    #[test]
    fn pill_layout_stays_inside_pane_and_hides_when_too_small() {
        let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::new(150.0, 200.0));
        assert!(pill_layout(tiny, VoiceAgent::Antigravity).is_none());
        let short = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 70.0));
        assert!(pill_layout(short, VoiceAgent::Antigravity).is_none());

        let pane = Rect::from_min_size(Pos2::new(20.0, 40.0), Vec2::new(600.0, 400.0));
        let agy = pill_layout(pane, VoiceAgent::Antigravity).unwrap();
        assert!(pane.contains_rect(agy.rect));
        assert!(agy.rect.contains_rect(agy.record_btn));
        let chat = agy.voice_chat_btn.unwrap();
        assert!(agy.rect.contains_rect(chat));
        assert!(chat.left() > agy.record_btn.right());

        let claude = pill_layout(pane, VoiceAgent::Claude).unwrap();
        assert!(pane.contains_rect(claude.rect));
        assert!(claude.voice_chat_btn.is_none());
        assert!(claude.rect.width() < agy.rect.width());
    }

    #[test]
    fn paint_pill_click_triggers_record_and_voice_chat_within_bounds() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 400.0));
        let layout = pill_layout(pane, VoiceAgent::Antigravity).unwrap();

        let click_at = |pos: Pos2| -> Option<VoiceAction> {
            let mut got = None;
            let frames = [
                vec![],
                vec![egui::Event::PointerMoved(pos)],
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
            ];
            for events in frames {
                let raw = egui::RawInput {
                    screen_rect: Some(pane),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    if let Some(a) = paint_pill(ui, pane, 42, VoiceAgent::Antigravity, Language::Es) {
                        got = Some(a);
                    }
                });
                out.textures_delta.clear();
            }
            got
        };

        assert_eq!(click_at(layout.record_btn.center()), Some(VoiceAction::RecordPrompt));
        assert_eq!(
            click_at(layout.voice_chat_btn.unwrap().center()),
            Some(VoiceAction::VoiceChat)
        );
    }
}
