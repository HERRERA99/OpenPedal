# Extra virtual axes: combined pedals and rudder

Some games expect pedals that OpenPedal's separate axes do not match. For
each pedal set, **Setup & drivers → Extra axes** can publish two more axes on
the vJoy device. The normal axes (throttle Z, brake Rz, clutch Y) are always
published too, so nothing that already works changes.

| Option | vJoy axis | Value | For |
| --- | --- | --- | --- |
| **Combined throttle and brake** | X | `0.5 + (throttle − brake) / 2`: centre at rest, throttle towards the maximum, brake towards the minimum | Older games that only support "combined pedals" on one axis |
| **Rudder** | Rx | `0.5 + (throttle − clutch) / 2`: clutch (left pedal) to the left, throttle (right pedal) to the right | Flight simulators: use a car pedal set as rudder pedals |

The values use each pedal's **final output**, so calibration, dead zones,
curves and smoothing apply before mixing. With both pedals pressed equally
the mixed axis stays in the centre.

## Behaviour

- The choice is stored per device in `settings.toml`:

  ```toml
  [mixes.thrustmaster-t3pm]
  combined = true
  rudder = false
  ```

- Changing it while the virtual output is on restarts the output for a
  moment (the vJoy device is released and acquired again), so the new axes
  take effect at once.
- vJoy device 1 must have the axis enabled (X and Rx are on by default in
  vJoy 2.2). If it is not, the virtual output reports which axis is missing,
  and OpenPedal goes back to the previous choice so the pedals keep working.
  Enable the axis in **Configure vJoy** and try again.

## Implementation

`openpedal-output` only: `AxisMix` and `VJoyBackend::with_mix` compute the
mixed axes from the frame the pipeline already writes, keeping the last
value of each pedal for partial frames. The signal pipeline is unchanged.
Unit tests cover the formulas, the published values and the missing-axis
error.
