# ADR-0004: Hybrid output strategy (on-device when possible, virtual device otherwise)

- **Status:** Accepted. M0 outcome for the T3PM: ADR-0013
- **Date:** 2026-11-27

## Context
There are two ways to make games see calibrated and curved pedal input:

1. **On-device:** write settings into the pedal's memory. Games read the real
   device, so no app needs to run and no third-party drivers are needed. This
   requires a known (often undocumented) vendor protocol and carries some risk
   of misconfiguring the device.
2. **Virtual device:** read the real pedal, process it, and publish a virtual
   joystick, while hiding the real pedal from games. This works for **any**
   pedal, but needs third-party drivers (vJoy + HidHide) and the app must keep
   running.

We do not yet know whether the T3PM supports option 1.

## Decision
The `OutputBackend` abstraction supports **both**:
- **Virtual device is the baseline** for every device. It is guaranteed to work.
- **On-device is an optional capability** per device driver
  (`DeviceDriver::on_device()`). When it is available, the user may choose it.
- M0 investigates the T3PM's feature reports **read-only**. On-device writing
  ships only once the protocol is understood, a read-back exists, and
  restoring factory values is possible.
- A per-device setting chooses the backend: `Auto` (on-device if supported,
  else virtual), `Virtual`, `OnDevice`, or `MonitorOnly`.

## Alternatives considered
- **Virtual only:** simplest, but always needs drivers and a running app.
- **On-device only:** depends on reverse-engineering that may be impossible,
  and does not scale to other pedals.

## Consequences
- The architecture scales to any HID pedal through the virtual path, while
  keeping the better UX for devices that support on-device configuration.
- Curves and smoothing may not be expressible on-device. If a device can only
  store calibration, the UI must say which settings require virtual mode.
