# OpenPedal

[![CI](https://github.com/HERRERA99/OpenPedal/actions/workflows/ci.yml/badge.svg)](https://github.com/HERRERA99/OpenPedal/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/HERRERA99/OpenPedal)](https://github.com/HERRERA99/OpenPedal/releases/latest)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

Open-source Windows app, written in Rust, for configuring sim-racing pedals
that have no proper desktop tool. It detects your pedals and lets you
calibrate them, tune dead zones and response curves, smooth the signal, and
save everything as local profiles. A virtual joystick (vJoy, with the
physical pedals hidden by HidHide) lets games see the tuned pedals.

**Supported:** Thrustmaster **T3PM** (verified on real hardware through the
T.RJ12 USB adapter). **Any other USB pedal set** works through the in-app
*pedal setup*, which learns the axes by asking you to press each pedal; 23
popular models (Fanatec, Heusinkveld, Asetek, Cammus, Simsonn, Leo Bodnar…)
are recognised by name ([devices/catalog.toml](devices/catalog.toml)). To
make a pedal officially supported, see [CONTRIBUTING.md](CONTRIBUTING.md).

![Pedal editor](docs/images/02-editor.png)

## Download

**Website: <https://herrera99.github.io/OpenPedal/>** (with an interactive
demo of the response curves).

Get the latest **`OpenPedal-X.Y.Z-x64.msi`** (per-user install, no admin
rights) or the portable ZIP from
**[Releases](https://github.com/HERRERA99/OpenPedal/releases/latest)**. Then
follow the **[user guide](docs/user-guide.md)**
([español](docs/user-guide.es.md)).

> Releases are not code-signed yet, so Windows SmartScreen may warn about
> the installer. Each release publishes `SHA256SUMS`. Signing through the
> SignPath Foundation is in progress: see the
> [code signing policy](docs/release/code-signing-policy.md) and the
> [privacy policy](PRIVACY.md).

## Features
- **Pedal setup for any USB pedals:** press each pedal once and OpenPedal
  learns which axis is which, then saves an unverified device definition.
- **Setup wizard:** finds the pedals, installs vJoy and HidHide in one click
  (official signed installers, verified before running), calibrates and
  turns the output on.
- Automatic detection and hotplug, one real-time thread per device
  (processing p99 latency far below 1 ms).
- Calibration, lower/upper dead zones, invert, output range and smoothing.
- Response-curve editor: presets, gamma, draggable points on a monotone
  spline, with a live position marker.
- Profiles (versioned TOML): import/export, default per device, undo/redo.
- **Per-game profiles:** each game gets its own profile, switched
  automatically while it runs and restored when it closes.
- **Practice:** a live throttle/brake trace and a brake-target drill that
  measures accuracy and consistency.
- **Extra axes:** combined throttle/brake for older games and a rudder axis
  for flight simulators.
  Calibration is stored per physical unit.
- Crash-safe virtual output: pedals hidden by OpenPedal are always restored
  ([ADR-0011](docs/adr/0011-hardware-recovery-and-single-instance.md)).
- Tray icon with profile switching and *Pause virtual output*.
- **Self-updating** from GitHub Releases with Ed25519-signed manifests
  (opt-in, [ADR-0015](docs/adr/0015-self-update-signed-manifest.md)).
- English and Spanish, dark/light/system theme, start with Windows.
- `openpedal-cli` to probe, record and replay devices when adding pedals.

## Build from source

```powershell
cargo run --release -p openpedal-app -- --simulate
```

`--simulate` runs the app with a virtual pedal set, so no hardware is needed.
See [docs/development.md](docs/development.md).

## Documentation
- [User guide](docs/user-guide.md) · [Guía de usuario](docs/user-guide.es.md)
- Architecture and decisions: [`docs/`](docs/README.md)
- [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) ·
  [Code of Conduct](CODE_OF_CONDUCT.md) · [Changelog](CHANGELOG.md)
- Maintainers: [releasing](docs/release/releasing.md)

## License

MIT OR Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT),
[LICENSE-APACHE](LICENSE-APACHE)). Third-party components are listed in
[assets/THIRD-PARTY-NOTICES.txt](assets/THIRD-PARTY-NOTICES.txt).

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)

*Thrustmaster and T3PM are trademarks of their respective owners. OpenPedal is
not affiliated with or endorsed by them.*
