use serde::{Deserialize, Serialize};

use crate::curve::ResponseCurve;
use crate::error::ConfigError;

/// Observed physical travel of an axis, in raw device units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Calibration {
    /// Raw value at rest (or at the low end of travel).
    pub min: i32,
    /// Raw value when fully pressed (or at the high end of travel).
    pub max: i32,
}

impl Calibration {
    /// Validates that `min < max`.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.min < self.max {
            Ok(())
        } else {
            Err(ConfigError::InvalidCalibration {
                min: self.min,
                max: self.max,
            })
        }
    }

    /// Maps a raw value into `0.0..=1.0` (clamped).
    pub fn normalize(&self, raw: i32) -> f32 {
        let span = (i64::from(self.max) - i64::from(self.min)) as f64;
        if span <= 0.0 {
            return 0.0;
        }
        let x = (i64::from(raw) - i64::from(self.min)) as f64 / span;
        x.clamp(0.0, 1.0) as f32
    }
}

/// Lower and upper dead zones as fractions of the calibrated travel.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deadzone {
    /// Fraction ignored at the start of travel (absorbs resting noise).
    pub lower: f32,
    /// Fraction ignored at the end of travel (guarantees reaching 100 %).
    pub upper: f32,
}

impl Default for Deadzone {
    fn default() -> Self {
        Self {
            lower: 0.02,
            upper: 0.02,
        }
    }
}

impl Deadzone {
    /// No dead zone at all.
    pub const NONE: Deadzone = Deadzone {
        lower: 0.0,
        upper: 0.0,
    };

    /// Validates ranges and that `lower + upper < 0.9`.
    pub fn validate(&self) -> Result<(), ConfigError> {
        check_unit("deadzone.lower", self.lower)?;
        check_unit("deadzone.upper", self.upper)?;
        if self.lower + self.upper >= 0.9 {
            return Err(ConfigError::DeadzoneTooLarge {
                lower: self.lower,
                upper: self.upper,
            });
        }
        Ok(())
    }

    /// Applies the dead zones to a normalized value.
    pub fn apply(&self, x: f32) -> f32 {
        let usable = 1.0 - self.lower - self.upper;
        if usable <= 0.0 {
            return if x >= 0.5 { 1.0 } else { 0.0 };
        }
        ((x - self.lower) / usable).clamp(0.0, 1.0)
    }
}

/// Final output range the processed value is scaled into.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputRange {
    /// Output when the pedal is at rest.
    pub min: f32,
    /// Output when the pedal is fully pressed.
    pub max: f32,
}

impl Default for OutputRange {
    fn default() -> Self {
        Self { min: 0.0, max: 1.0 }
    }
}

impl OutputRange {
    /// Validates that both ends are in `0..=1` and `min < max`.
    pub fn validate(&self) -> Result<(), ConfigError> {
        check_unit("output.min", self.min)?;
        check_unit("output.max", self.max)?;
        if self.min >= self.max {
            return Err(ConfigError::InvalidOutputRange {
                min: self.min,
                max: self.max,
            });
        }
        Ok(())
    }

    /// Scales `y ∈ [0,1]` into `[min, max]`.
    pub fn apply(&self, y: f32) -> f32 {
        (self.min + y.clamp(0.0, 1.0) * (self.max - self.min)).clamp(0.0, 1.0)
    }
}

/// Optional output smoothing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Smoothing {
    /// No smoothing (no added latency).
    #[default]
    None,
    /// Exponential moving average `s += alpha * (y - s)`.
    Ema {
        /// Smoothing factor in `(0, 1]`; `1.0` disables smoothing.
        alpha: f32,
    },
    /// One Euro filter (Casiez et al., 2012): a low-pass whose cut-off rises
    /// with the speed of the pedal, so it smooths jitter at rest and adds
    /// almost no lag on fast presses.
    OneEuro {
        /// Cut-off at rest, in Hz (`0.05..=100`): lower is smoother.
        min_cutoff_hz: f32,
        /// How fast the cut-off rises with speed (`0..=100`, per unit/s).
        beta: f32,
    },
    /// Median of the last 3 samples: removes single-sample spikes (worn
    /// potentiometers) at the cost of one sample of delay.
    Median3,
}

/// Valid range of [`Smoothing::OneEuro`]'s `min_cutoff_hz`.
pub const ONE_EURO_CUTOFF_RANGE: (f32, f32) = (0.05, 100.0);
/// Valid range of [`Smoothing::OneEuro`]'s `beta`.
pub const ONE_EURO_BETA_RANGE: (f32, f32) = (0.0, 100.0);

impl Smoothing {
    /// Validates the smoothing parameters.
    pub fn validate(&self) -> Result<(), ConfigError> {
        match *self {
            Smoothing::None | Smoothing::Median3 => Ok(()),
            Smoothing::OneEuro {
                min_cutoff_hz,
                beta,
            } => {
                if !min_cutoff_hz.is_finite() {
                    return Err(ConfigError::NotFinite("smoothing.min_cutoff_hz"));
                }
                if !beta.is_finite() {
                    return Err(ConfigError::NotFinite("smoothing.beta"));
                }
                let (c0, c1) = ONE_EURO_CUTOFF_RANGE;
                let (b0, b1) = ONE_EURO_BETA_RANGE;
                if (c0..=c1).contains(&min_cutoff_hz) && (b0..=b1).contains(&beta) {
                    Ok(())
                } else {
                    Err(ConfigError::InvalidOneEuro {
                        min_cutoff_hz,
                        beta,
                    })
                }
            }
            Smoothing::Ema { alpha } => {
                if !alpha.is_finite() {
                    return Err(ConfigError::NotFinite("smoothing.alpha"));
                }
                if alpha > 0.0 && alpha <= 1.0 {
                    Ok(())
                } else {
                    Err(ConfigError::InvalidAlpha(alpha))
                }
            }
        }
    }

    /// Estimated time constant added by this filter, in milliseconds, at the
    /// given polling rate. Returns `0.0` for no smoothing.
    ///
    /// For an EMA the time constant is `-T / ln(1 - alpha)` where `T` is the
    /// sample period. For the One Euro filter it is the time constant at rest,
    /// `1 / (2π · min_cutoff)` (the worst case: it shrinks as the pedal
    /// moves faster). The median adds one sample period.
    pub fn estimated_latency_ms(&self, polling_rate_hz: f32) -> f32 {
        match *self {
            Smoothing::None => 0.0,
            Smoothing::Median3 => {
                if polling_rate_hz.is_finite() && polling_rate_hz > 0.0 {
                    1000.0 / polling_rate_hz
                } else {
                    0.0
                }
            }
            Smoothing::OneEuro { min_cutoff_hz, .. } => {
                if min_cutoff_hz.is_finite() && min_cutoff_hz > 0.0 {
                    1000.0 / (std::f32::consts::TAU * min_cutoff_hz)
                } else {
                    0.0
                }
            }
            Smoothing::Ema { alpha } => {
                if alpha >= 1.0 || alpha <= 0.0 || polling_rate_hz <= 0.0 {
                    return 0.0;
                }
                if !polling_rate_hz.is_finite() {
                    return 0.0;
                }
                // ln(1 - alpha) via ln_1p in f64, so tiny alphas do not round
                // to ln(1) = 0 (review R17).
                let period_ms = 1000.0 / f64::from(polling_rate_hz);
                let tau = -period_ms / (-f64::from(alpha)).ln_1p();
                if tau.is_finite() {
                    tau.min(f64::from(f32::MAX)) as f32
                } else {
                    f32::MAX
                }
            }
        }
    }
}

/// How processed values reach games (see ADR-0004).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BackendPreference {
    /// On-device if supported, otherwise a virtual device.
    Auto,
    /// Always use a virtual device (vJoy + HidHide).
    Virtual,
    /// Write settings into the device (only if supported).
    OnDevice,
    /// Read and display only; games keep reading the physical device.
    #[default]
    MonitorOnly,
}

/// Complete per-axis configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AxisConfig {
    /// Calibrated travel. `None` means "use the device's native range".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calibration: Option<Calibration>,
    /// Reverse the direction of travel.
    pub invert: bool,
    /// Dead zones.
    pub deadzone: Deadzone,
    /// Response curve.
    pub curve: ResponseCurve,
    /// Output range.
    pub output: OutputRange,
    /// Output smoothing.
    pub smoothing: Smoothing,
}

impl AxisConfig {
    /// Validates every part of the configuration.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if let Some(c) = &self.calibration {
            c.validate()?;
        }
        self.deadzone.validate()?;
        self.curve.validate()?;
        self.output.validate()?;
        self.smoothing.validate()?;
        Ok(())
    }
}

/// A partial [`AxisConfig`]: only the fields a profile explicitly sets.
///
/// Profiles store overrides so that omitted fields keep inheriting the
/// device definition's defaults (review R16). Each field is atomic: a
/// present `deadzone` replaces the whole dead-zone pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AxisOverride {
    /// Calibration override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration: Option<Calibration>,
    /// Invert override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invert: Option<bool>,
    /// Dead-zone override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadzone: Option<Deadzone>,
    /// Curve override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<ResponseCurve>,
    /// Output-range override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<OutputRange>,
    /// Smoothing override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smoothing: Option<Smoothing>,
}

impl AxisOverride {
    /// Computes the override to save after the user edited a configuration
    /// (review R26).
    ///
    /// * `base` – what the axis resolves to **without** this override
    ///   (definition default + inherited calibration).
    /// * `edited` – the configuration shown in the editor.
    /// * `previous` – the override stored before editing.
    ///
    /// A field that was already overridden stays overridden (with the new
    /// value). Any other field becomes an override only if it now differs
    /// from `base`. An inherited calibration therefore stays inherited unless
    /// the user actually changed it.
    pub fn from_edit(base: &AxisConfig, edited: &AxisConfig, previous: &AxisOverride) -> Self {
        fn pick<T: PartialEq + Clone>(prev: Option<&T>, base: &T, edited: &T) -> Option<T> {
            if prev.is_some() || edited != base {
                Some(edited.clone())
            } else {
                None
            }
        }
        Self {
            calibration: if previous.calibration.is_some() || edited.calibration != base.calibration
            {
                edited.calibration
            } else {
                None
            },
            invert: pick(previous.invert.as_ref(), &base.invert, &edited.invert),
            deadzone: pick(previous.deadzone.as_ref(), &base.deadzone, &edited.deadzone),
            curve: pick(previous.curve.as_ref(), &base.curve, &edited.curve),
            output: pick(previous.output.as_ref(), &base.output, &edited.output),
            smoothing: pick(
                previous.smoothing.as_ref(),
                &base.smoothing,
                &edited.smoothing,
            ),
        }
    }

    /// Whether no field is overridden.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Applies the override on top of `base`.
    pub fn apply(&self, base: &AxisConfig) -> AxisConfig {
        AxisConfig {
            calibration: self.calibration.or(base.calibration),
            invert: self.invert.unwrap_or(base.invert),
            deadzone: self.deadzone.unwrap_or(base.deadzone),
            curve: self.curve.clone().unwrap_or_else(|| base.curve.clone()),
            output: self.output.unwrap_or(base.output),
            smoothing: self.smoothing.unwrap_or(base.smoothing),
        }
    }

    /// Validates every present field.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if let Some(c) = &self.calibration {
            c.validate()?;
        }
        if let Some(d) = &self.deadzone {
            d.validate()?;
        }
        if let Some(c) = &self.curve {
            c.validate()?;
        }
        if let Some(o) = &self.output {
            o.validate()?;
        }
        if let Some(s) = &self.smoothing {
            s.validate()?;
        }
        Ok(())
    }
}

pub(crate) fn check_unit(field: &'static str, v: f32) -> Result<(), ConfigError> {
    if !v.is_finite() {
        return Err(ConfigError::NotFinite(field));
    }
    if (0.0..=1.0).contains(&v) {
        Ok(())
    } else {
        Err(ConfigError::OutOfUnitRange { field, value: v })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_validate() {
        assert!(Calibration { min: 0, max: 1 }.validate().is_ok());
        assert!(matches!(
            Calibration { min: 5, max: 5 }.validate(),
            Err(ConfigError::InvalidCalibration { .. })
        ));
        assert!(Calibration { min: 9, max: 1 }.validate().is_err());
    }

    #[test]
    fn calibration_normalize_endpoints_and_clamp() {
        let c = Calibration { min: 100, max: 300 };
        assert_eq!(c.normalize(100), 0.0);
        assert_eq!(c.normalize(300), 1.0);
        assert_eq!(c.normalize(200), 0.5);
        assert_eq!(c.normalize(-1000), 0.0);
        assert_eq!(c.normalize(10_000), 1.0);
    }

    #[test]
    fn calibration_normalize_degenerate_is_zero() {
        assert_eq!(Calibration { min: 5, max: 5 }.normalize(7), 0.0);
        assert_eq!(Calibration { min: 9, max: 1 }.normalize(7), 0.0);
    }

    #[test]
    fn calibration_normalize_extreme_values() {
        let c = Calibration {
            min: i32::MIN,
            max: i32::MAX,
        };
        assert_eq!(c.normalize(i32::MIN), 0.0);
        assert_eq!(c.normalize(i32::MAX), 1.0);
    }

    #[test]
    fn deadzone_default_and_validate() {
        assert!(Deadzone::default().validate().is_ok());
        assert!(Deadzone::NONE.validate().is_ok());
        assert!(matches!(
            Deadzone {
                lower: 0.5,
                upper: 0.4
            }
            .validate(),
            Err(ConfigError::DeadzoneTooLarge { .. })
        ));
        assert!(matches!(
            Deadzone {
                lower: -0.1,
                upper: 0.0
            }
            .validate(),
            Err(ConfigError::OutOfUnitRange { .. })
        ));
        assert!(matches!(
            Deadzone {
                lower: f32::NAN,
                upper: 0.0
            }
            .validate(),
            Err(ConfigError::NotFinite(_))
        ));
    }

    #[test]
    fn deadzone_apply() {
        let d = Deadzone {
            lower: 0.1,
            upper: 0.1,
        };
        assert_eq!(d.apply(0.0), 0.0);
        assert_eq!(d.apply(0.1), 0.0);
        assert!((d.apply(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(d.apply(0.9), 1.0);
        assert_eq!(d.apply(1.0), 1.0);
        assert_eq!(Deadzone::NONE.apply(0.37), 0.37);
    }

    #[test]
    fn deadzone_apply_degenerate_is_step() {
        let d = Deadzone {
            lower: 0.5,
            upper: 0.5,
        };
        assert_eq!(d.apply(0.2), 0.0);
        assert_eq!(d.apply(0.8), 1.0);
    }

    #[test]
    fn output_range_validate_and_apply() {
        let o = OutputRange { min: 0.0, max: 0.8 };
        assert!(o.validate().is_ok());
        assert_eq!(o.apply(0.0), 0.0);
        assert!((o.apply(1.0) - 0.8).abs() < 1e-6);
        assert!((o.apply(0.5) - 0.4).abs() < 1e-6);
        assert_eq!(o.apply(2.0), 0.8);
        assert!(OutputRange { min: 0.5, max: 0.5 }.validate().is_err());
        assert!(OutputRange { min: 0.0, max: 1.5 }.validate().is_err());
        assert_eq!(OutputRange::default(), OutputRange { min: 0.0, max: 1.0 });
    }

    #[test]
    fn smoothing_validate() {
        assert!(Smoothing::None.validate().is_ok());
        assert!(Smoothing::Ema { alpha: 1.0 }.validate().is_ok());
        assert!(Smoothing::Ema { alpha: 0.01 }.validate().is_ok());
        assert!(matches!(
            Smoothing::Ema { alpha: 0.0 }.validate(),
            Err(ConfigError::InvalidAlpha(_))
        ));
        assert!(Smoothing::Ema { alpha: 1.1 }.validate().is_err());
        assert!(matches!(
            Smoothing::Ema {
                alpha: f32::INFINITY
            }
            .validate(),
            Err(ConfigError::NotFinite(_))
        ));
    }

    #[test]
    fn smoothing_latency_estimate() {
        assert_eq!(Smoothing::None.estimated_latency_ms(1000.0), 0.0);
        assert_eq!(
            Smoothing::Ema { alpha: 1.0 }.estimated_latency_ms(1000.0),
            0.0
        );
        assert_eq!(Smoothing::Ema { alpha: 0.5 }.estimated_latency_ms(0.0), 0.0);
        let l = Smoothing::Ema { alpha: 0.5 }.estimated_latency_ms(1000.0);
        // -1 / ln(0.5) ≈ 1.4427 ms
        assert!((l - std::f32::consts::LOG2_E).abs() < 1e-3, "{l}");
        let slower = Smoothing::Ema { alpha: 0.1 }.estimated_latency_ms(1000.0);
        assert!(slower > l);
        // Review R17: tiny alpha stays positive and finite (~1e8 ms).
        let tiny = Smoothing::Ema { alpha: 1e-8 }.estimated_latency_ms(1000.0);
        assert!(tiny.is_finite() && tiny > 9.0e7 && tiny < 1.1e8, "{tiny}");
        assert_eq!(
            Smoothing::Ema { alpha: 0.5 }.estimated_latency_ms(f32::INFINITY),
            0.0
        );
        assert_eq!(
            Smoothing::Ema { alpha: 0.5 }.estimated_latency_ms(f32::NAN),
            0.0
        );
    }

    #[test]
    fn axis_config_default_is_valid() {
        let c = AxisConfig::default();
        assert!(c.validate().is_ok());
        assert!(c.calibration.is_none());
        assert!(!c.invert);
    }

    #[test]
    fn axis_config_validate_propagates_each_part() {
        let mut c = AxisConfig {
            calibration: Some(Calibration { min: 3, max: 1 }),
            ..Default::default()
        };
        assert!(matches!(
            c.validate(),
            Err(ConfigError::InvalidCalibration { .. })
        ));
        c.calibration = None;
        c.deadzone.lower = 2.0;
        assert!(c.validate().is_err());
        c.deadzone = Deadzone::default();
        c.curve = ResponseCurve::Gamma { gamma: 0.0 };
        assert!(c.validate().is_err());
        c.curve = ResponseCurve::Linear;
        c.output = OutputRange { min: 1.0, max: 0.0 };
        assert!(c.validate().is_err());
        c.output = OutputRange::default();
        c.smoothing = Smoothing::Ema { alpha: 0.0 };
        assert!(c.validate().is_err());
    }

    #[test]
    fn axis_config_toml_round_trip_and_defaults() {
        let c = AxisConfig {
            calibration: Some(Calibration { min: 10, max: 900 }),
            invert: true,
            deadzone: Deadzone {
                lower: 0.03,
                upper: 0.01,
            },
            curve: ResponseCurve::Gamma { gamma: 1.5 },
            output: OutputRange { min: 0.0, max: 0.9 },
            smoothing: Smoothing::Ema { alpha: 0.5 },
        };
        let s = toml::to_string(&c).unwrap();
        let back: AxisConfig = toml::from_str(&s).unwrap();
        assert_eq!(back, c);

        let partial: AxisConfig = toml::from_str("invert = true").unwrap();
        assert!(partial.invert);
        assert_eq!(partial.deadzone, Deadzone::default());
        assert_eq!(partial.curve, ResponseCurve::Linear);
    }

    #[test]
    fn override_apply_keeps_omitted_fields() {
        let base = AxisConfig {
            deadzone: Deadzone {
                lower: 0.03,
                upper: 0.03,
            },
            curve: ResponseCurve::Gamma { gamma: 2.0 },
            calibration: Some(Calibration { min: 1, max: 9 }),
            ..Default::default()
        };
        let o = AxisOverride {
            invert: Some(true),
            ..Default::default()
        };
        let r = o.apply(&base);
        assert!(r.invert);
        assert_eq!(r.deadzone, base.deadzone);
        assert_eq!(r.curve, base.curve);
        assert_eq!(r.calibration, base.calibration);
        assert!(AxisOverride::default().is_empty());
        assert!(!o.is_empty());
        assert_eq!(AxisOverride::default().apply(&base), base);
    }

    #[test]
    fn from_edit_keeps_inherited_calibration() {
        // Review R26: editing only the curve must not pin the inherited
        // device calibration.
        let base = AxisConfig {
            calibration: Some(Calibration { min: 0, max: 100 }),
            ..Default::default()
        };
        let mut edited = base.clone();
        edited.curve = ResponseCurve::Gamma { gamma: 2.0 };
        let o = AxisOverride::from_edit(&base, &edited, &AxisOverride::default());
        assert_eq!(o.calibration, None);
        assert_eq!(o.curve, Some(ResponseCurve::Gamma { gamma: 2.0 }));
        assert_eq!(o.deadzone, None, "unchanged fields stay inherited");
        // A later device-default calibration change still reaches it.
        let new_base = AxisConfig {
            calibration: Some(Calibration { min: 5, max: 90 }),
            ..base.clone()
        };
        assert_eq!(
            o.apply(&new_base).calibration,
            Some(Calibration { min: 5, max: 90 })
        );
    }

    #[test]
    fn from_edit_keeps_explicit_fields_explicit() {
        let base = AxisConfig::default();
        let previous = AxisOverride {
            invert: Some(true),
            calibration: Some(Calibration { min: 1, max: 2 }),
            ..Default::default()
        };
        // The user set invert back to the base value: it stays an explicit
        // override (with the new value), as does the calibration.
        let edited = AxisConfig {
            invert: false,
            calibration: Some(Calibration { min: 1, max: 2 }),
            ..Default::default()
        };
        let o = AxisOverride::from_edit(&base, &edited, &previous);
        assert_eq!(o.invert, Some(false));
        assert_eq!(o.calibration, Some(Calibration { min: 1, max: 2 }));
        // Changing calibration explicitly creates an override.
        let edited2 = AxisConfig {
            calibration: Some(Calibration { min: 3, max: 4 }),
            ..Default::default()
        };
        let o2 = AxisOverride::from_edit(&base, &edited2, &AxisOverride::default());
        assert_eq!(o2.calibration, Some(Calibration { min: 3, max: 4 }));
        assert!(AxisOverride::from_edit(&base, &base, &AxisOverride::default()).is_empty());
    }

    #[test]
    fn override_validate_and_serde() {
        let bad = AxisOverride {
            deadzone: Some(Deadzone {
                lower: 0.5,
                upper: 0.5,
            }),
            ..Default::default()
        };
        assert!(bad.validate().is_err());
        for o in [
            AxisOverride {
                calibration: Some(Calibration { min: 3, max: 3 }),
                ..Default::default()
            },
            AxisOverride {
                curve: Some(ResponseCurve::Gamma { gamma: 0.0 }),
                ..Default::default()
            },
            AxisOverride {
                output: Some(OutputRange { min: 1.0, max: 0.0 }),
                ..Default::default()
            },
            AxisOverride {
                smoothing: Some(Smoothing::Ema { alpha: 2.0 }),
                ..Default::default()
            },
        ] {
            assert!(o.validate().is_err(), "{o:?}");
        }
        assert!(AxisOverride::default().validate().is_ok());
        let partial: AxisOverride = toml::from_str("invert = true").unwrap();
        assert_eq!(partial.invert, Some(true));
        assert_eq!(partial.curve, None);
        assert_eq!(
            toml::to_string(&AxisOverride::default()).unwrap().trim(),
            ""
        );
    }

    #[test]
    fn backend_preference_serde_and_default() {
        #[derive(Serialize, Deserialize)]
        struct W {
            b: BackendPreference,
        }
        assert_eq!(BackendPreference::default(), BackendPreference::MonitorOnly);
        for (b, s) in [
            (BackendPreference::Auto, "auto"),
            (BackendPreference::Virtual, "virtual"),
            (BackendPreference::OnDevice, "on-device"),
            (BackendPreference::MonitorOnly, "monitor-only"),
        ] {
            assert_eq!(
                toml::to_string(&W { b }).unwrap().trim(),
                format!("b = \"{s}\"")
            );
        }
    }

    #[test]
    fn check_unit_bounds() {
        assert!(check_unit("x", 0.0).is_ok());
        assert!(check_unit("x", 1.0).is_ok());
        assert!(check_unit("x", 1.0001).is_err());
        assert!(check_unit("x", f32::NEG_INFINITY).is_err());
    }
}
