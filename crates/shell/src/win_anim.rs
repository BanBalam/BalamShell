//! Smooth DWM thumbnail flight animation when minimizing or restoring windows from dock icons.
use smooth_core::{rect, Rect};
use smooth_motion::Spring;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Minimize,
    Restore,
}

#[derive(Clone, Copy, Debug)]
pub struct Flight {
    pub hwnd: isize,
    pub dir: Dir,
    /// Starting rectangle in overlay physical pixels.
    pub from: Rect,
    /// Ending rectangle in overlay physical pixels.
    pub to: Rect,
    pub monitor: isize,
    pub start: Instant,
    pub spring: Spring,
    pub duration: Duration,
}

/// Guardrails: skip animation when disabled, under reduced motion, for elevated (Admin) windows,
/// or for exclusive fullscreen / active games.
pub fn should_animate(enabled: bool, reduced: bool, elevated: bool, fullscreen: bool, game: bool) -> bool {
    enabled && !reduced && !elevated && !fullscreen && !game
}

impl Flight {
    pub fn new(hwnd: isize, dir: Dir, from: Rect, to: Rect, monitor: isize, spring: Spring) -> Self {
        let duration = match dir {
            Dir::Minimize => Duration::from_millis(210),
            Dir::Restore => Duration::from_millis(230),
        };
        Self { hwnd, dir, from, to, monitor, start: Instant::now(), spring, duration }
    }

    /// Samples interpolated `(rect, opacity, finished)` at `now`.
    pub fn sample(&self, now: Instant) -> (Rect, f32, bool) {
        let elapsed = now.saturating_duration_since(self.start);
        let done = elapsed >= self.duration;
        let t = elapsed.as_secs_f32();
        let norm = (t / self.duration.as_secs_f32().max(0.001)).clamp(0.0, 1.0);
        let p = if done { 1.0 } else { self.spring.sample(0.0, 0.0, 1.0, t).0.clamp(0.0, 1.06) };
        let lerp = |a: f32, b: f32| a + (b - a) * p;
        let w = lerp(self.from.w, self.to.w).max(8.0);
        let h = lerp(self.from.h, self.to.h).max(8.0);
        let cx = lerp(self.from.cx(), self.to.cx());
        let cy = lerp(self.from.cy(), self.to.cy());
        let r = rect((cx - w * 0.5).round(), (cy - h * 0.5).round(), w.round(), h.round());
        let opacity = match self.dir {
            Dir::Minimize => {
                if norm <= 0.62 {
                    1.0
                } else {
                    (1.0 - (norm - 0.62) / 0.38).clamp(0.0, 1.0)
                }
            }
            Dir::Restore => (0.20 + (norm / 0.25).min(1.0) * 0.80).clamp(0.0, 1.0),
        };
        (r, opacity, done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guardrails_skip_elevated_fullscreen_and_reduced_motion() {
        assert!(should_animate(true, false, false, false, false));
        assert!(!should_animate(false, false, false, false, false));
        assert!(!should_animate(true, true, false, false, false));
        assert!(!should_animate(true, false, true, false, false));
        assert!(!should_animate(true, false, false, true, false));
        assert!(!should_animate(true, false, false, false, true));
    }

    #[test]
    fn flight_interpolates_from_window_to_icon_without_inverting() {
        let t0 = Instant::now();
        let win = rect(100.0, 80.0, 1280.0, 720.0);
        let icon = rect(900.0, 1020.0, 36.0, 36.0);
        let f = Flight { hwnd: 42, dir: Dir::Minimize, from: win, to: icon, monitor: 1, start: t0, spring: Spring::new(20.0, 1.0), duration: Duration::from_millis(210) };
        let (r0, op0, done0) = f.sample(t0);
        assert_eq!((r0, op0, done0), (win, 1.0, false));
        let (rmid, opmid, done_mid) = f.sample(t0 + Duration::from_millis(100));
        assert!(!done_mid && rmid.w < win.w && rmid.w > icon.w && opmid > 0.0);
        let (rend, opend, done_end) = f.sample(t0 + Duration::from_millis(250));
        assert!(done_end && rend == icon && opend <= 0.01);

        let restore = Flight { dir: Dir::Restore, from: icon, to: win, spring: Spring::new(18.0, 0.78), duration: Duration::from_millis(230), ..f };
        let (rs0, ops0, _) = restore.sample(t0);
        assert!(rs0 == icon && (ops0 - 0.2).abs() < 0.02);
        let (rsend, opsend, done_restore) = restore.sample(t0 + Duration::from_millis(260));
        assert!(done_restore && rsend == win && (opsend - 1.0).abs() < 0.01);
    }
}
