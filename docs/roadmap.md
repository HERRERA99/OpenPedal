# Roadmap

> **Status (2026-11-27):** M1, M2 and most of M3/M4 are implemented and
> tested without hardware. Unreleased: tray icon and menu, app icon/logo,
> per-unit identity and a per-user MSI (ADR-0012). **M0 done** for the USB
> connection (ADR-0013). Pending: the wheel-base mode (Q1), real vJoy/HidHide
> validation, and code signing
> (`docs/release/code-signing.md`). See `CHANGELOG.md`.

| Milestone | Goal | Exit criteria |
| --- | --- | --- |
| **M0 – Discovery spike** | Understand the T3PM on the wire | `openpedal-cli probe/record` working. VID/PID, report descriptor, axis mapping and polling rate captured for each connection mode. Feature reports analyzed. ADR-0004 confirmed or amended |
| **M1 – Core + live monitor** | See the pedals live in the app | Workspace scaffolded, CI green. `core` pipeline with property tests. Generic HID driver + T3PM definition. Hotplug. Slint Device Hub with live bars (Monitor-only backend) |
| **M2 – Tuning** | Calibrate and shape | Calibration wizard, dead zones, curve editor with presets, output range, smoothing. Live preview. Undo/redo |
| **M3 – Output** | Games see processed axes | Detection and guided install of vJoy and HidHide. `VJoyBackend`. HidHide hide/unhide with the fail-safe ledger. Latency diagnostics (p99 ≤ 1 ms). If M0 proved it possible: `OnDeviceBackend` |
| **M4 – Profiles & system** | Daily-driver usable | Profile CRUD, import/export, migrations, tray, start with Windows, single instance, ES/EN |
| **M5 – Release 1.0** | Ship it | MSI + portable zip, icons/logo, user guide, contribution guide for new devices, code signing (if obtained) |

## After 1.0 (candidates)

- ~~Per-game automatic profile switching (watch running processes).~~ Done in 0.5.0 ([game-profiles.md](game-profiles.md)).
- More pedals, driven by community device definitions.
- ~~Combined axes (combined throttle/brake for old games, rudder mode for flight sims).~~ Done in 0.5.0 ([combined-axes.md](combined-axes.md)).
- ~~Pedal telemetry graphs and "braking consistency" practice tools.~~ Done in 0.5.0 ([practice.md](practice.md)).
- A background service mode, so processing runs with no UI process.
- Linux support (hidraw + uinput, which needs no third-party drivers).
- Our own signed UMDF virtual HID driver, to drop the vJoy dependency.
