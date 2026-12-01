//! Sensor noise measured during calibration, and the settings it calls for
//! (`docs/signal-pipeline.md`, "Noise check").
//!
//! [`NoiseMeter`] runs alongside the [`CalibrationRecorder`] with constant
//! memory. It measures:
//!
//! * **jitter**: the largest peak-to-peak spread of the raw value inside any
//!   window of [`WINDOW`] samples during which the pedal was still (spread
//!   under [`STILL_FRACTION`] of the native range) and the value went up and
//!   down at least [`MIN_REVERSALS`] times (a slow press is not jitter);
//! * **spikes**: single samples that jump away by more than
//!   [`SPIKE_FRACTION`] of the native range and come straight back, the
//!   typical fault of a worn potentiometer.
//!
//! [`recommend`] turns a report into a dead zone and a filter.
//!
//! [`CalibrationRecorder`]: crate::CalibrationRecorder

use crate::axis::RawRange;
use crate::config::{AxisConfig, Smoothing};

/// Samples per stillness window.
pub const WINDOW: usize = 16;
/// A window is "still" if its spread is under this fraction of the range.
pub const STILL_FRACTION: f64 = 0.02;
/// A spike jumps by more than this fraction of the range.
pub const SPIKE_FRACTION: f64 = 0.03;
/// Direction changes a still window needs to count as jitter (a slow,
/// steady press has none).
pub const MIN_REVERSALS: usize = 4;

/// What the meter saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NoiseReport {
    /// Samples measured.
    pub samples: u64,
    /// Still windows found (jitter is meaningless without some).
    pub still_windows: u64,
    /// Largest peak-to-peak spread in a still window, in raw units.
    pub jitter: i32,
    /// Isolated spikes.
    pub spikes: u64,
}

/// Measures jitter and spikes from raw samples.
#[derive(Debug, Clone)]
pub struct NoiseMeter {
    still_limit: i64,
    spike_limit: i64,
    window: [i32; WINDOW],
    filled: usize,
    next: usize,
    /// The previous two samples, oldest first.
    prev: Option<(i32, i32)>,
    report: NoiseReport,
}

impl NoiseMeter {
    /// A meter for an axis with the given native range.
    pub fn new(native: RawRange) -> Self {
        let span = native.span() as f64;
        Self {
            still_limit: ((span * STILL_FRACTION).ceil() as i64).max(1),
            spike_limit: ((span * SPIKE_FRACTION).ceil() as i64).max(2),
            window: [0; WINDOW],
            filled: 0,
            next: 0,
            prev: None,
            report: NoiseReport::default(),
        }
    }

    /// Adds one raw sample.
    pub fn push(&mut self, raw: i32) {
        self.report.samples += 1;
        // Spike: a, b, c with b far from both and a close to c.
        if let Some((a, b)) = self.prev {
            let (a64, b64, c64) = (i64::from(a), i64::from(b), i64::from(raw));
            if (b64 - a64).abs() > self.spike_limit
                && (b64 - c64).abs() > self.spike_limit
                && (a64 - c64).abs() * 2 <= self.spike_limit
            {
                self.report.spikes += 1;
            }
            self.prev = Some((b, raw));
        } else {
            self.prev = Some((raw, raw));
        }
        self.window[self.next] = raw;
        self.next = (self.next + 1) % WINDOW;
        self.filled = (self.filled + 1).min(WINDOW);
        if self.filled == WINDOW {
            let (lo, hi) = self
                .window
                .iter()
                .fold((i32::MAX, i32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
            let spread = i64::from(hi) - i64::from(lo);
            if spread <= self.still_limit {
                self.report.still_windows += 1;
                if self.reversals() >= MIN_REVERSALS {
                    self.report.jitter = self.report.jitter.max(spread as i32);
                }
            }
        }
    }

    /// Direction changes inside the window, oldest sample first. Jitter goes
    /// up and down; a slow, steady press does not.
    fn reversals(&self) -> usize {
        let mut last_dir = 0i64;
        let mut count = 0;
        for k in 1..WINDOW {
            let a = self.window[(self.next + k - 1) % WINDOW];
            let b = self.window[(self.next + k) % WINDOW];
            let dir = (i64::from(b) - i64::from(a)).signum();
            if dir != 0 {
                if last_dir != 0 && dir != last_dir {
                    count += 1;
                }
                last_dir = dir;
            }
        }
        count
    }

    /// The measurement so far.
    pub fn report(&self) -> NoiseReport {
        self.report
    }
}

/// Settings suggested by a [`NoiseReport`]. `None` fields need no change.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Recommendation {
    /// Jitter as a fraction of the calibrated travel.
    pub jitter_fraction: f32,
    /// A larger dead zone at rest, if the current one is too small.
    pub deadzone_lower: Option<f32>,
    /// A filter, if the current one does not already handle the noise.
    pub smoothing: Option<Smoothing>,
}

impl Recommendation {
    /// Whether anything should change.
    pub fn is_empty(&self) -> bool {
        self.deadzone_lower.is_none() && self.smoothing.is_none()
    }
}

/// Jitter (fraction of travel) above which a filter is suggested.
pub const FILTER_JITTER: f32 = 0.004;
/// Spikes per sample above which the median filter is suggested.
pub const SPIKE_RATE: f64 = 0.002;
/// Largest dead zone ever suggested.
pub const MAX_SUGGESTED_DEADZONE: f32 = 0.15;

/// Suggests settings for an axis from its noise report, its calibrated
/// travel (raw units) and its current configuration.
///
/// * Spikes (at least 2, and more than 0.2 % of the samples): median of 3.
/// * Otherwise jitter over 0.4 % of the travel: One Euro, smoother for more
///   jitter (cut-off from 3 Hz down to 0.7 Hz).
/// * Dead zone at rest: 1.5 × the jitter + 0.5 %, rounded up to 0.5 %, at
///   most 15 %, if the current one is smaller.
///
/// A filter is not suggested when the axis already uses a filter of the
/// same kind.
pub fn recommend(report: &NoiseReport, travel: i32, current: &AxisConfig) -> Recommendation {
    let mut rec = Recommendation::default();
    if travel <= 0 || report.samples == 0 {
        return rec;
    }
    let jf = if report.still_windows > 0 {
        report.jitter as f32 / travel as f32
    } else {
        0.0
    };
    rec.jitter_fraction = jf;
    let spiky = report.spikes >= 2 && report.spikes as f64 > report.samples as f64 * SPIKE_RATE;
    let filter = if spiky {
        Some(Smoothing::Median3)
    } else if jf > FILTER_JITTER {
        // 0.4 % → 3 Hz … 2 % or more → 0.7 Hz (log interpolation).
        let t = ((jf - FILTER_JITTER) / (0.02 - FILTER_JITTER)).clamp(0.0, 1.0);
        let cutoff = 3.0_f32 * (0.7_f32 / 3.0).powf(t);
        Some(Smoothing::OneEuro {
            min_cutoff_hz: (cutoff * 100.0).round() / 100.0,
            beta: 2.0,
        })
    } else {
        None
    };
    rec.smoothing =
        filter.filter(|f| std::mem::discriminant(f) != std::mem::discriminant(&current.smoothing));
    if jf > 0.0 {
        let needed = ((jf * 1.5 + 0.005) * 200.0).ceil() / 200.0;
        let needed = needed.min(MAX_SUGGESTED_DEADZONE);
        if needed > current.deadzone.lower + 1e-4 {
            rec.deadzone_lower = Some(needed);
        }
    }
    rec
}

#[cfg(test)]
mod tests {
    use super::*;

    const NATIVE: RawRange = RawRange { min: 0, max: 1023 };

    fn meter(samples: impl IntoIterator<Item = i32>) -> NoiseReport {
        let mut m = NoiseMeter::new(NATIVE);
        for s in samples {
            m.push(s);
        }
        m.report()
    }

    fn sweep() -> impl Iterator<Item = i32> {
        (0..=1000).step_by(20).chain((0..=1000).rev().step_by(20))
    }

    #[test]
    fn clean_sweep_has_no_noise() {
        let r = meter(std::iter::repeat_n(10, 40).chain(sweep()));
        assert_eq!(r.spikes, 0);
        assert!(r.still_windows > 0);
        assert_eq!(r.jitter, 0);
        let rec = recommend(&r, 1000, &AxisConfig::default());
        assert!(rec.is_empty(), "{rec:?}");
    }

    #[test]
    fn jitter_at_rest_is_measured() {
        // ±6 units around 20 at rest: 12 peak-to-peak (1.2 % of 1000).
        let rest = (0..64).map(|i| if i % 2 == 0 { 14 } else { 26 });
        let r = meter(rest.chain(sweep()));
        assert_eq!(r.jitter, 12);
        assert_eq!(r.spikes, 0);
        let rec = recommend(&r, 1000, &AxisConfig::default());
        assert!((rec.jitter_fraction - 0.012).abs() < 1e-6);
        // 1.5 × 1.2 % + 0.5 % = 2.3 % → 2.5 %.
        assert_eq!(rec.deadzone_lower, Some(0.025));
        let Some(Smoothing::OneEuro { min_cutoff_hz, .. }) = rec.smoothing else {
            panic!("{rec:?}")
        };
        assert!(
            min_cutoff_hz < 3.0 && min_cutoff_hz > 0.7,
            "{min_cutoff_hz}"
        );
    }

    #[test]
    fn spikes_of_a_worn_sensor_ask_for_the_median() {
        let mut samples: Vec<i32> = std::iter::repeat_n(500, 400).collect();
        for i in (10..400).step_by(50) {
            samples[i] = 900; // single-sample jumps
        }
        let r = meter(samples);
        assert_eq!(r.spikes, 8);
        let rec = recommend(&r, 1000, &AxisConfig::default());
        assert_eq!(rec.smoothing, Some(Smoothing::Median3));
        // Already on the median: nothing more to suggest for the filter.
        let current = AxisConfig {
            smoothing: Smoothing::Median3,
            ..AxisConfig::default()
        };
        assert_eq!(recommend(&r, 1000, &current).smoothing, None);
    }

    #[test]
    fn real_steps_and_moving_pedals_are_not_noise() {
        // A step that stays is not a spike; a moving pedal is not still.
        let r = meter(
            std::iter::repeat_n(100, 20)
                .chain(std::iter::repeat_n(800, 20))
                .chain((0..200).map(|i| i * 5)),
        );
        assert_eq!(r.spikes, 0);
        assert_eq!(r.jitter, 0);
    }

    #[test]
    fn current_settings_that_suffice_are_kept() {
        let rest = (0..64).map(|i| if i % 2 == 0 { 14 } else { 26 });
        let r = meter(rest.chain(sweep()));
        let mut current = AxisConfig::default();
        current.deadzone.lower = 0.05;
        current.smoothing = Smoothing::OneEuro {
            min_cutoff_hz: 1.0,
            beta: 2.0,
        };
        let rec = recommend(&r, 1000, &current);
        assert!(rec.is_empty(), "{rec:?}");
        assert!(recommend(&NoiseReport::default(), 1000, &current).is_empty());
        assert!(recommend(&r, 0, &current).is_empty());
    }

    #[test]
    fn suggested_dead_zone_is_capped() {
        let r = NoiseReport {
            samples: 1000,
            still_windows: 10,
            jitter: 300,
            spikes: 0,
        };
        let rec = recommend(&r, 1000, &AxisConfig::default());
        assert_eq!(rec.deadzone_lower, Some(MAX_SUGGESTED_DEADZONE));
    }
}
