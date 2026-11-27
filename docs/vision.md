# Product Vision

## Problem

Many sim-racing pedal sets ship without a proper desktop configuration tool. The
Thrustmaster **T3PM** is a clear example: it can be connected to a PC (through a
wheel base or the T.RJ12 USB adapter), but users cannot calibrate it, tune dead
zones or shape response curves in a friendly, per-game, persistent way.

## Goal

**OpenPedal** is an open-source Windows desktop app, written in Rust, that:

1. **Detects** supported pedal sets as soon as they are plugged in.
2. **Prepares** everything needed to manage them (drivers or virtual devices),
   always with explicit user consent.
3. Lets the user **calibrate**, set **dead zones**, shape **response curves**,
   apply **filtering** and **invert** axes, with live visual feedback.
4. **Saves** every configuration locally as named profiles that can be
   exported, imported and shared.

## Principles

- **Intuitive first.** A first-time user should go from "plugged in" to "calibrated
  and racing" in under two minutes, guided by a wizard.
- **Live feedback everywhere.** Every setting shows its effect in real time on
  the user's actual pedal input.
- **Device-agnostic core.** The T3PM is the first target, not a special case.
  Adding a new pedal should mostly mean adding a *device definition*, not
  changing the core (see [device-support.md](device-support.md)).
- **Safe by default.** No silent driver installs, no firmware writes without a
  backup and confirmation, no network access except opt-in update checks.
- **Low latency.** The processing path must add well under 1 ms of latency.
- **Local and private.** All data stays on the user's machine.

## Scope of v1

| In scope | Out of scope (for now) |
| --- | --- |
| Windows 10/11 x64 | Linux / macOS |
| Thrustmaster T3PM (throttle, brake, clutch) | Other pedals (architecture ready, not shipped) |
| Calibration wizard, dead zones, curves, invert, smoothing | Force feedback, haptics, load-cell tuning |
| Virtual output device (and on-device config if the protocol allows it) | Custom kernel/UMDF driver of our own |
| Local profiles, import/export | Cloud sync, online profile sharing |
| UI in English and Spanish | Other languages (i18n-ready) |
| Tray mode and launch on Windows startup | Per-game automatic profile switching (planned for v1.x) |

## Success criteria for v1

- The T3PM is detected automatically, both on startup and when hot-plugged.
- A complete calibration can be done with the wizard alone.
- Games see the processed axes, confirmed in at least two titles (e.g.
  Assetto Corsa Competizione, iRacing, or whatever the maintainer owns).
- Added latency is ≤ 1 ms at p99, measured by the built-in diagnostics.
- Profiles survive app updates thanks to schema versioning and migrations.
