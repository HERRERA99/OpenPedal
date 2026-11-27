# ADR-0012: Per-user MSI built with WiX v5

- **Status:** Accepted
- **Date:** 2026-11-27

## Context
The roadmap (M5) asks for an MSI. The original plan was `cargo-wix`.
OpenPedal itself needs no administrator rights: its data lives in
`%APPDATA%` and `%LOCALAPPDATA%`, and "Start with Windows" uses the per-user
`Run` key. vJoy and HidHide are separate driver installers that need
elevation anyway (ADR-0008/0010).

## Decision
- **Per-user MSI** (`Scope="perUser"`), installed to
  `%LOCALAPPDATA%\Programs\OpenPedal` with no UAC prompt, a Start-menu
  shortcut and the app icon in "Installed apps". Major upgrades replace older
  versions.
- The app is installed as `OpenPedal.exe`. The CLI is installed as
  `openpedal-cli.exe`, because `openpedal.exe` would be the same file name
  (Windows names are case-insensitive).
- **WiX Toolset v5**, pinned as a local .NET tool (`dotnet-tools.json`), and
  invoked by `tools/build_msi.py`. The source is `installer/openpedal.wxs`.
  CI builds the MSI and uploads it as an artifact.
- Drivers are **not bundled**. The app keeps guiding the user to the official
  releases.

## Alternatives considered
- **cargo-wix:** convenient, but it drives WiX v3. WiX v3 is
  end-of-life and needs the .NET Framework 3.5 feature on the build machine.
- **WiX v6/v7:** current, but using it requires accepting the "Open Source
  Maintenance Fee" EULA (error `WIX7015`). That is the maintainer's decision
  to make. WiX v5 uses the same `v4/wxs` schema, so moving up later only
  means changing the pinned version in `dotnet-tools.json` and accepting
  that EULA.
- **Per-machine MSI:** puts the app in Program Files, but every install and
  update would need elevation, for no benefit.
- **MSIX:** needs signing even for sideloading. Code signing is still open
  (Q7).

## Consequences
- Installing and updating need no administrator rights.
- Uninstalling leaves the user's data (profiles, settings) in place, which is
  the usual Windows behaviour. If "Start with Windows" was on, the `Run`
  value stays behind and points to a missing file. Windows ignores such
  entries, but it should be cleaned up (open item for the uninstaller or a
  custom action).
- The MSI is **unsigned** until Q7 is resolved, so SmartScreen and Smart App
  Control will block or warn on download.
- Component GUIDs in `openpedal.wxs` are fixed and must never change.
