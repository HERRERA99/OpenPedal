//! Pedal practice (`docs/practice.md`): a rolling trace of the throttle and
//! brake, and a brake-target drill that measures each press.
//!
//! Pure logic: the controller feeds it the final pedal outputs (`0..=1`)
//! with a time in seconds, and draws what it returns.

use std::collections::VecDeque;
use std::fmt::Write as _;

/// Seconds of history shown in the trace.
pub const TRACE_SECS: f32 = 6.0;
/// Brake output that starts an attempt.
pub const START_LEVEL: f32 = 0.05;
/// Brake output under which an attempt ends (hysteresis below the start).
pub const END_LEVEL: f32 = 0.03;
/// Presses shorter than this are ignored (taps, noise).
pub const MIN_ATTEMPT_SECS: f32 = 0.15;
/// Attempts kept for the statistics.
pub const MAX_ATTEMPTS: usize = 20;

/// Rolling history of the throttle and brake outputs.
#[derive(Debug, Default)]
pub struct Trace {
    /// `(time, throttle, brake)`, oldest first.
    samples: VecDeque<(f32, f32, f32)>,
}

impl Trace {
    /// Adds a sample and forgets the ones older than [`TRACE_SECS`].
    pub fn push(&mut self, t: f32, throttle: f32, brake: f32) {
        self.samples
            .push_back((t, clamp01(throttle), clamp01(brake)));
        while self
            .samples
            .front()
            .is_some_and(|&(t0, _, _)| t - t0 > TRACE_SECS)
        {
            self.samples.pop_front();
        }
    }

    /// Clears the history.
    pub fn clear(&mut self) {
        self.samples.clear();
    }

    /// Slint `Path` commands for the throttle (`brake == false`) or the
    /// brake, in a `width` × 100 view box: the right edge is `now`, the
    /// left edge [`TRACE_SECS`] earlier, y = 0 at the top (100 %).
    ///
    /// `Path` keeps the view box's aspect ratio, so `width` must follow the
    /// chart's (100 × width / height).
    pub fn path(&self, now: f32, brake: bool, width: f32) -> String {
        let width = if width.is_finite() && width > 0.0 {
            width
        } else {
            100.0
        };
        let mut s = String::with_capacity(self.samples.len() * 14);
        for (i, &(t, thr, brk)) in self.samples.iter().enumerate() {
            let v = if brake { brk } else { thr };
            let x = ((1.0 - (now - t) / TRACE_SECS) * width).clamp(0.0, width);
            let y = (1.0 - v) * 100.0;
            let cmd = if i == 0 { 'M' } else { 'L' };
            let _ = write!(s, "{cmd} {x:.2} {y:.2} ");
        }
        s.trim_end().to_owned()
    }
}

/// One measured press of the brake.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attempt {
    /// Highest brake output of the press.
    pub peak: f32,
    /// `peak - target`: positive is too hard, negative too soft.
    pub error: f32,
    /// The peak was inside the target band.
    pub hit: bool,
    /// Seconds from the start of the press until the output first entered
    /// the band, if it did.
    pub time_to_band: Option<f32>,
}

/// Aggregate results of the recent attempts.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Stats {
    /// Number of attempts.
    pub count: usize,
    /// Attempts whose peak was in the band.
    pub hits: usize,
    /// Mean of `|error|`.
    pub mean_abs_error: f32,
    /// Standard deviation of the peaks: lower is more consistent.
    pub consistency: f32,
    /// Mean time to reach the band, over the attempts that reached it.
    pub mean_time_to_band: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
struct Active {
    start: f32,
    peak: f32,
    in_band_at: Option<f32>,
}

/// Brake-target drill: press the brake to the target and release.
#[derive(Debug)]
pub struct BrakeDrill {
    target: f32,
    tolerance: f32,
    active: Option<Active>,
    attempts: VecDeque<Attempt>,
}

impl Default for BrakeDrill {
    fn default() -> Self {
        Self::new(0.7, 0.05)
    }
}

impl BrakeDrill {
    /// A drill with a target and a half band width (both `0..=1`).
    pub fn new(target: f32, tolerance: f32) -> Self {
        Self {
            target: target.clamp(0.1, 1.0),
            tolerance: tolerance.clamp(0.01, 0.25),
            active: None,
            attempts: VecDeque::new(),
        }
    }

    /// Target brake output.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// Half width of the target band.
    pub fn tolerance(&self) -> f32 {
        self.tolerance
    }

    /// Changes the target; previous attempts no longer compare, so they are
    /// cleared.
    pub fn set_target(&mut self, target: f32, tolerance: f32) {
        *self = Self::new(target, tolerance);
    }

    /// Forgets the attempts.
    pub fn reset(&mut self) {
        self.active = None;
        self.attempts.clear();
    }

    /// Recent attempts, oldest first.
    pub fn attempts(&self) -> impl ExactSizeIterator<Item = &Attempt> {
        self.attempts.iter()
    }

    /// Whether a press is being measured now.
    pub fn pressing(&self) -> bool {
        self.active.is_some()
    }

    fn in_band(&self, v: f32) -> bool {
        (v - self.target).abs() <= self.tolerance
    }

    /// Feeds one brake sample; returns the attempt that just ended.
    pub fn update(&mut self, t: f32, brake: f32) -> Option<Attempt> {
        let v = clamp01(brake);
        let in_band = self.in_band(v);
        match self.active.as_mut() {
            None => {
                if v >= START_LEVEL {
                    self.active = Some(Active {
                        start: t,
                        peak: v,
                        in_band_at: in_band.then_some(t),
                    });
                }
                None
            }
            Some(a) if v > END_LEVEL => {
                a.peak = a.peak.max(v);
                if in_band && a.in_band_at.is_none() {
                    a.in_band_at = Some(t);
                }
                None
            }
            Some(a) => {
                let a = *a;
                self.active = None;
                if t - a.start < MIN_ATTEMPT_SECS {
                    return None;
                }
                let attempt = Attempt {
                    peak: a.peak,
                    error: a.peak - self.target,
                    hit: self.in_band(a.peak),
                    time_to_band: a.in_band_at.map(|tb| tb - a.start),
                };
                if self.attempts.len() == MAX_ATTEMPTS {
                    self.attempts.pop_front();
                }
                self.attempts.push_back(attempt);
                Some(attempt)
            }
        }
    }

    /// Statistics over the kept attempts.
    pub fn stats(&self) -> Stats {
        let n = self.attempts.len();
        if n == 0 {
            return Stats::default();
        }
        let nf = n as f32;
        let mean_peak = self.attempts.iter().map(|a| a.peak).sum::<f32>() / nf;
        let var = self
            .attempts
            .iter()
            .map(|a| (a.peak - mean_peak).powi(2))
            .sum::<f32>()
            / nf;
        let times: Vec<f32> = self
            .attempts
            .iter()
            .filter_map(|a| a.time_to_band)
            .collect();
        Stats {
            count: n,
            hits: self.attempts.iter().filter(|a| a.hit).count(),
            mean_abs_error: self.attempts.iter().map(|a| a.error.abs()).sum::<f32>() / nf,
            consistency: var.sqrt(),
            mean_time_to_band: (!times.is_empty())
                .then(|| times.iter().sum::<f32>() / times.len() as f32),
        }
    }
}

fn clamp01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Signed percentage points, e.g. `+3.5 pts` / `−2.0 pts`.
pub fn signed_points(error: f32) -> String {
    let p = error * 100.0;
    if p.abs() < 0.05 {
        "0.0".to_owned()
    } else if p > 0.0 {
        format!("+{p:.1}")
    } else {
        format!("\u{2212}{:.1}", -p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds a press shaped as `levels`, one sample every 10 ms from `t0`,
    /// then a release; returns the attempt.
    fn press(d: &mut BrakeDrill, t0: f32, levels: &[f32]) -> Option<Attempt> {
        let mut out = None;
        let mut t = t0;
        for &v in levels.iter().chain(&[0.0]) {
            if let Some(a) = d.update(t, v) {
                out = Some(a);
            }
            t += 0.01;
        }
        out
    }

    fn ramp(to: f32, steps: usize, hold: usize) -> Vec<f32> {
        let mut v: Vec<f32> = (1..=steps).map(|i| to * i as f32 / steps as f32).collect();
        v.extend(std::iter::repeat_n(to, hold));
        v
    }

    #[test]
    fn a_press_in_the_band_is_a_hit() {
        let mut d = BrakeDrill::new(0.7, 0.05);
        let a = press(&mut d, 0.0, &ramp(0.72, 20, 10)).expect("attempt");
        assert!(a.hit);
        assert!((a.peak - 0.72).abs() < 1e-6);
        assert!((a.error - 0.02).abs() < 1e-6);
        // Band (0.65) reached at step 19 of the ramp: ~0.18 s after start
        // (the press starts at the first sample over 5 %).
        let tb = a.time_to_band.unwrap();
        assert!(tb > 0.1 && tb < 0.2, "{tb}");
        assert!(!d.pressing());
    }

    #[test]
    fn overshoot_and_undershoot_miss() {
        let mut d = BrakeDrill::new(0.5, 0.05);
        let hard = press(&mut d, 0.0, &ramp(0.9, 10, 10)).unwrap();
        assert!(!hard.hit);
        assert!(hard.error > 0.39);
        let soft = press(&mut d, 1.0, &ramp(0.3, 10, 10)).unwrap();
        assert!(!soft.hit);
        assert!(soft.error < 0.0);
        assert_eq!(soft.time_to_band, None);
        assert_eq!(signed_points(hard.error), "+40.0");
        assert_eq!(signed_points(soft.error), "\u{2212}20.0");
    }

    #[test]
    fn taps_and_noise_are_ignored() {
        let mut d = BrakeDrill::default();
        // Below the start level.
        assert!(press(&mut d, 0.0, &[0.02, 0.04, 0.03]).is_none());
        // A 50 ms tap.
        assert!(press(&mut d, 1.0, &[0.4, 0.6, 0.6, 0.4]).is_none());
        assert_eq!(d.attempts().len(), 0);
        // Hysteresis: dipping to 4 % keeps the same press.
        let mut levels = ramp(0.7, 10, 10);
        levels.extend([0.04, 0.04]);
        levels.extend(ramp(0.8, 5, 5));
        let a = press(&mut d, 2.0, &levels).unwrap();
        assert!((a.peak - 0.8).abs() < 1e-6);
        assert_eq!(d.attempts().len(), 1);
    }

    #[test]
    fn stats_measure_accuracy_and_consistency() {
        let mut d = BrakeDrill::new(0.6, 0.05);
        assert_eq!(d.stats(), Stats::default());
        for (i, peak) in [0.6_f32, 0.64, 0.56, 0.75].iter().enumerate() {
            press(&mut d, i as f32, &ramp(*peak, 10, 10)).unwrap();
        }
        let s = d.stats();
        assert_eq!(s.count, 4);
        assert_eq!(s.hits, 3);
        assert!((s.mean_abs_error - (0.0 + 0.04 + 0.04 + 0.15) / 4.0).abs() < 1e-4);
        // Peaks 0.60, 0.64, 0.56, 0.75: mean 0.6375, sd ≈ 0.0716.
        assert!((s.consistency - 0.0716).abs() < 1e-3, "{}", s.consistency);
        assert!(s.mean_time_to_band.is_some());
        d.reset();
        assert_eq!(d.stats().count, 0);
    }

    #[test]
    fn keeps_the_last_attempts_and_target_change_clears() {
        let mut d = BrakeDrill::new(0.5, 0.05);
        for i in 0..MAX_ATTEMPTS + 5 {
            press(&mut d, i as f32, &ramp(0.5, 10, 10)).unwrap();
        }
        assert_eq!(d.attempts().len(), MAX_ATTEMPTS);
        d.set_target(0.8, 0.5);
        assert_eq!(d.attempts().len(), 0);
        assert_eq!(d.target(), 0.8);
        assert_eq!(d.tolerance(), 0.25, "tolerance is capped");
    }

    #[test]
    fn trace_keeps_a_window_and_draws_right_aligned() {
        let mut tr = Trace::default();
        for i in 0..=800 {
            let t = i as f32 * 0.01;
            tr.push(t, 1.0, if t > 7.0 { 0.5 } else { 0.0 });
        }
        // 8 s of samples, 6 s kept.
        assert!(tr.samples.len() <= 601 && tr.samples.len() >= 600);
        let brake = tr.path(8.0, true, 100.0);
        assert!(
            brake.starts_with("M 0.00 100.00") || brake.starts_with("M 0.17 100.00"),
            "{}",
            &brake[..20]
        );
        assert!(brake.ends_with("L 100.00 50.00"));
        assert!(tr.path(8.0, false, 100.0).ends_with("L 100.00 0.00"));
        tr.push(9.0, f32::NAN, 2.0);
        assert!(tr.path(9.0, true, 100.0).ends_with("L 100.00 0.00"));
        assert!(tr.path(9.0, false, 100.0).ends_with("L 100.00 100.00"));
        // A wide chart: x spans 0..300.
        assert!(tr.path(9.0, true, 300.0).ends_with("L 300.00 0.00"));
        assert!(tr.path(9.0, true, f32::NAN).ends_with("L 100.00 0.00"));
        tr.clear();
        assert_eq!(tr.path(9.0, true, 100.0), "");
    }
}
