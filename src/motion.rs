//! Easing for short UI motion. Callers request a repaint only while `sample` says it is still running.

use egui::{Rect, Ui};
use std::sync::atomic::{AtomicBool, Ordering};

static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);

pub fn set_reduced_motion(reduced: bool) {
    REDUCED_MOTION.store(reduced, Ordering::Relaxed);
}

pub fn reduced_motion() -> bool {
    REDUCED_MOTION.load(Ordering::Relaxed)
}

/// Cubic ease-out: fast start, soft landing. `t` is clamped to 0..1.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Cubic ease-in-out. Symmetric (`f(1 - t) = 1 - f(t)`), so a reversed morph retraces itself.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (2.0 - 2.0 * t).powi(3) * 0.5
    }
}

/// Linear 0..1 and whether the span is still in progress.
pub fn unit(elapsed: f32, duration: f32) -> (f32, bool) {
    if duration <= f32::EPSILON {
        return (1.0, false);
    }
    let p = (elapsed / duration).clamp(0.0, 1.0);
    (p, p < 1.0)
}

/// Eased 0..1. `running` is false once `elapsed` reaches `duration`.
pub fn sample(elapsed: f32, duration: f32) -> (f32, bool) {
    sample_with(elapsed, duration, reduced_motion())
}

/// `sample` with the reduced-motion flag passed in, so tests do not touch the global.
pub fn sample_with(elapsed: f32, duration: f32, reduced: bool) -> (f32, bool) {
    if reduced {
        return (1.0, false);
    }
    let (p, running) = unit(elapsed, duration);
    (ease_out_cubic(p), running)
}

pub fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// Width (or any scalar) moving from `from` to `to`.
pub fn slide(from: f32, to: f32, elapsed: f32, duration: f32) -> (f32, bool) {
    let (e, running) = sample(elapsed, duration);
    (lerp(from, to, e), running && (from - to).abs() > 0.001)
}

/// Agent launch overlay: visible until the PTY has printed or `age_secs` hits 10.
pub fn loader_visible(saw_output: bool, age_secs: f32) -> bool {
    !saw_output && age_secs < 10.0
}

/// Sequential dot brightness, 0.2..1. `index` walks ahead of the others.
pub fn dot_pulse(time_secs: f32, index: usize, count: usize) -> f32 {
    if reduced_motion() {
        return 1.0;
    }
    let n = count.max(1) as f32;
    let cycle = (time_secs * 1.6 + index as f32 / n).rem_euclid(1.0);
    let tri = 1.0 - (cycle * 2.0 - 1.0).abs();
    0.2 + 0.8 * ease_out_cubic(tri)
}

/// Slide-in then fade-out. `animating` is false during the hold, so the caller can sleep until the fade.
pub struct ToastMotion {
    /// 0 off the trailing edge, 1 at the resting place.
    pub slide: f32,
    pub alpha: f32,
    pub animating: bool,
    /// Seconds until the fade-out, when the toast is holding still.
    pub hold_for: f32,
}

pub fn toast_motion(age: f32, total: f32, edge: f32) -> Option<ToastMotion> {
    if reduced_motion() {
        if age >= total || total <= f32::EPSILON {
            return None;
        }
        return Some(ToastMotion {
            slide: 1.0,
            alpha: 1.0,
            animating: false,
            hold_for: (total - age).max(0.0),
        });
    }
    if total <= f32::EPSILON || age >= total {
        return None;
    }
    let edge = edge.clamp(0.001, total * 0.5);
    let (slide, sliding) = sample(age, edge);
    let fade_at = total - edge;
    let fading = age >= fade_at;
    let (fade, fade_running) = if fading {
        sample(age - fade_at, edge)
    } else {
        (0.0, false)
    };
    Some(ToastMotion {
        slide,
        alpha: slide * (1.0 - fade),
        animating: sliding || fade_running,
        hold_for: if fading { 0.0 } else { (fade_at - age).max(0.0) },
    })
}

#[derive(Clone, Copy)]
struct SegAnim {
    from: f32,
    to: f32,
    start: f64,
}

#[derive(Clone, Copy)]
struct OpenAnim {
    open: bool,
    start: f64,
    from: f32,
}

/// 0..1 for a collapsing section. The first time a value is seen it is already settled.
/// A repaint is requested only while the value is moving.
pub fn open_amount(ui: &Ui, id: egui::Id, open: bool) -> f32 {
    let now = ui.input(|i| i.time);
    let target = if open { 1.0 } else { 0.0 };
    let Some(mut anim) = ui.data(|d| d.get_temp::<OpenAnim>(id)) else {
        ui.data_mut(|d| {
            d.insert_temp(
                id,
                OpenAnim {
                    open,
                    start: now,
                    from: target,
                },
            )
        });
        return target;
    };
    if anim.open != open {
        let (e, _) = sample((now - anim.start) as f32, 0.20);
        anim.from = lerp(anim.from, if anim.open { 1.0 } else { 0.0 }, e);
        anim.open = open;
        anim.start = now;
        ui.data_mut(|d| d.insert_temp(id, anim));
        ui.ctx().request_repaint();
        return anim.from;
    }
    let (e, running) = sample((now - anim.start) as f32, 0.20);
    if (anim.from - target).abs() > 0.001 && running {
        ui.ctx().request_repaint();
    }
    lerp(anim.from, target, e)
}

/// Float index of the sliding selected segment. Settled positions do not repaint.
pub fn seg_pos(ui: &Ui, id: egui::Id, selected: usize) -> f32 {
    let now = ui.input(|i| i.time);
    let target = selected as f32;
    let Some(mut anim) = ui.data(|d| d.get_temp::<SegAnim>(id)) else {
        ui.data_mut(|d| {
            d.insert_temp(
                id,
                SegAnim {
                    from: target,
                    to: target,
                    start: now,
                },
            )
        });
        return target;
    };
    if (anim.to - target).abs() > 0.01 {
        let (e, _) = sample((now - anim.start) as f32, 0.18);
        anim.from = lerp(anim.from, anim.to, e);
        anim.to = target;
        anim.start = now;
        ui.data_mut(|d| d.insert_temp(id, anim));
    }
    let (e, running) = sample((now - anim.start) as f32, 0.18);
    if (anim.from - anim.to).abs() > 0.01 && running {
        ui.ctx().request_repaint();
    }
    lerp(anim.from, anim.to, e)
}

pub fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(a.min + (b.min - a.min) * t, a.max + (b.max - a.max) * t)
}

/// Sliding thumb over segment rects; `pos` is a float segment index.
pub fn thumb_rect(segs: &[Rect], pos: f32) -> Rect {
    if segs.is_empty() {
        return Rect::NOTHING;
    }
    let max = segs.len() - 1;
    let pos = pos.clamp(0.0, max as f32);
    let i = (pos.floor() as usize).min(max);
    let j = (i + 1).min(max);
    let t = if i == j { 0.0 } else { pos - i as f32 };
    lerp_rect(segs[i].shrink(1.0), segs[j].shrink(1.0), t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_is_ahead_of_linear_then_lands() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.5);
        assert!(ease_out_cubic(-1.0) == 0.0);
        assert!(ease_out_cubic(2.0) == 1.0);
    }

    #[test]
    fn sample_and_slide_stop_at_the_end() {
        let (v, running) = sample(0.0, 0.18);
        assert_eq!(v, 0.0);
        assert!(running);
        let (v, running) = sample(0.18, 0.18);
        assert_eq!(v, 1.0);
        assert!(!running);
        let (w, running) = slide(0.0, 200.0, 0.20, 0.20);
        assert_eq!(w, 200.0);
        assert!(!running);
        let (w, running) = slide(10.0, 10.0, 0.0, 0.20);
        assert_eq!(w, 10.0);
        assert!(!running, "a settled value does not keep animating");
        assert_eq!(sample_with(0.0, 0.18, true), (1.0, false), "reduced motion snaps");
    }

    #[test]
    fn loader_and_toast_are_quiet_when_idle() {
        assert!(loader_visible(false, 0.0));
        assert!(loader_visible(false, 9.9));
        assert!(!loader_visible(true, 0.2));
        assert!(!loader_visible(false, 10.0));
        let hold = toast_motion(0.5, 1.0, 0.18).unwrap();
        assert!(!hold.animating, "the hold between slide and fade does not need frames");
        assert!(hold.hold_for > 0.0);
        assert!(hold.alpha > 0.9);
        assert!(toast_motion(0.02, 1.0, 0.18).unwrap().animating);
        assert!(toast_motion(0.95, 1.0, 0.18).unwrap().animating);
        assert!(toast_motion(1.0, 1.0, 0.18).is_none());
        assert_ne!(dot_pulse(0.0, 0, 5), dot_pulse(0.0, 2, 5));
    }
}
