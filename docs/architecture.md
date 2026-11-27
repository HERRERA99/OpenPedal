# Architecture

> Status: **Draft v0.1**. Decisions referenced here are recorded in [`adr/`](adr/).

## 1. Overview

OpenPedal is a layered Rust workspace. The **core** is pure (no I/O, no OS
calls) and holds the domain model and signal math. **Adapters** around it talk
to HID devices, output backends, the file system and Windows. A real-time
**engine** wires the adapters together, and a **Slint UI** observes and controls
the engine.

```mermaid
flowchart LR
    subgraph HW[Hardware]
        P[T3PM pedals]
    end
    subgraph Adapters
        HID[openpedal-hid<br/>HID input]
        OUT[openpedal-output<br/>virtual / on-device]
        SYS[openpedal-windows<br/>drivers, HidHide, autostart]
        STO[openpedal-storage<br/>profiles on disk]
    end
    subgraph Domain
        DEV[openpedal-devices<br/>device definitions + drivers]
        CORE[openpedal-core<br/>pipeline, curves, profiles]
    end
    ENG[openpedal-engine<br/>real-time loop, hotplug]
    UI[openpedal-app<br/>Slint UI, i18n]
    GAME[Games]

    P -- HID reports --> HID --> ENG
    ENG <--> DEV
    ENG <--> CORE
    ENG --> OUT --> GAME
    UI <-- commands / telemetry --> ENG
    UI --> STO
    UI --> SYS
```

## 2. Workspace layout

See [ADR-0006](adr/0006-workspace-layout.md).

```
openpedal/
├─ Cargo.toml                 # [workspace]
├─ crates/
│  ├─ openpedal-core/         # Pure domain: Axis, Calibration, Deadzone, Curve, Pipeline, Profile
│  ├─ openpedal-devices/      # DeviceDriver trait, generic HID driver, device registry
│  ├─ openpedal-hid/          # HID enumeration, reading, hotplug (hidapi + Win32 notifications)
│  ├─ openpedal-output/       # OutputBackend trait: VJoy, OnDevice, Null
│  ├─ openpedal-windows/      # Dependency detection/install, HidHide control, autostart, elevation
│  ├─ openpedal-storage/      # Profiles + settings persistence, schema migrations
│  ├─ openpedal-engine/       # Real-time thread, device sessions, telemetry bus
│  ├─ openpedal-app/          # Slint GUI binary (the product)
│  └─ openpedal-cli/          # `openpedal probe|record|replay` – dev and contributor tooling
├─ devices/                   # Declarative device definitions (*.toml), e.g. thrustmaster-t3pm.toml
├─ assets/                    # Icons, logo, fonts
├─ i18n/                      # Translations (gettext .po)
└─ docs/
```

**Dependency rule:** dependencies point inward. `core` depends on nothing in
the workspace. `devices` depends only on `core`. Adapters depend on
`core`/`devices`. `engine` depends on everything but the UI. `app` and `cli`
are composition roots. Windows-specific code lives **only** in
`openpedal-windows`, `openpedal-hid`, and the vJoy part of `openpedal-output`.

## 3. Core domain (`openpedal-core`)

Key types (names are indicative):

| Type | Responsibility |
| --- | --- |
| `AxisId` | Stable logical id: `Throttle`, `Brake`, `Clutch`, `Custom(u8)` |
| `RawSample` | Raw integer value + its native range (e.g. `0..=65535`) |
| `Normalized` | `f32` newtype clamped to `0.0..=1.0` |
| `Calibration` | Observed `min`/`max` raw values (+ optional center for bidirectional axes) |
| `Deadzone` | `lower` and `upper` dead zones as fractions |
| `ResponseCurve` | `Linear`, `Gamma(f32)`, `Points(Vec<(f32,f32)>)` (monotone cubic), `Preset(..)` |
| `Smoothing` | `None`, `Ema { alpha }` |
| `AxisPipeline` | Ordered chain of the stages above; `fn process(&mut self, RawSample) -> Normalized` |
| `Profile` | Named set of `AxisConfig`s for one device model + metadata |

Details of the math are in [signal-pipeline.md](signal-pipeline.md).

Properties:
- No allocation on the hot path. Curves are compiled to a 1024-entry lookup
  table plus linear interpolation when a profile is applied.
- Fully deterministic and unit/property-tested (`proptest`): the output is
  monotone, stays in bounds, and maps endpoints correctly.

## 4. Device abstraction (`openpedal-devices`)

```rust
pub trait DeviceDriver: Send {
    /// Static information: name, vendor, axes, capabilities.
    fn descriptor(&self) -> &DeviceDescriptor;
    /// Decode one input report into raw samples per axis.
    fn decode(&mut self, report: &[u8], out: &mut AxisFrame) -> Result<(), DecodeError>;
    /// Optional: on-device configuration support (firmware calibration, etc.).
    fn on_device(&mut self) -> Option<&mut dyn OnDeviceConfig> { None }
}

pub trait DeviceMatcher {
    fn matches(&self, info: &HidDeviceInfo) -> bool;   // VID/PID/usage page/interface
    fn create(&self, info: &HidDeviceInfo) -> Box<dyn DeviceDriver>;
}
```

There are two kinds of driver:

1. **Generic HID driver** (the default). It is built from a declarative TOML
   file in `devices/`, which names the axes and their HID usages or byte
   offsets. Most pedals should need **only this file**.
2. **Custom drivers** in Rust for devices with quirks: vendor protocols,
   on-device configuration, or pedals reached through a wheel base.

The `DeviceRegistry` holds every matcher, so the engine never knows about a
specific model. See [device-support.md](device-support.md).

## 5. Output backends (`openpedal-output`)

```rust
pub trait OutputBackend: Send {
    fn kind(&self) -> BackendKind;                 // VirtualDevice | OnDevice | Null
    fn open(&mut self, layout: &OutputLayout) -> Result<(), OutputError>;
    fn write(&mut self, frame: &ProcessedFrame) -> Result<(), OutputError>;
    fn close(&mut self);
}
```

- **`VJoyBackend`**: feeds a vJoy virtual joystick. The physical pedal is
  hidden from games with **HidHide**, and OpenPedal itself is whitelisted.
  See [ADR-0004](adr/0004-hybrid-output-strategy.md) and [ADR-0005](adr/0005-virtual-device-vjoy-hidhide.md).
- **`OnDeviceBackend`**: writes calibration and settings to the pedal's own
  memory, if the protocol supports it. Games then read the real device and
  OpenPedal does not need to keep running.
- **`NullBackend`**: monitor-only mode. Used before the user sets anything up,
  and in tests.

## 6. Engine (`openpedal-engine`)

### Threads

```mermaid
sequenceDiagram
    participant HP as Hotplug watcher
    participant IO as Device I/O thread (per device)
    participant UI as UI thread (Slint)
    HP->>IO: DeviceArrived(info) → spawn session
    loop every input report
        IO->>IO: read() → decode() → pipeline.process() → backend.write()
        IO-->>UI: telemetry (LatestSlot, ~60 Hz)
    end
    UI->>IO: Command::ApplyProfile / StartCalibration / SetBackend (crossbeam channel)
    HP->>IO: DeviceRemoved → graceful stop
```

- **One I/O thread per device session.** It runs a blocking HID read, then
  decode → process → write, and never touches the UI. It is pinned to "above
  normal" priority.
- **Commands** from the UI go over a bounded `crossbeam-channel` and are checked
  between reports, so the thread never blocks.
- **Telemetry** goes back to the UI through a *latest-value* slot
  (`LatestSlot`). The real-time thread publishes with `try_lock`, so it never
  blocks; if the UI happens to be reading, that update is skipped. The UI
  samples the slot at its frame rate.
- **Hotplug** works by **polling** enumeration every second (`HotplugWatcher`),
  instead of `RegisterDeviceNotification`, so it is fully testable through the
  `HidBackend` trait. Because a fast replug can be missed between polls, the
  supervisor also **retries** sessions that ended in error while their device
  is still present, with backoff from 1 s up to 10 s (review R07).
- **No async runtime** on the hot path. Plain threads keep latency predictable.
  If async is needed later, it is limited to non-real-time work such as update
  checks.

### Device session state machine

`Running ⇄ Calibrating → Stopped`, with `Error(reason)` reachable from any
state. The supervisor restarts errored sessions while the device is still
present. Output-backend failures do not end a session: it falls back to
monitor-only and emits `BackendFailed`.

## 7. Persistence (`openpedal-storage`)

Profiles are TOML files under `%APPDATA%\OpenPedal\`. They are versioned and
migrated on load. See [configuration.md](configuration.md) and
[ADR-0007](adr/0007-profile-storage.md).

## 8. Windows integration (`openpedal-windows`)

- Detects vJoy and HidHide: installed or not, which version, and whether the
  driver service is running.
- **v0.1:** the Setup page opens the official download pages and installs
  nothing itself ([ADR-0010](adr/0010-v01-driver-setup-via-official-pages.md)).
  Consent-based installation ([ADR-0008](adr/0008-dependency-installation.md))
  is the 1.0 target.
- Configures HidHide: hides the physical pedal and whitelists the OpenPedal
  executable.
- **Fail-safe:** on clean exit, crash recovery or uninstall, OpenPedal
  un-hides the pedals it hid, so a pedal is never left "invisible". A
  persistent ledger and the `VirtualOutputCoordinator` in `openpedal-engine`
  make this possible, including ownership of HidHide's global cloaking flag
  ([ADR-0011](adr/0011-hardware-recovery-and-single-instance.md)).
- Launch at startup (registry `Run` key) and a machine-wide single-instance
  mutex (`Global\OpenPedal.HardwareOwner`).

## 9. UI (`openpedal-app`)

Built with Slint ([ADR-0002](adr/0002-ui-framework-slint.md)). It follows an
MVVM-like split: Slint components are pure views, and a Rust `AppController`
translates UI callbacks into engine commands and engine telemetry into Slint
models. Screen and UX design is in [ui-ux.md](ui-ux.md). i18n uses Slint's
`@tr()` with gettext catalogs in `i18n/`.

## 10. Error handling and logging

- Library crates use `thiserror` for typed errors. Binaries use `anyhow` at the
  edges.
- `tracing` provides structured logs, written to a rotating file
  (`%LOCALAPPDATA%\OpenPedal\logs`). A "Copy diagnostics" button in the UI
  bundles logs, device descriptors and the app version for bug reports.

## 11. Testing strategy

| Layer | Approach |
| --- | --- |
| core | Unit + property tests (monotonicity, bounds, idempotence), benchmarks with `criterion` |
| devices | Golden tests against **recorded HID reports** (`openpedal-cli record`) stored in `tests/fixtures/` |
| engine | Integration tests using a `MockHid` source and a `RecordingBackend` sink; replay of real captures |
| windows/output | Manual test checklist + smoke tests behind an `hw-tests` feature flag |
| app | Snapshot tests of view models; manual UX checklist per release |

CI (GitHub Actions, `windows-latest`) runs `cargo fmt --check`, `clippy -D warnings`,
the tests and `cargo deny`.

## 12. Packaging

The app ships as an MSI built with `cargo-wix`, plus a portable zip. Code
signing is a goal for v1.0, to avoid SmartScreen warnings. Updates are checked
against GitHub Releases, opt-in, and only a notification is shown with no
auto-install in v1.
