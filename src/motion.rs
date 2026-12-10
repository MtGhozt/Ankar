//! Easing for short UI motion. Callers request a repaint only while `sample` says it is still running.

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
    if reduced_motion() {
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
