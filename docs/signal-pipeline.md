# Signal Pipeline

Each axis is processed independently by an `AxisPipeline`. The stages run in
this fixed order:

```
raw (u16/i32) → [1] Calibrate → [2] Invert → [3] Dead zones → [4] Curve
             → [5] Output range → [6] Smoothing → normalized f32 → backend scaling
```

All stages after [1] work on `f32` values in `0.0..=1.0`.

## 1. Calibration

The pipeline maps the observed physical travel `[raw_min, raw_max]` to `[0, 1]`:

```
x = clamp((raw - raw_min) / (raw_max - raw_min), 0, 1)
```

- The **calibration wizard** has the user press each pedal fully, a few times,
  while it records `min`/`max`. Outliers are rejected by taking the 0.5th and
  99.5th percentile over the window.
- **Auto-calibrate (optional):** expands min/max at runtime when the reading
  exceeds the stored range. Off by default because it can drift.
- `raw_max - raw_min` is guarded against small ranges. The wizard refuses to
  finish if the observed travel is below 5% of the native range.

## 2. Invert

`x = 1 - x`. Useful for pedals or modes that report reversed travel.

## 3. Dead zones

There are two independent dead zones, expressed as fractions of the calibrated
travel:

- `lower` (default 0.02) absorbs sensor noise when the pedal is at rest.
- `upper` (default 0.02) makes sure that "fully pressed" reaches 100%.

```
x = clamp((x - lower) / (1 - lower - upper), 0, 1)
```

Constraint: `lower + upper < 0.9`, enforced by validation in the UI and the
core.

## 4. Response curve

The curve maps `x ∈ [0,1]` to `y ∈ [0,1]`. It must be **monotone
non-decreasing** and pass through (0,0) and (1,1). Point curves are validated
to start exactly at (0,0) and end exactly at (1,1); floors and ceilings are
expressed through the output range (step 5), never through the curve.

| Kind | Definition | Notes |
| --- | --- | --- |
| `Linear` | `y = x` | Default |
| `Gamma(g)` | `y = x^g` | g>1 is progressive (more precision at the start of the travel, good for brakes), g<1 is aggressive |
| `Points([...])` | Monotone cubic (Fritsch–Carlson) through 2–10 user points | Used by the curve editor. Monotonicity guarantees no "dips" |
| Presets | Named `Points` sets: *Progressive*, *Aggressive*, *S-curve*, *Brake (soft start)* | Shipped in core |

**Performance:** when a profile is applied, the curve is *compiled*
(`CompiledCurve`). `Gamma` is evaluated exactly with `powf`. Point curves
store their Fritsch–Carlson tangents in fixed `[f32; 10]` arrays, and
evaluation is a binary search over at most 10 knots plus one cubic Hermite
step. Evaluation is exact, allocation-free and O(log n).

> An earlier draft used a 1024-entry lookup table. It was dropped because
> linear interpolation cannot meet a 1/4096 error bound for `gamma < 1`, where
> the slope at 0 is unbounded (plan review R01).

## 5. Output range

`y = out_min + y * (out_max - out_min)`. For example, the brake output can be
limited to 85% so a game reaches 100% braking earlier, or a floor can be added.

## 6. Smoothing

An optional exponential moving average, `s = s + α (y - s)`, with `α ∈ (0, 1]`
(1 = off). It is disabled by default because it adds latency. The UI shows the
estimated added latency for the chosen α at the device's polling rate.

## Backend scaling

The backend converts the final `f32` into its native integer range. vJoy axes,
for example, use `1..=32768`, so the conversion is `round(1 + y * 32767)`.

## Invariants (property-tested)

1. Output always stays in `[0,1]` (before backend scaling) for any raw input,
   including values outside the calibration range.
2. With smoothing **off** (or from an identical initial filter state), the
   output is monotone non-decreasing in raw input, and monotone non-increasing
   when `invert` is set. Successive EMA samples are not monotone in the input.
3. With smoothing off: the resting end of the travel gives `out_min` and the
   fully pressed end gives `out_max`. Without `invert`, rest is
   `raw ≤ raw_min`; with `invert`, rest is `raw ≥ raw_max`.
4. Every valid compiled curve is monotone, stays within `[0,1]` and passes
   through its control points.
5. EMA output stays within `[0,1]` and never leaves the range of the
   pre-smoothing values it has seen.
