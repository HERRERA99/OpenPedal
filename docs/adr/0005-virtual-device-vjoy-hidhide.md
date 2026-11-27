# ADR-0005: vJoy + HidHide for the virtual device path

- **Status:** Accepted
- **Date:** 2026-11-27

## Context
On Windows, publishing a virtual joystick that games see needs a kernel or
UMDF driver. Shipping our own needs EV/attestation signing, which costs money,
time and expertise. Games must also *not* see the physical pedal, or they would
read the input twice.

## Decision
- The virtual joystick uses **vJoy**, specifically the maintained
  BrunnerInnovation fork, which targets Windows 10/11. OpenPedal feeds it
  through its SDK (`vJoyInterface.dll`, via a thin FFI wrapper).
- The physical device is hidden with **HidHide** (nefarius). OpenPedal adds its
  own exe to the HidHide allow-list.
- The vJoy device is configured with exactly the axes the active device needs.

## Alternatives considered
- **ViGEmBus (Xbox 360 / DS4 emulation):** gamepad layouts only, and the
  project has been retired upstream. Pedals mapped to triggers lose resolution
  and are confusing to bind.
- **Our own UMDF virtual HID driver:** the best long-term UX, but too costly for
  v1. It is kept as a post-1.0 candidate.

## Consequences
- Two third-party driver dependencies, installed with consent (ADR-0008).
- Fail-safe un-hiding is required (architecture §8).
- Risk: vJoy maintenance or compatibility with future Windows versions. This is
  mitigated by keeping it behind `OutputBackend`, so it can be swapped later.
- M3 must verify vJoy on the maintainer's Windows 11 build before committing.
