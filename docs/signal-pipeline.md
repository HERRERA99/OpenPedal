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
| Presets | Named `Points` sets: *Progressive*, *Aggressive*, *S-curve*, *Brake (soft start)*, and by pedal type: *Load-cell brake* (`brake-load-cell`, near linear: the sensor already measures force), *Potentiometer brake* (`brake-potentiometer`, strongly progressive: the sensor measures travel), *Clutch bite point* (`clutch-bite`, flatter around the middle where games put the bite point) | Shipped in core |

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

Optional, off by default because every filter adds some delay. The editor
offers four choices and shows the estimated added latency:

| Filter | TOML (`smoothing.kind`) | Behaviour | Added latency shown |
| --- | --- | --- | --- |
| Off | `none` | Output = input | none |
| Moving average (EMA) | `ema`, `alpha ∈ (0,1]` | `s = s + α (y − s)`: the same smoothing at any speed | time constant `−T / ln(1 − α)` at the polling rate |
| **One Euro** | `one-euro`, `min_cutoff_hz ∈ [0.05,100]`, `beta ∈ [0,100]` | Low-pass whose cut-off is `min_cutoff + β·|ẏ|` (speed `ẏ` filtered at 1 Hz). Smooth at rest, almost no lag on fast presses (Casiez et al., CHI 2012) | at rest: `1 / (2π·min_cutoff)`; less while moving |
| **Median of 3** | `median3` | Median of the last three samples: single-sample spikes from worn potentiometers disappear, real steps pass | one sample period |

The One Euro filter needs the time between samples. The session measures it
between reports (capped at 100 ms, because devices like the T3PM only report
while moving) and passes it to `AxisPipeline::process_detailed_dt`; without
it the pipeline uses a nominal period (`with_rate_hz`, default 500 Hz). The
editor's slider maps to α for the EMA and to `min_cutoff` from 10 Hz down to
0.32 Hz (log scale, `beta = 2`) for One Euro. The median applies after the
monotone curve, which is equivalent to filtering the input.

## Noise check (calibration)

While calibrating, every axis also runs a `NoiseMeter` (`core::noise`,
constant memory):

- **Jitter**: the largest peak-to-peak spread inside any window of 16
  samples where the pedal is still (spread under 2 % of the native range)
  and the value goes up and down at least 4 times. A slow, steady press is
  not jitter.
- **Spikes**: a sample that jumps more than 3 % of the range away from both
  neighbours while the neighbours agree, as a worn potentiometer does.

`noise::recommend` turns that into settings, relative to the calibrated
travel and the axis's current configuration:

| Finding | Suggestion |
| --- | --- |
| At least 2 spikes and more than 0.2 % of the samples | Median of 3 |
| Jitter over 0.4 % of the travel (no spikes) | One Euro, cut-off from 3 Hz (0.4 %) down to 0.7 Hz (2 % or more), `beta = 2` |
| Any jitter | Dead zone at rest of 1.5 × jitter + 0.5 %, rounded up to 0.5 %, at most 15 %, if larger than the current one |

A filter of the kind already in use is not suggested again. The calibration
dialog lists the findings per pedal and offers **Apply recommended
settings**, which edits the profile (it still has to be saved). Devices that
only report while moving (the T3PM) cannot show jitter at rest: they send
nothing while still, which is itself noise-free.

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
