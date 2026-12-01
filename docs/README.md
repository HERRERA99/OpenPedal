# OpenPedal Documentation

| Document | Purpose |
| --- | --- |
| [vision.md](vision.md) | Problem, goals, principles, v1 scope |
| [architecture.md](architecture.md) | Crates, layers, threading, backends, testing |
| [signal-pipeline.md](signal-pipeline.md) | Calibration, dead zones, curves, smoothing math |
| [device-support.md](device-support.md) | How devices are described and added; T3PM notes |
| [configuration.md](configuration.md) | Profile format, storage locations, migrations |
| [ui-ux.md](ui-ux.md) | Screens, flows, design language |
| [game-profiles.md](game-profiles.md) | Per-game profiles: detection, switching rules, storage |
| [practice.md](practice.md) | Practice page: pedal trace and brake-target drill |
| [combined-axes.md](combined-axes.md) | Extra virtual axes: combined pedals and rudder |
| [profile-sharing.md](profile-sharing.md) | Share codes and the community gallery |
| [roadmap.md](roadmap.md) | Milestones M0–M5 and beyond |
| [open-questions.md](open-questions.md) | Unresolved items |
| [development.md](development.md) | Build, test, run, translations, fixtures, icons |
| [testing/manual-checklist.md](testing/manual-checklist.md) | Manual UI checks and their run log |
| [user-guide.md](user-guide.md) · [user-guide.es.md](user-guide.es.md) | End-user guide (EN/ES) |
| [release/releasing.md](release/releasing.md) | Cutting a release, signing key, website notes |
| [website.md](website.md) | Landing page (`site/`): design, downloads, languages, deploy to GitHub Pages |
| [release/code-signing.md](release/code-signing.md) | Code signing options for Smart App Control / SmartScreen (Q7) |
| [release/code-signing-policy.md](release/code-signing-policy.md) · [../PRIVACY.md](../PRIVACY.md) | Code signing policy (SignPath Foundation) and privacy policy |
| [plan/v0.1.0-plan.md](plan/v0.1.0-plan.md) | Implementation plan reviewed with Codex (Claudex Loop) |
| [plan/v0.1.0-review-log.md](plan/v0.1.0-review-log.md) | Review rounds and dispositions |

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
| [0010](adr/0010-v01-driver-setup-via-official-pages.md) | v0.1 opens official driver pages instead of installing |
| [0011](adr/0011-hardware-recovery-and-single-instance.md) | Hardware recovery ledger and single hardware owner |
| [0012](adr/0012-per-user-msi-with-wix5.md) | Per-user MSI built with WiX v5 |
| [0013](adr/0013-t3pm-virtual-output-only.md) | T3PM: virtual output only (M0 findings) |
| [0014](adr/0014-in-app-driver-install.md) | In-app driver install: download, verify, official wizard (supersedes 0010) |
| [0015](adr/0015-self-update-signed-manifest.md) | Self-update from GitHub Releases with a signed manifest |

New decisions use [adr/0000-template.md](adr/0000-template.md). ADRs are
immutable once accepted. To change one, write a new ADR that supersedes it.
