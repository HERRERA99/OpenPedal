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
    filter: FilterState,
    /// Sample period used when the caller gives no time step.
    nominal_dt: f32,
}

/// Default sample period when the device's rate is unknown (500 Hz).
pub const DEFAULT_DT: f32 = 0.002;

/// Derivative cut-off of the One Euro filter, in Hz (the paper's default).
const ONE_EURO_D_CUTOFF_HZ: f32 = 1.0;

/// State of the smoothing filter.
#[derive(Debug, Clone, Copy, Default)]
enum FilterState {
    /// Nothing seen yet.
    #[default]
    Empty,
    /// EMA output.
    Ema(f32),
    /// One Euro: filtered value and filtered derivative.
    OneEuro { x: f32, dx: f32 },
    /// Median: the previous two inputs (oldest first).
    Median(f32, f32),
}

/// Smoothing factor of a first-order low-pass with cut-off `hz` sampled
/// every `dt` seconds.
fn lowpass_alpha(hz: f32, dt: f32) -> f32 {
    let tau = 1.0 / (std::f32::consts::TAU * hz);
    1.0 / (1.0 + tau / dt)
}

fn median3(a: f32, b: f32, c: f32) -> f32 {
    a.max(b).min(a.min(b).max(c))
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
            filter: FilterState::Empty,
            nominal_dt: DEFAULT_DT,
        })
    }

    /// Sets the sample period used when [`process_detailed_dt`] gets no
    /// time step, from the device's report rate.
    ///
    /// [`process_detailed_dt`]: Self::process_detailed_dt
    pub fn with_rate_hz(mut self, hz: f32) -> Self {
        if hz.is_finite() && hz > 0.0 {
            self.nominal_dt = 1.0 / hz;
        }
        self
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
            filter: FilterState::Empty,
            nominal_dt: DEFAULT_DT,
        })
    }

    /// Processes one raw value and returns the final output in `0..=1`.
    pub fn process(&mut self, raw: i32) -> f32 {
        self.process_detailed(raw).output
    }

    /// Processes one raw value, returning every intermediate stage.
    pub fn process_detailed(&mut self, raw: i32) -> AxisSample {
        self.process_detailed_dt(raw, None)
    }

    /// Like [`process_detailed`](Self::process_detailed), with the time in
    /// seconds since the previous sample (used by the One Euro filter;
    /// `None` or an invalid value uses the nominal period).
    pub fn process_detailed_dt(&mut self, raw: i32, dt: Option<f32>) -> AxisSample {
        let mut x = self.calibration.normalize(raw);
        if self.invert {
            x = 1.0 - x;
        }
        let calibrated = x;
        let curve_input = self.deadzone.apply(x);
        let y = self.output.apply(self.curve.eval(curve_input));
        let dt = dt
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(self.nominal_dt)
            .clamp(1e-4, 1.0);
        let output = self.smooth(y, dt).clamp(0.0, 1.0);
        AxisSample {
            raw,
            calibrated,
            curve_input,
            output,
        }
    }

    fn smooth(&mut self, y: f32, dt: f32) -> f32 {
        match (self.smoothing, self.filter) {
            (Smoothing::None, _) => y,
            (Smoothing::Ema { alpha }, FilterState::Ema(prev)) => {
                let s = prev + alpha * (y - prev);
                self.filter = FilterState::Ema(s);
                s
            }
            (Smoothing::Ema { .. }, _) => {
                self.filter = FilterState::Ema(y);
                y
            }
            (
                Smoothing::OneEuro {
                    min_cutoff_hz,
                    beta,
                },
                FilterState::OneEuro { x, dx },
            ) => {
                let raw_dx = (y - x) / dt;
                let dx = dx + lowpass_alpha(ONE_EURO_D_CUTOFF_HZ, dt) * (raw_dx - dx);
                let cutoff = min_cutoff_hz + beta * dx.abs();
                let x = x + lowpass_alpha(cutoff, dt) * (y - x);
                self.filter = FilterState::OneEuro { x, dx };
                x
            }
            (Smoothing::OneEuro { .. }, _) => {
                self.filter = FilterState::OneEuro { x: y, dx: 0.0 };
                y
            }
            (Smoothing::Median3, FilterState::Median(a, b)) => {
                self.filter = FilterState::Median(b, y);
                median3(a, b, y)
            }
            (Smoothing::Median3, _) => {
                // Seed with the first value so the first outputs are not
                // pulled towards zero.
                self.filter = FilterState::Median(y, y);
                y
            }
        }
    }

    /// Clears filter state (e.g. after a device reconnect).
    pub fn reset(&mut self) {
        self.filter = FilterState::Empty;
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

    fn with_smoothing(s: Smoothing) -> AxisPipeline {
        let mut c = cfg();
        c.smoothing = s;
        AxisPipeline::new(&c, NATIVE).unwrap()
    }

    /// Raw value for an output `v` with the `cfg()` calibration (100..900).
    fn raw(v: f32) -> i32 {
        100 + (v * 800.0).round() as i32
    }

    #[test]
    fn median_removes_single_spikes() {
        let mut p = with_smoothing(Smoothing::Median3);
        let input = [0.2, 0.2, 0.9, 0.2, 0.2, 0.5, 0.5, 0.5];
        let out: Vec<f32> = input.iter().map(|&v| p.process(raw(v))).collect();
        assert!(
            out.iter().take(5).all(|&o| (o - 0.2).abs() < 1e-3),
            "{out:?}"
        );
        // A real step passes after one sample of delay.
        assert!((out[5] - 0.2).abs() < 1e-3);
        assert!((out[6] - 0.5).abs() < 1e-3);
        p.reset();
        assert!((p.process(raw(0.7)) - 0.7).abs() < 1e-3, "reset re-seeds");
    }

    #[test]
    fn one_euro_smooths_jitter_at_rest() {
        let s = Smoothing::OneEuro {
            min_cutoff_hz: 1.0,
            beta: 2.0,
        };
        let mut p = with_smoothing(s).with_rate_hz(50.0);
        // ±1 % jitter around 30 % at 50 Hz.
        let mut out = Vec::new();
        for i in 0..200 {
            let v = if i % 2 == 0 { 0.31 } else { 0.29 };
            out.push(p.process(raw(v)));
        }
        let tail = &out[150..];
        let spread = tail.iter().copied().fold(f32::MIN, f32::max)
            - tail.iter().copied().fold(f32::MAX, f32::min);
        assert!(spread < 0.005, "jitter at rest {spread}");
    }

    #[test]
    fn one_euro_follows_fast_presses_better_than_an_equally_smooth_ema() {
        // Both filters have about the same smoothing at rest (≈ 160 ms).
        let one_euro = Smoothing::OneEuro {
            min_cutoff_hz: 1.0,
            beta: 2.0,
        };
        let ema = Smoothing::Ema { alpha: 0.12 };
        let lag = |s: Smoothing| {
            let mut p = with_smoothing(s);
            for _ in 0..20 {
                p.process_detailed_dt(raw(0.0), Some(0.02));
            }
            // Full press in 100 ms (5 reports), then hold 40 ms.
            let mut last = 0.0;
            for i in 1..=7 {
                let v = (i as f32 / 5.0).min(1.0);
                last = p.process_detailed_dt(raw(v), Some(0.02)).output;
            }
            1.0 - last
        };
        let (l1, l2) = (lag(one_euro), lag(ema));
        assert!(l1 < 0.1, "One Euro lag {l1}");
        assert!(l1 < l2 / 2.0, "One Euro {l1} vs EMA {l2}");
    }

    #[test]
    fn one_euro_uses_the_given_time_step() {
        let s = Smoothing::OneEuro {
            min_cutoff_hz: 1.0,
            beta: 0.0,
        };
        let mut fast = with_smoothing(s);
        let mut slow = with_smoothing(s);
        fast.process_detailed_dt(raw(0.0), Some(0.002));
        slow.process_detailed_dt(raw(0.0), Some(0.1));
        let a = fast.process_detailed_dt(raw(1.0), Some(0.002)).output;
        let b = slow.process_detailed_dt(raw(1.0), Some(0.1)).output;
        assert!(b > a * 10.0, "a longer step moves further: {a} vs {b}");
        // Invalid steps fall back to the nominal period.
        let mut p = with_smoothing(s);
        p.process_detailed_dt(raw(0.0), Some(f32::NAN));
        let c = p.process_detailed_dt(raw(1.0), Some(-1.0)).output;
        assert!((c - a).abs() < 1e-4);
    }

    #[test]
    fn filter_parameters_are_validated() {
        assert!(Smoothing::Median3.validate().is_ok());
        let ok = Smoothing::OneEuro {
            min_cutoff_hz: 1.0,
            beta: 0.5,
        };
        assert!(ok.validate().is_ok());
        for bad in [
            Smoothing::OneEuro {
                min_cutoff_hz: 0.0,
                beta: 0.5,
            },
            Smoothing::OneEuro {
                min_cutoff_hz: 1.0,
                beta: -1.0,
            },
            Smoothing::OneEuro {
                min_cutoff_hz: f32::NAN,
                beta: 0.5,
            },
        ] {
            assert!(bad.validate().is_err(), "{bad:?}");
        }
        assert!((ok.estimated_latency_ms(50.0) - 159.15).abs() < 0.1);
        assert_eq!(Smoothing::Median3.estimated_latency_ms(50.0), 20.0);
        assert_eq!(Smoothing::Median3.estimated_latency_ms(0.0), 0.0);
    }

    #[test]
    fn filters_round_trip_through_toml() {
        #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
        struct W {
            s: Smoothing,
        }
        for s in [
            Smoothing::Median3,
            Smoothing::OneEuro {
                min_cutoff_hz: 1.5,
                beta: 0.25,
            },
        ] {
            let text = toml::to_string(&W { s }).unwrap();
            assert_eq!(toml::from_str::<W>(&text).unwrap(), W { s }, "{text}");
        }
        let text = "[s]\nkind = \"one-euro\"\nmin_cutoff_hz = 2.0\nbeta = 1.0\n";
        assert_eq!(
            toml::from_str::<W>(text).unwrap().s,
            Smoothing::OneEuro {
                min_cutoff_hz: 2.0,
                beta: 1.0
            }
        );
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
