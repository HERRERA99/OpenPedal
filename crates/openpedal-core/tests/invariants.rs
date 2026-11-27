//! Property tests for the invariants listed in `docs/signal-pipeline.md`.

use openpedal_core::{
    AxisConfig, AxisPipeline, Calibration, Deadzone, OutputRange, Preset, RawRange, ResponseCurve,
    Smoothing,
};
use proptest::prelude::*;

const NATIVE: RawRange = RawRange { min: 0, max: 65535 };

fn curve_strategy() -> impl Strategy<Value = ResponseCurve> {
    prop_oneof![
        Just(ResponseCurve::Linear),
        (0.06f32..20.0).prop_map(|gamma| ResponseCurve::Gamma { gamma }),
        prop::sample::select(Preset::ALL.to_vec()).prop_map(|name| ResponseCurve::Preset { name }),
        // Random monotone point sets: sorted unique x, sorted y.
        (2usize..=10)
            .prop_flat_map(|n| {
                (
                    prop::collection::btree_set(1u16..100, n - 2),
                    prop::collection::vec(0.0f32..=1.0, n - 2),
                )
            })
            .prop_map(|(xs, mut inner)| {
                inner.sort_by(f32::total_cmp);
                let mut ys = vec![0.0];
                ys.extend(inner);
                ys.push(1.0);
                let mut x: Vec<f32> = vec![0.0];
                x.extend(xs.into_iter().map(|v| f32::from(v) / 100.0));
                x.push(1.0);
                let points = x.into_iter().zip(ys).map(|(a, b)| [a, b]).collect();
                ResponseCurve::Points { points }
            }),
    ]
}

prop_compose! {
    fn config_strategy()(
        a in 0i32..32000,
        span in 4000i32..33000,
        invert in any::<bool>(),
        lower in 0.0f32..0.4,
        upper in 0.0f32..0.4,
        curve in curve_strategy(),
        out_min in 0.0f32..0.4,
        out_max in 0.6f32..=1.0,
    ) -> AxisConfig {
        AxisConfig {
            calibration: Some(Calibration { min: a, max: a + span }),
            invert,
            deadzone: Deadzone { lower, upper },
            curve,
            output: OutputRange { min: out_min, max: out_max },
            smoothing: Smoothing::None,
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Invariant 1: output always within [0, 1], for any raw input.
    #[test]
    fn output_in_bounds(cfg in config_strategy(), raw in any::<i32>()) {
        let mut p = AxisPipeline::new(&cfg, NATIVE).unwrap();
        let y = p.process(raw);
        prop_assert!((0.0..=1.0).contains(&y), "y = {y}");
    }

    /// Invariant 2: monotone in raw (non-increasing when inverted).
    #[test]
    fn monotone_in_raw(cfg in config_strategy(), a in -10_000i32..80_000, b in -10_000i32..80_000) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let mut p = AxisPipeline::new(&cfg, NATIVE).unwrap();
        let ylo = p.process(lo);
        let yhi = p.process(hi);
        if cfg.invert {
            prop_assert!(ylo >= yhi - 1e-5, "{ylo} < {yhi}");
        } else {
            prop_assert!(yhi >= ylo - 1e-5, "{yhi} < {ylo}");
        }
    }

    /// Invariant 3: rest maps to out_min and full travel to out_max (swapped
    /// raw ends when inverted). All valid curves are anchored.
    #[test]
    fn endpoints_map_to_output_range(cfg in config_strategy()) {
        let cal = cfg.calibration.unwrap();
        let mut p = AxisPipeline::new(&cfg, NATIVE).unwrap();
        let (at_min, at_max) = (p.process(cal.min - 5), p.process(cal.max + 5));
        let (rest, full) = if cfg.invert { (at_max, at_min) } else { (at_min, at_max) };
        prop_assert!((rest - cfg.output.min).abs() < 1e-5, "rest {rest} vs {}", cfg.output.min);
        prop_assert!((full - cfg.output.max).abs() < 1e-5, "full {full} vs {}", cfg.output.max);
    }

    /// Invariant 4: every valid curve compiles to a monotone function into
    /// [0, 1] that passes through its control points.
    #[test]
    fn compiled_curve_monotone_and_interpolating(curve in curve_strategy()) {
        let c = curve.compile().unwrap();
        let s = c.sample(1001);
        for w in s.windows(2) {
            prop_assert!(w[1][1] >= w[0][1] - 1e-5);
            prop_assert!((0.0..=1.0).contains(&w[1][1]));
        }
        if let Some(points) = curve.control_points() {
            for p in points {
                prop_assert!((c.eval(p[0]) - p[1]).abs() < 1e-4, "{p:?}");
            }
        }
    }

    /// Invariant 5: EMA output stays in [0, 1] and within the range of the
    /// unsmoothed values seen so far (no overshoot).
    #[test]
    fn ema_bounded(alpha in 0.01f32..=1.0, raws in prop::collection::vec(0i32..65535, 1..200)) {
        let base = AxisConfig { deadzone: Deadzone::NONE, ..Default::default() };
        let smoothed = AxisConfig { smoothing: Smoothing::Ema { alpha }, ..base.clone() };
        let mut reference = AxisPipeline::new(&base, NATIVE).unwrap();
        let mut p = AxisPipeline::new(&smoothed, NATIVE).unwrap();
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for r in raws {
            let target = reference.process(r);
            lo = lo.min(target);
            hi = hi.max(target);
            let y = p.process(r);
            prop_assert!((0.0..=1.0).contains(&y));
            prop_assert!(y >= lo - 1e-5 && y <= hi + 1e-5, "{y} outside [{lo}, {hi}]");
        }
    }
}
