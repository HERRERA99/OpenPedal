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
non-decreasing** and pass through (0,0) and (1,1), unless the output range is
changed in step 5.

| Kind | Definition | Notes |
| --- | --- | --- |
| `Linear` | `y = x` | Default |
| `Gamma(g)` | `y = x^g` | g>1 is progressive (more precision at the start of the travel, good for brakes), g<1 is aggressive |
| `Points([...])` | Monotone cubic (Fritsch–Carlson) through 2–10 user points | Used by the curve editor. Monotonicity guarantees no "dips" |
| Presets | Named `Points` sets: *Progressive*, *Aggressive*, *S-curve*, *Brake (soft start)* | Shipped in core |

**Performance:** when a profile is applied, the curve is *compiled* into a
1024-entry LUT. At runtime the pipeline does `idx = x*1023`, then a linear
interpolation between two entries. That is O(1), with no allocation and no
branch-heavy spline evaluation on the hot path.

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
2. The output is monotone non-decreasing in raw input, unless `invert` is set,
   in which case it is monotone non-increasing.
3. `raw ≤ raw_min` gives `out_min` and `raw ≥ raw_max` gives `out_max` (before
   smoothing).
4. Compiling a curve to a LUT has a maximum error below 1/4096 compared with
   exact evaluation.
