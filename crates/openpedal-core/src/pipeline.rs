//! The per-axis real-time processing chain.

use crate::axis::RawRange;
use crate::config::{AxisConfig, Calibration, Deadzone, OutputRange, Smoothing};
use crate::curve::CompiledCurve;
use crate::error::ConfigError;

/// Intermediate values produced while processing one raw sample.
///
/// Useful for live UI feedback (e.g. the "live dot" on the curve editor).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AxisSample {
    /// Raw device value.
    pub raw: i32,
    /// After calibration and invert (`0..=1`).
    pub calibrated: f32,
    /// After dead zones; this is the curve's input `x` (`0..=1`).
    pub curve_input: f32,
    /// Final output after curve, output range and smoothing (`0..=1`).
    pub output: f32,
}

/// Stateful, allocation-free processor for a single axis.
///
/// Stage order (see `docs/signal-pipeline.md`):
/// calibrate → invert → dead zones → curve → output range → smoothing.
#[derive(Debug, Clone)]
pub struct AxisPipeline {
    calibration: Calibration,
    invert: bool,
    deadzone: Deadzone,
    curve: CompiledCurve,
    output: OutputRange,
    smoothing: Smoothing,
    smoothed: Option<f32>,
}

impl AxisPipeline {
    /// Builds a pipeline from a configuration.
    ///
    /// `native` is the device's logical range, used when the configuration
    /// has no calibration yet.
    pub fn new(config: &AxisConfig, native: RawRange) -> Result<Self, ConfigError> {
        config.validate()?;
        let calibration = config.calibration.unwrap_or(Calibration {
            min: native.min,
            max: native.max,
        });
        calibration.validate()?;
        Ok(Self {
            calibration,
            invert: config.invert,
            deadzone: config.deadzone,
            curve: config.curve.compile()?,
            output: config.output,
            smoothing: config.smoothing,
            smoothed: None,
        })
    }

    /// A pass-through pipeline (native range, no dead zones, linear).
    pub fn identity(native: RawRange) -> Self {
        let config = AxisConfig {
            deadzone: Deadzone::NONE,
            ..AxisConfig::default()
        };
        // A default config with a native range is always valid unless the
        // range is degenerate; fall back to a 0..=1 calibration in that case.
        Self::new(&config, native).unwrap_or_else(|_| Self {
            calibration: Calibration { min: 0, max: 1 },
            invert: false,
            deadzone: Deadzone::NONE,
            curve: CompiledCurve::Identity,
            output: OutputRange::default(),
            smoothing: Smoothing::None,
            smoothed: None,
        })
    }

    /// Processes one raw value and returns the final output in `0..=1`.
    pub fn process(&mut self, raw: i32) -> f32 {
        self.process_detailed(raw).output
    }

    /// Processes one raw value, returning every intermediate stage.
    pub fn process_detailed(&mut self, raw: i32) -> AxisSample {
        let mut x = self.calibration.normalize(raw);
        if self.invert {
            x = 1.0 - x;
        }
        let calibrated = x;
        let curve_input = self.deadzone.apply(x);
        let y = self.output.apply(self.curve.eval(curve_input));
        let output = match self.smoothing {
            Smoothing::None => y,
            Smoothing::Ema { alpha } => {
                let s = match self.smoothed {
                    Some(prev) => prev + alpha * (y - prev),
                    None => y,
                };
                self.smoothed = Some(s);
                s
            }
        }
        .clamp(0.0, 1.0);
        AxisSample {
            raw,
            calibrated,
            curve_input,
            output,
        }
    }

    /// Clears filter state (e.g. after a device reconnect).
    pub fn reset(&mut self) {
        self.smoothed = None;
    }

    /// The calibration currently in effect.
    pub fn calibration(&self) -> Calibration {
        self.calibration
    }

    /// The compiled curve currently in effect.
    pub fn curve(&self) -> &CompiledCurve {
        &self.curve
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::ResponseCurve;

    const NATIVE: RawRange = RawRange { min: 0, max: 1000 };

    fn cfg() -> AxisConfig {
        AxisConfig {
            calibration: Some(Calibration { min: 100, max: 900 }),
            deadzone: Deadzone::NONE,
            ..AxisConfig::default()
        }
    }

    #[test]
    fn calibrated_linear_mapping() {
        let mut p = AxisPipeline::new(&cfg(), NATIVE).unwrap();
        assert_eq!(p.process(100), 0.0);
        assert_eq!(p.process(900), 1.0);
        assert!((p.process(500) - 0.5).abs() < 1e-6);
        assert_eq!(p.process(0), 0.0);
        assert_eq!(p.process(1000), 1.0);
    }

    #[test]
    fn uses_native_range_without_calibration() {
        let c = AxisConfig {
            deadzone: Deadzone::NONE,
            ..Default::default()
        };
        let mut p = AxisPipeline::new(&c, NATIVE).unwrap();
        assert!((p.process(250) - 0.25).abs() < 1e-6);
        assert_eq!(p.calibration(), Calibration { min: 0, max: 1000 });
    }

    #[test]
    fn invert_reverses() {
        let mut c = cfg();
        c.invert = true;
        let mut p = AxisPipeline::new(&c, NATIVE).unwrap();
        assert_eq!(p.process(100), 1.0);
        assert_eq!(p.process(900), 0.0);
    }

    #[test]
    fn deadzones_applied_after_calibration() {
        let mut c = cfg();
        c.deadzone = Deadzone {
            lower: 0.1,
            upper: 0.1,
        };
        let mut p = AxisPipeline::new(&c, NATIVE).unwrap();
        // 10 % of 800 travel = 80 → raw 180 is the end of the lower zone.
        assert_eq!(p.process(180), 0.0);
        assert_eq!(p.process(820), 1.0);
        let s = p.process_detailed(500);
        assert!((s.calibrated - 0.5).abs() < 1e-6);
        assert!((s.curve_input - 0.5).abs() < 1e-6);
    }

    #[test]
    fn curve_and_output_range() {
        let mut c = cfg();
        c.curve = ResponseCurve::Gamma { gamma: 2.0 };
        c.output = OutputRange { min: 0.1, max: 0.9 };
        let mut p = AxisPipeline::new(&c, NATIVE).unwrap();
        assert!((p.process(100) - 0.1).abs() < 1e-6);
        assert!((p.process(900) - 0.9).abs() < 1e-6);
        // x = 0.5 → 0.25 → 0.1 + 0.25*0.8 = 0.3
        assert!((p.process(500) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn ema_smoothing_converges() {
        let mut c = cfg();
        c.smoothing = Smoothing::Ema { alpha: 0.5 };
        let mut p = AxisPipeline::new(&c, NATIVE).unwrap();
        assert_eq!(p.process(100), 0.0, "first sample seeds the filter");
        assert!((p.process(900) - 0.5).abs() < 1e-6);
        assert!((p.process(900) - 0.75).abs() < 1e-6);
        for _ in 0..50 {
            p.process(900);
        }
        assert!((p.process(900) - 1.0).abs() < 1e-4);
        p.reset();
        assert_eq!(p.process(100), 0.0, "reset re-seeds");
    }

    #[test]
    fn new_rejects_invalid_config() {
        let mut c = cfg();
        c.deadzone.lower = 0.95;
        assert!(AxisPipeline::new(&c, NATIVE).is_err());
    }

    #[test]
    fn identity_pipeline() {
        let mut p = AxisPipeline::identity(NATIVE);
        assert!((p.process(300) - 0.3).abs() < 1e-6);
        let mut degenerate = AxisPipeline::identity(RawRange { min: 5, max: 5 });
        assert_eq!(degenerate.process(1), 1.0);
        assert_eq!(degenerate.process(0), 0.0);
    }

    #[test]
    fn detailed_reports_raw() {
        let mut p = AxisPipeline::new(&cfg(), NATIVE).unwrap();
        assert_eq!(p.process_detailed(321).raw, 321);
        assert!(matches!(p.curve(), CompiledCurve::Identity));
    }
}
