# OpenPedal Documentation

| Document | Purpose |
| --- | --- |
| [vision.md](vision.md) | Problem, goals, principles, v1 scope |
| [architecture.md](architecture.md) | Crates, layers, threading, backends, testing |
| [signal-pipeline.md](signal-pipeline.md) | Calibration, dead zones, curves, smoothing math |
| [device-support.md](device-support.md) | How devices are described and added; T3PM notes |
| [configuration.md](configuration.md) | Profile format, storage locations, migrations |
| [ui-ux.md](ui-ux.md) | Screens, flows, design language |
| [roadmap.md](roadmap.md) | Milestones M0–M5 and beyond |
| [open-questions.md](open-questions.md) | Unresolved items |

## Architecture Decision Records

| ADR | Decision |
| --- | --- |
| [0001](adr/0001-language-rust.md) | Rust |
| [0002](adr/0002-ui-framework-slint.md) | Slint UI |
| [0003](adr/0003-windows-only-v1.md) | Windows-only v1 |
| [0004](adr/0004-hybrid-output-strategy.md) | Hybrid output: on-device when possible, virtual otherwise |
| [0005](adr/0005-virtual-device-vjoy-hidhide.md) | vJoy + HidHide for the virtual path |
| [0006](adr/0006-workspace-layout.md) | Layered workspace, pure core, data-driven devices |
| [0007](adr/0007-profile-storage.md) | Versioned TOML profiles |
| [0008](adr/0008-dependency-installation.md) | Consent-based driver installation |
| [0009](adr/0009-licensing-and-i18n.md) | MIT/Apache-2.0, English code, ES/EN UI |

New decisions use [adr/0000-template.md](adr/0000-template.md). ADRs are
immutable once accepted. To change one, write a new ADR that supersedes it.
