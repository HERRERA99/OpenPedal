# Practice: pedal trace and brake drill

The **Practice** page helps train brake control away from the track. It
uses the selected pedal set and needs a brake axis.

## Trace

The last 6 seconds of the throttle and brake **outputs** (after
calibration, dead zones, curve and smoothing: what the game receives) are
drawn as two lines. The target band of the drill is shaded behind them, so
trail-braking shapes (a hard initial hit, then a gradual release) and
overshoots are easy to see.

The UI samples the latest telemetry on every frame (about 60 Hz). The T3PM
reports every 20 ms, so no movement is lost. Nothing is recorded to disk.

## Brake-target drill

Choose a **brake target** (10–100 %) and a **tolerance** (± 1–15 %). Then
press the brake and release, again and again.

- A **press** starts when the brake output rises above 5 % and ends when it
  falls under 3 % (hysteresis, so a small dip does not split it). Presses
  shorter than 0.15 s are ignored as taps or noise.
- For each press: the **peak**, the **error** (peak − target, in
  percentage points: positive is too hard), whether the peak was **on
  target** (inside the band), and the **time to reach the band** from the
  start of the press.
- For the last 20 presses: **presses on target**, **average error**
  (mean of the absolute errors), **consistency** (standard deviation of the
  peaks: the lower, the more repeatable your braking, even if it is off
  target), and the **average time to the band**.
- Changing the target or tolerance, switching pedal set or pressing
  **Reset** starts a new series.

The logic is the pure `BrakeDrill` and `Trace` in
`crates/openpedal-app/src/practice.rs`, unit-tested with synthetic presses.
