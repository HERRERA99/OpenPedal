# Development Guide

## Requirements

- Windows 10/11 x64.
- Rust **1.95+** (MSVC toolchain), with the `rustfmt` and `clippy` components.
- Python 3.10+, used only for the translation check and fixture generators.
- **Smart App Control must be off.** Smart App Control blocks every unsigned
  executable, and that includes Cargo build scripts and test binaries
  (`os error 4551`, "Una directiva de Control de aplicaciones bloqueó este
  archivo"). This also affects users, which is why code signing is a 1.0
  requirement (open question Q7).

## Everyday commands

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python -I tools/check_translations.py
python -I tools/make_icons.py --check
```

CI (`.github/workflows/ci.yml`) runs the same commands on `windows-latest`,
plus an MSRV check.

## Running

```powershell
cargo run -p openpedal-app -- --simulate --data-dir .\tmp-data
cargo run -p openpedal-app
cargo run -p openpedal-cli -- probe --descriptor
```

App options:

| Option | Effect |
| --- | --- |
| `--simulate` | Uses a virtual pedal set that moves on its own (`devices/openpedal-simulator.toml`). Real devices, vJoy and HidHide are never touched, and data goes to separate folders (`%APPDATA%\OpenPedal\simulator`, `%LOCALAPPDATA%\OpenPedal\simulator`), so it can run next to the real app. |
| `--data-dir DIR` | Keeps profiles, settings and logs in `DIR` (`DIR/data`, `DIR/local`). With real hardware the recovery ledger stays in `%LOCALAPPDATA%\OpenPedal\state`, so a later normal launch can still restore hidden pedals (ADR-0011). |
| `--screenshot DIR` | Renders every page to PNG files in `DIR` and quits. This is how `docs/images` is produced. |
| `--minimized` | Starts minimized (used by the autostart entry). |

Logs are written to `%LOCALAPPDATA%\OpenPedal\logs\openpedal.log.*` (or
`DIR/local/logs`). Set `OPENPEDAL_LOG=debug` to get more detail.

## Workspace map

| Crate | Role | Tests |
| --- | --- | --- |
| `openpedal-core` | Pure signal pipeline, curves, calibration recorder, config types | unit + proptest invariants |
| `openpedal-devices` | HID descriptor parser, TOML definitions, generic driver, registry | unit, hostile-input cases |
| `openpedal-hid` | hidapi backend, mock, simulator, `.oprec` recordings, hotplug | unit, mock-driven |
| `openpedal-output` | Null/Recording backends, vJoy via runtime-loaded DLL | unit with a fake vJoy API |
| `openpedal-storage` | Paths, atomic writes, profiles, migrations, calibrations, settings, ledger | tempdir-based |
| `openpedal-windows` | Single-instance mutex, HidHide CLI, dependency detection, autostart | fakes for registry and CLI |
| `openpedal-engine` | Real-time sessions, supervisor, retries, `VirtualOutputCoordinator` | end-to-end with mocks |
| `openpedal-cli` | `openpedal probe/record/replay` | against the synthetic fixture |
| `openpedal-app` | Slint UI and controller | pure modules (`editor`, `curve_edit`, `viewmodel`, `undo`, `options`) |

## Translations

UI strings are written in English with `@tr("...")` in `crates/openpedal-app/ui/*.slint`.
Slint looks translations up by **context** (the enclosing component or
global name) and msgid. To add or change a string:

```powershell
python -I tools/check_translations.py --update   # adds new entries, keeps existing ones
# edit i18n/es/LC_MESSAGES/openpedal-app.po and fill the empty msgstr
python -I tools/check_translations.py            # must report 0 missing
```

The catalogs are bundled into the binary at build time
(`slint-build ... with_bundled_translations`).

## Icons

The logo and every icon size come from one geometry definition in
`tools/make_icons.py` (pure Python, no dependencies). After changing it:

```powershell
python -I tools/make_icons.py          # rewrites assets/logo.svg and assets/icons/*
```

`crates/openpedal-app/build.rs` embeds `assets/icons/openpedal.ico` in the
executable with `winresource`. If no resource compiler is found, the build
prints a warning and continues; the window icon is still set from Slint.

## Installer (MSI)

Needs the .NET SDK (8 or newer). WiX v5 is pinned as a local tool in
`dotnet-tools.json`, so nothing is installed globally:

```powershell
python -I tools/build_msi.py              # release build + target/wix/OpenPedal-<version>-x64.msi
python -I tools/build_msi.py --no-cargo   # reuse existing release binaries
```

The MSI is per-user (`%LOCALAPPDATA%\Programs\OpenPedal`, no UAC). To try it
without installing, extract it:
`msiexec /a target\wix\OpenPedal-<version>-x64.msi /qn TARGETDIR=C:\temp\msi`.
See [ADR-0012](adr/0012-per-user-msi-with-wix5.md) for why WiX v5 is used
rather than cargo-wix or WiX v6/v7.

## Manual UI checks

Before a release, run [testing/manual-checklist.md](testing/manual-checklist.md)
on the release build and add a dated entry to its run log.

## Adding a pedal

See [device-support.md](device-support.md). In short:
`openpedal probe --descriptor`, then
`openpedal record --vid XXXX --pid YYYY -o pedal.oprec`, then a
`devices/<id>.toml`, then a golden test using the recording.

## Fixtures

`tests/fixtures/t3pm-real.oprec` is a **real T3PM capture** (M0): throttle
only, then brake only, then free sweeps. It is built from raw `openpedal
record` captures by `tests/fixtures/make_t3pm_real.py`, which replaces the
device instance path and the USB serial number before the file goes into the
repository. The golden test `replay_real_t3pm_fixture` (in `openpedal-cli`)
pins its decoded values. Do not commit raw captures: always run them through
that script (or an equivalent) first.

To inspect a device without changing it:
`openpedal probe --features` prints every feature report (GET_FEATURE only).
