//! Response curves.
//!
//! A [`ResponseCurve`] is the user-facing (serializable) description. Before
//! it is used on the hot path it is compiled into a [`CompiledCurve`], which
//! precomputes spline tangents into fixed-size arrays. Evaluation is exact,
//! allocation-free and O(log n) with n ≤ [`MAX_POINTS`].

use serde::{Deserialize, Serialize};

use crate::config::check_unit;
use crate::error::ConfigError;

/// Maximum number of control points of a [`ResponseCurve::Points`] curve.
pub const MAX_POINTS: usize = 10;
/// Minimum number of control points of a [`ResponseCurve::Points`] curve.
pub const MIN_POINTS: usize = 2;
/// Minimum horizontal distance between consecutive control points.
pub const MIN_POINT_SPACING: f32 = 0.005;
/// Supported gamma exponent range (exclusive lower bound, inclusive upper).
pub const GAMMA_RANGE: (f32, f32) = (0.05, 20.0);

/// Named, built-in curve shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    /// `y = x`.
    Linear,
    /// More resolution at the start of the travel.
    Progressive,
    /// Reaches high output early.
    Aggressive,
    /// Gentle at both ends, steep in the middle.
    SCurve,
    /// Soft initial bite, designed for brakes and trail-braking.
    BrakeSoftStart,
    /// Brake with a load cell (it measures force): close to linear, a little
    /// softer at the very start so light trail-braking is easy to dose.
    BrakeLoadCell,
    /// Brake with a potentiometer or Hall sensor (it measures travel):
    /// strongly progressive, so most of the travel goes to light and medium
    /// braking, as a real pressure-based brake feels.
    BrakePotentiometer,
    /// Clutch: flatter around the middle of the travel, where most games put
    /// the bite point, for finer launches; quicker at both ends.
    ClutchBite,
}

impl Preset {
    /// All presets in display order.
    pub const ALL: [Preset; 8] = [
        Preset::Linear,
        Preset::Progressive,
        Preset::Aggressive,
        Preset::SCurve,
        Preset::BrakeSoftStart,
        Preset::BrakeLoadCell,
        Preset::BrakePotentiometer,
        Preset::ClutchBite,
    ];

    /// Control points defining the preset.
    pub fn points(self) -> &'static [[f32; 2]] {
        match self {
            Preset::Linear => &[[0.0, 0.0], [1.0, 1.0]],
            Preset::Progressive => &[[0.0, 0.0], [0.5, 0.3], [1.0, 1.0]],
            Preset::Aggressive => &[[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]],
            Preset::SCurve => &[[0.0, 0.0], [0.25, 0.1], [0.75, 0.9], [1.0, 1.0]],
            Preset::BrakeSoftStart => &[[0.0, 0.0], [0.3, 0.12], [0.7, 0.6], [1.0, 1.0]],
            Preset::BrakeLoadCell => &[[0.0, 0.0], [0.2, 0.14], [0.6, 0.56], [1.0, 1.0]],
            Preset::BrakePotentiometer => &[[0.0, 0.0], [0.4, 0.15], [0.75, 0.5], [1.0, 1.0]],
            Preset::ClutchBite => &[[0.0, 0.0], [0.3, 0.38], [0.7, 0.62], [1.0, 1.0]],
        }
    }

    /// Stable machine name (same as the serialized form).
    pub fn key(self) -> &'static str {
        match self {
            Preset::Linear => "linear",
            Preset::Progressive => "progressive",
            Preset::Aggressive => "aggressive",
            Preset::SCurve => "s-curve",
            Preset::BrakeSoftStart => "brake-soft-start",
            Preset::BrakeLoadCell => "brake-load-cell",
            Preset::BrakePotentiometer => "brake-potentiometer",
            Preset::ClutchBite => "clutch-bite",
        }
    }
}

/// Serializable description of a response curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ResponseCurve {
    /// `y = x`.
    #[default]
    Linear,
    /// `y = x^gamma`.
    Gamma {
        /// Exponent; > 1 is progressive, < 1 is aggressive.
        gamma: f32,
    },
    /// Monotone cubic (Fritsch–Carlson) through user control points.
    Points {
        /// `[x, y]` pairs, strictly increasing in `x`, non-decreasing in `y`.
        points: Vec<[f32; 2]>,
    },
    /// One of the built-in [`Preset`]s.
    Preset {
        /// Preset name.
        name: Preset,
    },
}

impl ResponseCurve {
    /// Validates the curve definition.
    pub fn validate(&self) -> Result<(), ConfigError> {
        match self {
            ResponseCurve::Linear | ResponseCurve::Preset { .. } => Ok(()),
            ResponseCurve::Gamma { gamma } => {
                let g = *gamma;
                if !g.is_finite() {
                    return Err(ConfigError::NotFinite("curve.gamma"));
                }
                if g > GAMMA_RANGE.0 && g <= GAMMA_RANGE.1 {
                    Ok(())
                } else {
                    Err(ConfigError::InvalidGamma(g))
                }
            }
            ResponseCurve::Points { points } => validate_points(points),
        }
    }

    /// Returns the control points this curve is equivalent to, if it is
    /// point-based (`Linear`, `Preset` and `Points`). `Gamma` returns `None`.
    pub fn control_points(&self) -> Option<Vec<[f32; 2]>> {
        match self {
            ResponseCurve::Linear => Some(Preset::Linear.points().to_vec()),
            ResponseCurve::Preset { name } => Some(name.points().to_vec()),
            ResponseCurve::Points { points } => Some(points.clone()),
            ResponseCurve::Gamma { .. } => None,
        }
    }

    /// Compiles the curve for real-time evaluation.
    ///
    /// Invalid curves are rejected; call sites that already validated may
    /// unwrap.
    pub fn compile(&self) -> Result<CompiledCurve, ConfigError> {
        self.validate()?;
        Ok(match self {
            ResponseCurve::Linear => CompiledCurve::Identity,
            ResponseCurve::Gamma { gamma } => CompiledCurve::Gamma(*gamma),
            ResponseCurve::Preset { name } => CompiledCurve::Spline(Spline::new(name.points())),
            ResponseCurve::Points { points } => CompiledCurve::Spline(Spline::new(points)),
        })
    }
}

fn validate_points(points: &[[f32; 2]]) -> Result<(), ConfigError> {
    if !(MIN_POINTS..=MAX_POINTS).contains(&points.len()) {
        return Err(ConfigError::PointCount(points.len()));
    }
    let (first, last) = (points[0], points[points.len() - 1]);
    if first != [0.0, 0.0] || last != [1.0, 1.0] {
        return Err(ConfigError::PointsNotAnchored);
    }
    for (i, p) in points.iter().enumerate() {
        check_unit("curve.points.x", p[0])?;
        check_unit("curve.points.y", p[1])?;
        if i > 0 {
            let prev = points[i - 1];
            if p[0] - prev[0] < MIN_POINT_SPACING {
                return Err(ConfigError::PointsNotIncreasing(i));
            }
            if p[1] < prev[1] {
                return Err(ConfigError::PointsNotMonotone(i));
            }
        }
    }
    Ok(())
}

/// A curve ready for allocation-free evaluation on the hot path.
///
/// The spline variant is stored inline (not boxed) on purpose: it keeps
/// cloning and evaluation free of heap allocation.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum CompiledCurve {
    /// `y = x`.
    Identity,
    /// `y = x^g`.
    Gamma(f32),
    /// Monotone cubic Hermite spline.
    Spline(Spline),
}

impl CompiledCurve {
    /// Evaluates the curve at `x` (clamped to `0..=1`). Output is in `0..=1`.
    pub fn eval(&self, x: f32) -> f32 {
        let x = if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) };
        let y = match self {
            CompiledCurve::Identity => x,
            CompiledCurve::Gamma(g) => x.powf(*g),
            CompiledCurve::Spline(s) => s.eval(x),
        };
        if y.is_finite() {
            y.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Samples `n` evenly spaced points (n ≥ 2) for drawing the curve.
    pub fn sample(&self, n: usize) -> Vec<[f32; 2]> {
        let n = n.max(2);
        (0..n)
            .map(|i| {
                let x = i as f32 / (n - 1) as f32;
                [x, self.eval(x)]
            })
            .collect()
    }
}

/// Monotone cubic Hermite spline with Fritsch–Carlson tangents.
///
/// Stored in fixed-size `f64` arrays so cloning and evaluation never
/// allocate, and so steep segments cannot overflow (review R11).
#[derive(Debug, Clone, PartialEq)]
pub struct Spline {
    n: usize,
    xs: [f64; MAX_POINTS],
    ys: [f64; MAX_POINTS],
    ms: [f64; MAX_POINTS],
}

impl Spline {
    /// Builds a spline from points with 2..=10 entries and strictly
    /// increasing x (callers validate first).
    fn new(points: &[[f32; 2]]) -> Self {
        debug_assert!((MIN_POINTS..=MAX_POINTS).contains(&points.len()));
        let n = points.len().min(MAX_POINTS);
        let mut xs = [0.0; MAX_POINTS];
        let mut ys = [0.0; MAX_POINTS];
        for (i, p) in points.iter().take(n).enumerate() {
            xs[i] = f64::from(p[0]);
            ys[i] = f64::from(p[1]);
        }
        let ms = fritsch_carlson_tangents(&xs[..n], &ys[..n]);
        Self { n, xs, ys, ms }
    }

    fn eval(&self, x: f32) -> f32 {
        let x = f64::from(x);
        let n = self.n;
        let xs = &self.xs[..n];
        if x <= xs[0] {
            return self.ys[0] as f32;
        }
        if x >= xs[n - 1] {
            return self.ys[n - 1] as f32;
        }
        // Index of the segment [xs[k], xs[k+1]] containing x.
        let k = xs.partition_point(|&xi| xi <= x) - 1;
        let h = xs[k + 1] - xs[k];
        let t = (x - xs[k]) / h;
        let t2 = t * t;
        let t3 = t2 * t;
        let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
        let h10 = t3 - 2.0 * t2 + t;
        let h01 = -2.0 * t3 + 3.0 * t2;
        let h11 = t3 - t2;
        let y = h00 * self.ys[k]
            + h10 * h * self.ms[k]
            + h01 * self.ys[k + 1]
            + h11 * h * self.ms[k + 1];
        // Clamp to the segment's y range: removes rounding overshoot and
        // guarantees a finite result.
        let (lo, hi) = (self.ys[k], self.ys[k + 1]);
        if y.is_finite() {
            y.clamp(lo, hi) as f32
        } else {
            lo as f32
        }
    }
}

/// Computes monotonicity-preserving tangents (Fritsch & Carlson, 1980).
fn fritsch_carlson_tangents(xs: &[f64], ys: &[f64]) -> [f64; MAX_POINTS] {
    let n = xs.len();
    let mut m = [0.0f64; MAX_POINTS];
    let mut d = [0.0f64; MAX_POINTS];
    for k in 0..n - 1 {
        d[k] = (ys[k + 1] - ys[k]) / (xs[k + 1] - xs[k]);
    }
    if n == 2 {
        m[0] = d[0];
        m[1] = d[0];
        return m;
    }
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for k in 1..n - 1 {
        m[k] = if d[k - 1] * d[k] <= 0.0 {
            0.0
        } else {
            f64::midpoint(d[k - 1], d[k])
        };
    }
    for k in 0..n - 1 {
        if d[k] == 0.0 {
            m[k] = 0.0;
            m[k + 1] = 0.0;
            continue;
        }
        let a = m[k] / d[k];
        let b = m[k + 1] / d[k];
        let s = a * a + b * b;
        if s > 9.0 {
            let tau = 3.0 / s.sqrt();
            m[k] = tau * a * d[k];
            m[k + 1] = tau * b * d[k];
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pedal_type_presets_are_valid_and_shaped() {
        for p in [
            Preset::BrakeLoadCell,
            Preset::BrakePotentiometer,
            Preset::ClutchBite,
        ] {
            let c = ResponseCurve::Preset { name: p }.compile().unwrap();
            assert_eq!(c.eval(0.0), 0.0, "{p:?}");
            assert!((c.eval(1.0) - 1.0).abs() < 1e-6, "{p:?}");
            let samples: Vec<f32> = (0..=100).map(|i| c.eval(i as f32 / 100.0)).collect();
            assert!(samples.windows(2).all(|w| w[1] >= w[0]), "{p:?} monotone");
        }
        let eval = |p: Preset, x: f32| ResponseCurve::Preset { name: p }.compile().unwrap().eval(x);
        // The potentiometer brake is more progressive than the load-cell one.
        assert!(eval(Preset::BrakePotentiometer, 0.5) < eval(Preset::BrakeLoadCell, 0.5) - 0.2);
        // The clutch is flatter in the middle than linear.
        let mid_slope = (eval(Preset::ClutchBite, 0.55) - eval(Preset::ClutchBite, 0.45)) / 0.1;
        assert!(mid_slope < 0.8, "{mid_slope}");
        assert_eq!(Preset::ClutchBite.key(), "clutch-bite");
        assert_eq!(Preset::ALL.len(), 8);
    }

    fn is_monotone(c: &CompiledCurve) -> bool {
        let s = c.sample(2001);
        s.windows(2).all(|w| w[1][1] >= w[0][1] - 1e-6)
    }

    #[test]
    fn linear_is_identity() {
        let c = ResponseCurve::Linear.compile().unwrap();
        for x in [0.0, 0.25, 0.5, 1.0] {
            assert_eq!(c.eval(x), x);
        }
    }

    #[test]
    fn eval_clamps_input_and_handles_nan() {
        let c = ResponseCurve::Linear.compile().unwrap();
        assert_eq!(c.eval(-3.0), 0.0);
        assert_eq!(c.eval(3.0), 1.0);
        assert_eq!(c.eval(f32::NAN), 0.0);
    }

    #[test]
    fn gamma_values() {
        let c = ResponseCurve::Gamma { gamma: 2.0 }.compile().unwrap();
        assert!((c.eval(0.5) - 0.25).abs() < 1e-6);
        assert_eq!(c.eval(0.0), 0.0);
        assert_eq!(c.eval(1.0), 1.0);
        let soft = ResponseCurve::Gamma { gamma: 0.5 }.compile().unwrap();
        assert!((soft.eval(0.25) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn gamma_validation() {
        assert!(ResponseCurve::Gamma { gamma: 0.05 }.validate().is_err());
        assert!(ResponseCurve::Gamma { gamma: 0.06 }.validate().is_ok());
        assert!(ResponseCurve::Gamma { gamma: 20.0 }.validate().is_ok());
        assert!(ResponseCurve::Gamma { gamma: 20.1 }.validate().is_err());
        assert!(matches!(
            ResponseCurve::Gamma { gamma: f32::NAN }.validate(),
            Err(ConfigError::NotFinite(_))
        ));
        assert!(ResponseCurve::Gamma { gamma: -1.0 }.compile().is_err());
    }

    #[test]
    fn points_validation_errors() {
        let one = ResponseCurve::Points {
            points: vec![[0.0, 0.0]],
        };
        assert_eq!(one.validate(), Err(ConfigError::PointCount(1)));
        let many = ResponseCurve::Points {
            points: (0..11)
                .map(|i| [i as f32 / 10.0, i as f32 / 10.0])
                .collect(),
        };
        assert_eq!(many.validate(), Err(ConfigError::PointCount(11)));
        let dup_x = ResponseCurve::Points {
            points: vec![[0.0, 0.0], [0.5, 0.2], [0.5, 0.3], [1.0, 1.0]],
        };
        assert_eq!(dup_x.validate(), Err(ConfigError::PointsNotIncreasing(2)));
        let dip = ResponseCurve::Points {
            points: vec![[0.0, 0.0], [0.5, 0.6], [0.7, 0.4], [1.0, 1.0]],
        };
        assert_eq!(dip.validate(), Err(ConfigError::PointsNotMonotone(2)));
        let out = ResponseCurve::Points {
            points: vec![[0.0, 0.0], [1.2, 1.1], [1.0, 1.0]],
        };
        assert!(matches!(
            out.validate(),
            Err(ConfigError::OutOfUnitRange { .. })
        ));
    }

    #[test]
    fn points_must_be_anchored() {
        for pts in [
            vec![[0.0, 0.25], [1.0, 1.0]],
            vec![[0.0, 0.0], [1.0, 0.75]],
            vec![[0.1, 0.0], [1.0, 1.0]],
            vec![[0.0, 0.0], [0.9, 1.0]],
        ] {
            assert_eq!(
                ResponseCurve::Points { points: pts }.validate(),
                Err(ConfigError::PointsNotAnchored)
            );
        }
    }

    #[test]
    fn spline_passes_through_control_points() {
        let pts = vec![[0.0, 0.0], [0.3, 0.12], [0.7, 0.6], [1.0, 1.0]];
        let c = ResponseCurve::Points {
            points: pts.clone(),
        }
        .compile()
        .unwrap();
        for p in pts {
            assert!((c.eval(p[0]) - p[1]).abs() < 1e-5, "{p:?}");
        }
    }

    #[test]
    fn spline_two_points_is_linear() {
        let c = ResponseCurve::Points {
            points: vec![[0.0, 0.0], [1.0, 1.0]],
        }
        .compile()
        .unwrap();
        for x in [0.0, 0.1, 0.5, 0.9, 1.0] {
            assert!((c.eval(x) - x).abs() < 1e-6);
        }
    }

    #[test]
    fn raw_spline_clamps_outside_knots() {
        // Spline::new is internal and accepts unanchored knots; eval must be
        // flat outside them.
        let s = Spline::new(&[[0.2, 0.1], [0.8, 0.9]]);
        assert_eq!(s.eval(0.0), 0.1);
        assert_eq!(s.eval(1.0), 0.9);
        assert!((s.eval(0.5) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn spline_flat_segment_stays_flat() {
        let c = ResponseCurve::Points {
            points: vec![[0.0, 0.0], [0.3, 0.5], [0.6, 0.5], [1.0, 1.0]],
        }
        .compile()
        .unwrap();
        for i in 0..=30 {
            let x = 0.3 + 0.3 * i as f32 / 30.0;
            assert!((c.eval(x) - 0.5).abs() < 1e-5, "x={x}");
        }
        assert!(is_monotone(&c));
    }

    #[test]
    fn steep_spline_is_monotone() {
        let c = ResponseCurve::Points {
            points: vec![[0.0, 0.0], [0.49, 0.0], [0.51, 1.0], [1.0, 1.0]],
        }
        .compile()
        .unwrap();
        assert!(is_monotone(&c));
        assert!(c.sample(500).iter().all(|p| (0.0..=1.0).contains(&p[1])));
    }

    #[test]
    fn every_preset_is_valid_monotone_and_anchored() {
        for p in Preset::ALL {
            let curve = ResponseCurve::Preset { name: p };
            assert!(curve.validate().is_ok(), "{p:?}");
            let c = curve.compile().unwrap();
            assert!(is_monotone(&c), "{p:?}");
            assert_eq!(c.eval(0.0), 0.0, "{p:?}");
            assert_eq!(c.eval(1.0), 1.0, "{p:?}");
        }
    }

    #[test]
    fn preset_shapes() {
        let prog = ResponseCurve::Preset {
            name: Preset::Progressive,
        }
        .compile()
        .unwrap();
        let aggr = ResponseCurve::Preset {
            name: Preset::Aggressive,
        }
        .compile()
        .unwrap();
        assert!(prog.eval(0.5) < 0.5);
        assert!(aggr.eval(0.5) > 0.5);
    }

    #[test]
    fn preset_keys_match_serde() {
        #[derive(Serialize)]
        struct W {
            p: Preset,
        }
        for p in Preset::ALL {
            let s = toml::to_string(&W { p }).unwrap();
            assert_eq!(s.trim(), format!("p = \"{}\"", p.key()));
        }
    }

    #[test]
    fn control_points() {
        assert_eq!(
            ResponseCurve::Linear.control_points().unwrap(),
            vec![[0.0, 0.0], [1.0, 1.0]]
        );
        assert_eq!(
            ResponseCurve::Preset {
                name: Preset::SCurve
            }
            .control_points()
            .unwrap()
            .len(),
            4
        );
        assert!(
            ResponseCurve::Gamma { gamma: 2.0 }
                .control_points()
                .is_none()
        );
    }

    #[test]
    fn sample_has_requested_length_and_endpoints() {
        let c = ResponseCurve::Gamma { gamma: 2.0 }.compile().unwrap();
        let s = c.sample(5);
        assert_eq!(s.len(), 5);
        assert_eq!(s[0], [0.0, 0.0]);
        assert_eq!(s[4], [1.0, 1.0]);
        assert_eq!(c.sample(0).len(), 2);
    }

    #[test]
    fn serde_forms() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct W {
            curve: ResponseCurve,
        }
        let w: W =
            toml::from_str(r#"curve = { kind = "preset", name = "brake-soft-start" }"#).unwrap();
        assert_eq!(
            w.curve,
            ResponseCurve::Preset {
                name: Preset::BrakeSoftStart
            }
        );
        let w: W = toml::from_str(r#"curve = { kind = "points", points = [[0.0,0.0],[1.0,1.0]] }"#)
            .unwrap();
        assert!(matches!(w.curve, ResponseCurve::Points { .. }));
        let w: W = toml::from_str(r#"curve = { kind = "gamma", gamma = 1.8 }"#).unwrap();
        assert_eq!(w.curve, ResponseCurve::Gamma { gamma: 1.8 });
        assert!(toml::from_str::<W>(r#"curve = { kind = "wobbly" }"#).is_err());
    }

    #[test]
    fn closely_spaced_points_rejected_and_extreme_spline_finite() {
        // Review R11: (1e-40, 0.5) used to overflow to NaN.
        let tiny = ResponseCurve::Points {
            points: vec![[0.0, 0.0], [1e-40, 0.5], [1.0, 1.0]],
        };
        assert_eq!(tiny.validate(), Err(ConfigError::PointsNotIncreasing(1)));
        // Even unvalidated extreme knots evaluate to finite values.
        let s = Spline::new(&[[0.0, 0.0], [1e-40, 0.5], [1.0, 1.0]]);
        for x in [0.0, 1e-41, 0.25, 0.5, 0.999, 1.0] {
            assert!(s.eval(x).is_finite(), "x={x}");
        }
        let ok = ResponseCurve::Points {
            points: vec![[0.0, 0.0], [MIN_POINT_SPACING, 0.5], [1.0, 1.0]],
        };
        let c = ok.compile().unwrap();
        assert!(c.sample(1000).iter().all(|p| p[1].is_finite()));
    }

    #[test]
    fn tangents_two_points() {
        let m = fritsch_carlson_tangents(&[0.0, 1.0], &[0.0, 0.5]);
        assert_eq!(&m[..2], &[0.5, 0.5]);
    }

    #[test]
    fn tangents_zero_at_local_flat() {
        let m = fritsch_carlson_tangents(&[0.0, 0.5, 1.0], &[0.0, 0.5, 0.5]);
        assert_eq!(m[1], 0.0);
        assert_eq!(m[2], 0.0);
    }
}
