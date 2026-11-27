# ADR-0013: T3PM uses the virtual output only

- **Status:** Accepted
- **Date:** 2026-11-27
- **Relates to:** ADR-0004, which this does not replace. It records the M0
  outcome that ADR-0004 asked for.

## Context
ADR-0004 makes the virtual device the baseline. It allows an on-device
backend only once the protocol is understood, a read-back exists, and
factory values can be restored. M0 inspected a real T3PM on USB
("T-Pedals", `044F:B678`), reading only:
- The descriptor declares one feature report (page 0xFFF0, 63 bytes) and a
  32-byte vendor output report.
- GET_FEATURE returns 8 constant bytes (`f2 00 00 00 00 01 01 03`). These
  look like status or version data, not calibration.
- The 37 vendor input bytes carry varying values that are not documented.

## Decision
- The T3PM definition declares `on_device_calibration = "no"`. OpenPedal
  never sends output or SET_FEATURE reports to it.
- For the T3PM, the virtual output (vJoy + HidHide, ADR-0005) is the only
  way to make games see processed axes. Until those drivers are installed,
  "Monitor only" is the default.

## Alternatives considered
- **Reverse-engineering the vendor reports** (USB capture of Thrustmaster's
  own software): possible later, but there is no read-back or restore path,
  so writing would risk leaving the pedals misconfigured. Deferred, not
  rejected.

## Consequences
- The app must keep running while gaming, and the user needs vJoy and
  HidHide.
- If a later capture shows a safe protocol, a new ADR can enable an
  `OnDeviceBackend` for the T3PM.
