// Signal maths for the interactive demo on the landing page.
// A port of crates/openpedal-core (curve.rs, config.rs) so the demo bends
// the pedal exactly like the app does. tests/curve.test.mjs checks the
// preset points against curve.rs.

/** Built-in response-curve presets, in the app's display order. */
export const PRESETS = {
  linear: [[0, 0], [1, 1]],
  progressive: [[0, 0], [0.5, 0.3], [1, 1]],
  aggressive: [[0, 0], [0.5, 0.7], [1, 1]],
  's-curve': [[0, 0], [0.25, 0.1], [0.75, 0.9], [1, 1]],
  'brake-soft-start': [[0, 0], [0.3, 0.12], [0.7, 0.6], [1, 1]],
  'brake-load-cell': [[0, 0], [0.2, 0.14], [0.6, 0.56], [1, 1]],
  'brake-potentiometer': [[0, 0], [0.4, 0.15], [0.75, 0.5], [1, 1]],
  'clutch-bite': [[0, 0], [0.3, 0.38], [0.7, 0.62], [1, 1]],
};

/** Monotone tangents (Fritsch & Carlson, 1980), as in curve.rs. */
export function tangents(xs, ys) {
  const n = xs.length;
  const d = [];
  for (let k = 0; k < n - 1; k++) d.push((ys[k + 1] - ys[k]) / (xs[k + 1] - xs[k]));
  if (n === 2) return [d[0], d[0]];
  const m = new Array(n).fill(0);
  m[0] = d[0];
  m[n - 1] = d[n - 2];
  for (let k = 1; k < n - 1; k++) m[k] = d[k - 1] * d[k] <= 0 ? 0 : (d[k - 1] + d[k]) / 2;
  for (let k = 0; k < n - 1; k++) {
    if (d[k] === 0) {
      m[k] = 0;
      m[k + 1] = 0;
      continue;
    }
    const a = m[k] / d[k];
    const b = m[k + 1] / d[k];
    const s = a * a + b * b;
    if (s > 9) {
      const tau = 3 / Math.sqrt(s);
      m[k] = tau * a * d[k];
      m[k + 1] = tau * b * d[k];
    }
  }
  return m;
}

/** Builds an evaluator `x -> y` for control points with increasing x. */
export function spline(points) {
  const xs = points.map((p) => p[0]);
  const ys = points.map((p) => p[1]);
  const ms = tangents(xs, ys);
  const n = xs.length;
  return (x) => {
    if (x <= xs[0]) return ys[0];
    if (x >= xs[n - 1]) return ys[n - 1];
    let k = 0;
    while (k < n - 2 && xs[k + 1] <= x) k++;
    const h = xs[k + 1] - xs[k];
    const t = (x - xs[k]) / h;
    const t2 = t * t;
    const t3 = t2 * t;
    const y =
      (2 * t3 - 3 * t2 + 1) * ys[k] +
      (t3 - 2 * t2 + t) * h * ms[k] +
      (-2 * t3 + 3 * t2) * ys[k + 1] +
      (t3 - t2) * h * ms[k + 1];
    const lo = Math.min(ys[k], ys[k + 1]);
    const hi = Math.max(ys[k], ys[k + 1]);
    return Number.isFinite(y) ? Math.min(hi, Math.max(lo, y)) : ys[k];
  };
}

/** Dead zones (config.rs `Deadzone::apply`). */
export function deadzone(x, lower, upper) {
  const usable = 1 - lower - upper;
  if (usable <= 0) return x >= 0.5 ? 1 : 0;
  return Math.min(1, Math.max(0, (x - lower) / usable));
}

/** Full chain used by the demo: dead zones, then the curve. */
export function process(x, { preset = 'linear', lower = 0, upper = 0 } = {}) {
  const curve = spline(PRESETS[preset] ?? PRESETS.linear);
  return curve(deadzone(x, lower, upper));
}

/** SVG path ("M x y L ...") of a preset in a `size` x `size` box, y up. */
export function curvePath(preset, size, samples = 64) {
  const curve = spline(PRESETS[preset] ?? PRESETS.linear);
  const parts = [];
  for (let i = 0; i <= samples; i++) {
    const x = i / samples;
    const px = (x * size).toFixed(2);
    const py = ((1 - curve(x)) * size).toFixed(2);
    parts.push(`${i === 0 ? 'M' : 'L'}${px} ${py}`);
  }
  return parts.join(' ');
}
