//! Host-side terminal cursor blink (focus, idle, and repaint scheduling).

pub const BLINK_HALF_PERIOD_MS: u64 = 530;
const IDLE_SOLID_MS: u64 = 10_000;

/// Whether the cursor should be painted this frame, and when to repaint for the next phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorBlinkFrame {
    pub visible: bool,
    pub schedule_after_ms: Option<u64>,
}

/// Pure blink decision. `idle_ms` is time since the last key input or PTY output.
pub fn cursor_blink_frame(
    enabled: bool,
    term_blinking: bool,
    pane_active: bool,
    idle_ms: u64,
) -> CursorBlinkFrame {
    let animate = enabled && term_blinking && pane_active;
    if !animate || idle_ms >= IDLE_SOLID_MS {
        return CursorBlinkFrame {
            visible: true,
            schedule_after_ms: None,
        };
    }
    let period = BLINK_HALF_PERIOD_MS.saturating_mul(2);
    let phase = idle_ms % period;
    let visible = phase < BLINK_HALF_PERIOD_MS;
    let schedule_after_ms = if visible {
        BLINK_HALF_PERIOD_MS.saturating_sub(phase).max(1)
    } else {
        period.saturating_sub(phase).max(1)
    };
    CursorBlinkFrame {
        visible,
        schedule_after_ms: Some(schedule_after_ms),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_at_start_and_hidden_at_half_period() {
        let on = cursor_blink_frame(true, true, true, 0);
        assert!(on.visible);
        let off = cursor_blink_frame(true, true, true, BLINK_HALF_PERIOD_MS);
        assert!(!off.visible);
    }

    #[test]
    fn solid_after_idle_timeout() {
        let f = cursor_blink_frame(true, true, true, IDLE_SOLID_MS);
        assert!(f.visible);
        assert!(f.schedule_after_ms.is_none());
    }

    #[test]
    fn visible_again_after_activity_reset() {
        let f = cursor_blink_frame(true, true, true, 0);
        assert!(f.visible);
        assert!(f.schedule_after_ms.is_some());
    }
}