# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.1.0] – 2026-11-27

First development version. It has not yet been validated with a real T3PM
(see "Known limitations").

### Added
- **Core signal pipeline**: calibration, invert, lower/upper dead zones,
  response curves (linear, gamma, monotone cubic splines, 5 presets), output
  range and EMA smoothing. The hot path is allocation-free. Invariants are
  checked with property tests.
- **Calibration wizard** backed by a histogram-based recorder. Memory use is
  constant, outliers are rejected, and glitches outside the native range are
  ignored.
- **Device support** from declarative TOML definitions, using a pure-Rust HID
  report descriptor parser with safety limits. Built-in definitions:
  Thrustmaster T3PM (placeholder values) and a simulator.
- **Profiles** stored as versioned TOML under `%APPDATA%\OpenPedal`: atomic
  writes, migrations with backups, read-only handling of newer files,
  import/export, a default profile per device, and field-level overrides
  that inherit device defaults.
- **Engine**: one real-time thread per device, polling hotplug, automatic
  retry of failed sessions, and telemetry for the UI.
- **Virtual output**: vJoy backend (DLL loaded at runtime) and HidHide
  hiding, coordinated by a crash-safe ledger that also owns the global
  cloaking flag.
- **Desktop app** (Slint): device hub, pedal editor with a draggable curve
  editor and live feedback, calibration wizard, profiles, setup and
  settings. Dark and light themes. English and Spanish.
- **CLI** `openpedal probe | record | replay` for contributors.
- Single-instance guard (machine-wide named mutex), start with Windows, and
  a diagnostics file.

### Known limitations
- The T3PM PID and axis usages are **unverified placeholders**. The
  `.oprec` fixture is synthetic.
- vJoy and HidHide integration is unit-tested against fakes only. The
  HidHide CLI flags have not been checked against a real installation.
- No automatic download or installation of drivers: the Setup page opens the
  official pages instead (ADR-0010).
- No tray icon, no on-device backend, no MSI installer, no code signing yet.
