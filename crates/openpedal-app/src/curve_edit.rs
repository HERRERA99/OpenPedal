//! Pure geometry for the interactive curve editor.
//!
//! Point curves are always anchored at (0,0) and (1,1), have 2–10 points,
//! strictly increasing x with at least [`MIN_POINT_SPACING`], and
//! non-decreasing y. Every function here preserves those invariants, so the
//! result always passes `ResponseCurve::validate`.

use openpedal_core::{MAX_POINTS, MIN_POINT_SPACING};

/// Hit radius for grabbing a point, in normalized units.
pub const GRAB_RADIUS: f32 = 0.06;

/// Index of the point closest to `(x, y)` within `radius`, if any.
pub fn nearest_point(points: &[[f32; 2]], x: f32, y: f32, radius: f32) -> Option<usize> {
    points
        .iter()
        .enumerate()
        .map(|(i, p)| (i, (p[0] - x).hypot(p[1] - y)))
        .filter(|(_, d)| *d <= radius)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Moves point `idx` towards `(x, y)`, clamped so the curve stays valid.
/// The anchored end points never move.
pub fn move_point(points: &[[f32; 2]], idx: usize, x: f32, y: f32) -> Vec<[f32; 2]> {
    let mut out = points.to_vec();
    if idx == 0 || idx + 1 >= points.len() {
        return out;
    }
    let (prev, next) = (points[idx - 1], points[idx + 1]);
    // Keep a safety margin above the validation minimum so float rounding
    // can never produce spacing just below it.
    let gap = MIN_POINT_SPACING * 1.01;
    let lo_x = prev[0] + gap;
    let hi_x = next[0] - gap;
    let nx = if lo_x <= hi_x {
        x.clamp(lo_x, hi_x)
    } else {
        points[idx][0]
    };
    let ny = y.clamp(prev[1], next[1]);
    out[idx] = [nx, ny];
    out
}

/// Inserts a point at `x`, with `y` clamped between its neighbours.
/// Returns `None` if the curve is full or there is no room at `x`.
pub fn add_point(points: &[[f32; 2]], x: f32, y: f32) -> Option<Vec<[f32; 2]>> {
    if points.len() >= MAX_POINTS {
        return None;
    }
    let pos = points.iter().position(|p| p[0] > x)?;
    if pos == 0 {
        return None;
    }
    let (prev, next) = (points[pos - 1], points[pos]);
    let gap = MIN_POINT_SPACING * 1.01;
    if x - prev[0] < gap || next[0] - x < gap {
        return None;
    }
    let mut out = points.to_vec();
    out.insert(pos, [x, y.clamp(prev[1], next[1])]);
    Some(out)
}

/// Removes an interior point. End points cannot be removed.
pub fn remove_point(points: &[[f32; 2]], idx: usize) -> Option<Vec<[f32; 2]>> {
    if idx == 0 || idx + 1 >= points.len() {
        return None;
    }
    let mut out = points.to_vec();
    out.remove(idx);
    Some(out)
}

/// Curve for a set of control points. Just the two anchors is a straight
/// line, so it becomes [`ResponseCurve::Linear`]; removing the last
/// interior point then compares equal to a saved linear curve.
pub fn curve_from_points(points: Vec<[f32; 2]>) -> openpedal_core::ResponseCurve {
    if points == [[0.0, 0.0], [1.0, 1.0]] {
        openpedal_core::ResponseCurve::Linear
    } else {
        openpedal_core::ResponseCurve::Points { points }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpedal_core::ResponseCurve;

    fn pts() -> Vec<[f32; 2]> {
        vec![[0.0, 0.0], [0.3, 0.2], [0.7, 0.6], [1.0, 1.0]]
    }

    fn valid(p: &[[f32; 2]]) -> bool {
        ResponseCurve::Points { points: p.to_vec() }
            .validate()
            .is_ok()
    }

    #[test]
    fn nearest_point_respects_radius() {
        assert_eq!(nearest_point(&pts(), 0.31, 0.21, GRAB_RADIUS), Some(1));
        assert_eq!(nearest_point(&pts(), 0.5, 0.5, GRAB_RADIUS), None);
        assert_eq!(nearest_point(&pts(), 0.99, 0.99, GRAB_RADIUS), Some(3));
        assert_eq!(nearest_point(&[], 0.0, 0.0, 1.0), None);
    }

    #[test]
    fn move_point_clamps_to_neighbours() {
        let m = move_point(&pts(), 1, 0.9, 0.9);
        assert!(m[1][0] < 0.7 && m[1][1] <= 0.6, "{m:?}");
        assert!(valid(&m));
        let m = move_point(&pts(), 2, -1.0, -1.0);
        assert!(m[2][0] > 0.3 && m[2][1] >= 0.2);
        assert!(valid(&m));
    }

    #[test]
    fn endpoints_never_move() {
        assert_eq!(move_point(&pts(), 0, 0.5, 0.5), pts());
        assert_eq!(move_point(&pts(), 3, 0.5, 0.5), pts());
        assert_eq!(move_point(&pts(), 99, 0.5, 0.5), pts());
    }

    #[test]
    fn add_and_remove() {
        let a = add_point(&pts(), 0.5, 0.9).unwrap();
        assert_eq!(a.len(), 5);
        assert_eq!(a[2], [0.5, 0.6], "y clamped between neighbours");
        assert!(valid(&a));
        assert!(add_point(&pts(), 0.3005, 0.2).is_none(), "too close");
        assert!(add_point(&pts(), 1.5, 0.2).is_none());
        assert!(add_point(&pts(), 0.0, 0.0).is_none());
        let full: Vec<[f32; 2]> = (0..10).map(|i| [i as f32 / 9.0, i as f32 / 9.0]).collect();
        assert!(add_point(&full, 0.05, 0.05).is_none());
        let r = remove_point(&a, 2).unwrap();
        assert_eq!(r, pts());
        assert!(remove_point(&a, 0).is_none());
        assert!(remove_point(&a, 4).is_none());
    }

    #[test]
    fn random_drags_stay_valid() {
        // Deterministic pseudo-random walk.
        let mut p = pts();
        let mut seed = 12345u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        for _ in 0..2000 {
            let idx = 1 + (rnd() * 2.0) as usize;
            p = move_point(&p, idx, rnd() * 1.2 - 0.1, rnd() * 1.2 - 0.1);
            assert!(valid(&p), "{p:?}");
        }
    }

    #[test]
    fn squeezed_point_keeps_position() {
        let tight = vec![[0.0, 0.0], [0.006, 0.5], [0.011, 0.6], [1.0, 1.0]];
        let m = move_point(&tight, 1, 0.5, 0.5);
        assert!(valid(&m), "{m:?}");
    }

    #[test]
    fn anchors_only_become_linear() {
        assert_eq!(
            curve_from_points(vec![[0.0, 0.0], [1.0, 1.0]]),
            ResponseCurve::Linear
        );
        let pts = vec![[0.0, 0.0], [0.5, 0.2], [1.0, 1.0]];
        assert_eq!(
            curve_from_points(pts.clone()),
            ResponseCurve::Points { points: pts }
        );
    }

    #[test]
    fn removing_the_last_interior_point_gives_linear() {
        let a = vec![[0.0, 0.0], [0.5, 0.2], [1.0, 1.0]];
        let r = remove_point(&a, 1).unwrap();
        assert_eq!(curve_from_points(r), ResponseCurve::Linear);
    }
}
