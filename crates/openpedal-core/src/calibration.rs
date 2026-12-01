//! Calibration wizard logic.

use crate::axis::RawRange;
use crate::config::Calibration;
use crate::noise::{NoiseMeter, NoiseReport};

/// Minimum observed travel, as a fraction of the native range, required to
/// accept a calibration.
pub const MIN_TRAVEL_FRACTION: f64 = 0.05;

/// Lower percentile used to reject outliers.
const LOW_PERCENTILE: f64 = 0.005;
/// Upper percentile used to reject outliers.
const HIGH_PERCENTILE: f64 = 0.995;
/// Histogram resolution. For native ranges with fewer values than this,
/// every raw value has its own bucket and percentiles are exact. Otherwise
/// the error is bounded by one bucket width (`span / 4096`, i.e. 16 units
/// for a 16-bit axis, about 0.02 % of travel).
const BUCKETS: usize = 4096;

/// Errors when finishing a calibration.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CalibrationError {
    /// No samples were recorded.
    #[error("no samples recorded")]
    NoSamples,
    /// The pedal barely moved.
    #[error(
        "observed travel ({observed}) is below the minimum ({required}); press the pedal fully"
    )]
    InsufficientTravel {
        /// Observed travel in raw units.
        observed: i64,
        /// Required travel in raw units.
        required: i64,
    },
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    count: u64,
    min: i32,
    max: i32,
}

/// Records raw samples while the user sweeps a pedal and computes a robust
/// [`Calibration`].
///
/// Samples go into a fixed-size histogram over the native range. Memory is
/// constant no matter how long the recording runs, and every observation
/// keeps its full weight, so the result does not depend on *when* the
/// travel happened (review R15).
#[derive(Debug, Clone)]
pub struct CalibrationRecorder {
    native: RawRange,
    buckets: Box<[Bucket]>,
    total: u64,
    rejected: u64,
    min_seen: Option<i32>,
    max_seen: Option<i32>,
    noise: NoiseMeter,
}

impl CalibrationRecorder {
    /// Starts a new recording for an axis with the given native range.
    pub fn new(native: RawRange) -> Self {
        let n = usize::try_from(native.span() + 1).map_or(BUCKETS, |v| v.clamp(1, BUCKETS));
        Self {
            native,
            buckets: vec![
                Bucket {
                    count: 0,
                    min: i32::MAX,
                    max: i32::MIN,
                };
                n
            ]
            .into_boxed_slice(),
            total: 0,
            rejected: 0,
            min_seen: None,
            max_seen: None,
            noise: NoiseMeter::new(native),
        }
    }

    /// Sensor noise seen during the recording (`docs/signal-pipeline.md`).
    pub fn noise(&self) -> NoiseReport {
        self.noise.report()
    }

    fn bucket_index(&self, raw: i32) -> usize {
        let n = self.buckets.len() as i128;
        let span = i128::from(self.native.span()) + 1;
        let offset = i128::from(raw) - i128::from(self.native.min);
        ((offset * n) / span) as usize
    }

    /// Adds one raw sample.
    ///
    /// Samples outside the device's native logical range are physically
    /// impossible readings (glitches). They update [`extremes`](Self::extremes)
    /// for display but are **not** used for the calibration (review R25).
    pub fn push(&mut self, raw: i32) {
        self.min_seen = Some(self.min_seen.map_or(raw, |m| m.min(raw)));
        self.max_seen = Some(self.max_seen.map_or(raw, |m| m.max(raw)));
        self.noise.push(raw);
        if raw < self.native.min || raw > self.native.max {
            self.rejected += 1;
            return;
        }
        let i = self.bucket_index(raw);
        let b = &mut self.buckets[i];
        b.count += 1;
        b.min = b.min.min(raw);
        b.max = b.max.max(raw);
        self.total += 1;
    }

    /// Number of accepted samples.
    pub fn len(&self) -> u64 {
        self.total
    }

    /// Number of samples rejected for lying outside the native range.
    pub fn rejected(&self) -> u64 {
        self.rejected
    }

    /// Whether no sample has been recorded.
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// Smallest and largest raw values seen so far (unfiltered), for live UI.
    pub fn extremes(&self) -> Option<(i32, i32)> {
        Some((self.min_seen?, self.max_seen?))
    }

    /// Fraction of the minimum required travel covered so far (`0..=1`),
    /// for a progress indicator.
    pub fn progress(&self) -> f32 {
        let Some((lo, hi)) = self.extremes() else {
            return 0.0;
        };
        let required = self.required_travel() as f64;
        ((i64::from(hi) - i64::from(lo)) as f64 / required).min(1.0) as f32
    }

    fn required_travel(&self) -> i64 {
        ((self.native.span() as f64 * MIN_TRAVEL_FRACTION).ceil() as i64).max(1)
    }

    /// Raw value at the nearest-rank percentile `p`. Returns the smallest
    /// value of the bucket for `p < 0.5` and the largest otherwise, so the
    /// estimate always lies inside the observed data.
    fn percentile(&self, p: f64) -> i32 {
        let rank = ((self.total - 1) as f64 * p).round() as u64;
        let mut cumulative = 0u64;
        for b in self.buckets.iter().filter(|b| b.count > 0) {
            cumulative += b.count;
            if cumulative > rank {
                return if p < 0.5 { b.min } else { b.max };
            }
        }
        self.max_seen.unwrap_or(self.native.max)
    }

    /// Computes the calibration using the 0.5th / 99.5th percentiles.
    pub fn finish(&self) -> Result<Calibration, CalibrationError> {
        if self.total == 0 {
            return Err(CalibrationError::NoSamples);
        }
        let lo = self.percentile(LOW_PERCENTILE);
        let hi = self.percentile(HIGH_PERCENTILE);
        let observed = i64::from(hi) - i64::from(lo);
        let required = self.required_travel();
        if observed < required {
            return Err(CalibrationError::InsufficientTravel { observed, required });
        }
        Ok(Calibration { min: lo, max: hi })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NATIVE: RawRange = RawRange { min: 0, max: 65535 };

    #[test]
    fn empty_recorder() {
        let r = CalibrationRecorder::new(NATIVE);
        assert!(r.is_empty());
        assert_eq!(r.len(), 0);
        assert_eq!(r.extremes(), None);
        assert_eq!(r.progress(), 0.0);
        assert_eq!(r.finish(), Err(CalibrationError::NoSamples));
    }

    #[test]
    fn full_sweep_produces_range() {
        let mut r = CalibrationRecorder::new(NATIVE);
        for v in (1000..=60000).step_by(10) {
            r.push(v);
        }
        let c = r.finish().unwrap();
        assert!(c.min >= 1000 && c.min < 1400, "{c:?}");
        assert!(c.max <= 60000 && c.max > 59600, "{c:?}");
        assert_eq!(r.progress(), 1.0);
        assert_eq!(r.len(), 5901);
    }

    #[test]
    fn outliers_are_rejected() {
        let mut r = CalibrationRecorder::new(NATIVE);
        for _ in 0..1000 {
            r.push(2000);
            r.push(50000);
        }
        r.push(0); // single glitch
        r.push(65535); // single glitch
        let c = r.finish().unwrap();
        assert_eq!(
            c,
            Calibration {
                min: 2000,
                max: 50000
            }
        );
        assert_eq!(r.extremes(), Some((0, 65535)));
    }

    #[test]
    fn small_travel_is_rejected() {
        let mut r = CalibrationRecorder::new(NATIVE);
        for v in 1000..1500 {
            r.push(v);
        }
        assert!(matches!(
            r.finish(),
            Err(CalibrationError::InsufficientTravel { .. })
        ));
        assert!(r.progress() < 1.0 && r.progress() > 0.0);
    }

    #[test]
    fn early_travel_keeps_full_weight_in_long_recordings() {
        // Review R15: 240 full-scale samples, then 39 760 at rest. The
        // 99.5th percentile of the whole recording is full scale.
        let mut r = CalibrationRecorder::new(NATIVE);
        for _ in 0..240 {
            r.push(65535);
        }
        for _ in 0..39_760 {
            r.push(0);
        }
        let c = r.finish().unwrap();
        assert_eq!(c, Calibration { min: 0, max: 65535 });
    }

    #[test]
    fn huge_recordings_use_constant_memory() {
        let mut r = CalibrationRecorder::new(NATIVE);
        for i in 0..200_000 {
            r.push(i % 60000);
        }
        assert_eq!(r.buckets.len(), BUCKETS);
        assert_eq!(r.len(), 200_000);
        assert!(r.finish().is_ok());
    }

    #[test]
    fn small_native_ranges_are_exact() {
        let mut r = CalibrationRecorder::new(RawRange { min: 0, max: 255 });
        assert_eq!(r.buckets.len(), 256);
        for v in 10..=200 {
            for _ in 0..10 {
                r.push(v);
            }
        }
        let c = r.finish().unwrap();
        assert_eq!(
            (c.min, c.max),
            (11, 199),
            "nearest-rank 0.5/99.5 percentiles"
        );
    }

    #[test]
    fn out_of_range_samples_are_rejected() {
        // Review R25: extreme glitches must not become the calibration.
        let mut r = CalibrationRecorder::new(NATIVE);
        for _ in 0..1000 {
            r.push(0);
            r.push(65535);
        }
        r.push(i32::MIN);
        r.push(i32::MAX);
        assert_eq!(r.finish().unwrap(), Calibration { min: 0, max: 65535 });
        assert_eq!(r.rejected(), 2);
        assert_eq!(r.len(), 2000);
        assert_eq!(r.extremes(), Some((i32::MIN, i32::MAX)), "still shown live");
        let mut only_bad = CalibrationRecorder::new(RawRange { min: 0, max: 99 });
        only_bad.push(-5);
        assert_eq!(only_bad.finish(), Err(CalibrationError::NoSamples));
    }

    #[test]
    fn signed_and_full_i32_ranges() {
        let mut r = CalibrationRecorder::new(RawRange::new(-32768, 32767));
        for v in (-30000..=30000).step_by(100) {
            r.push(v);
        }
        let c = r.finish().unwrap();
        assert!(c.min < -29000 && c.max > 29000, "{c:?}");
        let mut wide = CalibrationRecorder::new(RawRange::new(i32::MIN, i32::MAX));
        wide.push(i32::MIN);
        wide.push(i32::MAX);
        assert_eq!(wide.extremes(), Some((i32::MIN, i32::MAX)));
        assert_eq!(
            wide.finish().unwrap(),
            Calibration {
                min: i32::MIN,
                max: i32::MAX
            }
        );
    }

    #[test]
    fn tiny_native_range_requires_at_least_one_unit() {
        let mut r = CalibrationRecorder::new(RawRange { min: 0, max: 3 });
        r.push(1);
        r.push(1);
        assert!(r.finish().is_err());
        for _ in 0..5 {
            r.push(3);
            r.push(1);
        }
        assert!(r.finish().is_ok());
    }
}
