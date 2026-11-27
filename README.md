# OpenPedal

Open-source Windows app, written in Rust, for configuring sim-racing pedals
that have no proper desktop tool. It detects your pedals and lets you
calibrate them, tune dead zones and response curves, smooth the signal, and
save everything as local profiles. A virtual joystick (vJoy, with the
physical pedals hidden by HidHide) lets games see the tuned pedals.

**Status:** v0.1.0, a development version. The first target is the
Thrustmaster **T3PM**, whose definition still holds *placeholder* values
until it is verified on real hardware. The architecture is device-agnostic.

![Pedal editor](docs/images/02-editor.png)

## Features
- Automatic detection and hotplug, with one real-time thread per device
  (processing p99 latency far below 1 ms).
- Calibration wizard, lower and upper dead zones, invert, output range and
  smoothing.
- Response curve editor: presets, gamma, and draggable points on a
  monotone spline, with a live position marker.
- Profiles in versioned TOML files: import/export, a default per device,
  undo/redo, and inheritance of device-wide calibration.
- Crash-safe virtual output: pedals hidden by OpenPedal are always restored
  ([ADR-0011](docs/adr/0011-hardware-recovery-and-single-instance.md)).
- English and Spanish UI, dark and light themes, start with Windows.
- `openpedal` CLI to probe, record and replay devices when adding new pedals.

## Quick start

```powershell
cargo run --release -p openpedal-app -- --simulate
```

`--simulate` runs the app with a virtual pedal set, so it works without
hardware. See [docs/development.md](docs/development.md) for building,
testing and contributing.

## Documentation
- Architecture and decisions: [`docs/`](docs/README.md)
- Roadmap: [`docs/roadmap.md`](docs/roadmap.md) · Changes: [`CHANGELOG.md`](CHANGELOG.md)

License: MIT OR Apache-2.0. Made with [Slint](https://slint.dev).

*Thrustmaster and T3PM are trademarks of their respective owners. OpenPedal is
not affiliated with or endorsed by them.*
