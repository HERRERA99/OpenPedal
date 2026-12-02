# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [0.5.0] – 2026-12-02

Per-game profiles, a practice page, new filters and profile sharing.

### Fixed
- **The app seemed to hang after some clicks.** Turning the virtual output
  on or off (output mode, tray pause, extra axes, Unhide all, a pedal set
  plugged in) ran HidHide and vJoy on the UI thread for about half a
  second, so the window could not repaint. That work now runs in the
  background, in order: a pill at the top right says what is happening and
  the output switch shows a spinner and cannot be clicked twice. UI actions
  slower than 100 ms are now logged (they appear in the diagnostics ZIP).

### Changed
- **Website** brought up to date: tiles for per-game profiles, brake
  practice, the new filters and sensor check, profile sharing, in-game
  shortcuts and the extra axes; Games and Practice screenshots; two new
  FAQs; a neutral "latest version" pill; structured data for search
  engines. On phones the screenshot tabs are one row that scrolls.
- Screenshots in `docs/images` regenerated in English from the current app
  (`--screenshot` now leaves this machine's running programs out of the
  Games page).

### Added
- **New smoothing filters.** *One Euro* (smooth at rest, almost no lag on
  fast presses; the time between reports is measured so it works with
  devices that only report while moving) and *Median of 3* (removes the
  spikes of worn potentiometers), next to the moving average.
- **Sensor check during calibration.** Jitter and spikes are measured for
  each pedal; the dialog suggests a dead zone and a filter and can apply
  them (`docs/signal-pipeline.md`).
- **Curve presets by pedal type**: load-cell brake, potentiometer brake and
  clutch bite point (also in the website demo).
- **Share profiles as a code.** Profiles → **Copy code** puts a one-line
  code on the clipboard; **Paste code** imports one (calibration is never
  shared).
- **Community gallery** on the website: reviewed profiles from
  `community/profiles/`, with Copy code and Download
  (`docs/profile-sharing.md`).
- **Diagnostics as a ZIP.** Settings → Save diagnostics now asks where to
  save a ZIP with the report, the settings, the last four log files (2 MB
  each at most) and the pedal definitions you created.
- **Share with OpenPedal…** on pedal sets set up in the app: copies the
  definition and opens a pre-filled "New pedal" issue, so new pedals can
  become officially supported.
- **Keyboard shortcuts that work in games** (off by default): Ctrl+Alt+N /
  Ctrl+Alt+B for the next / previous profile and Ctrl+Alt+P to pause the
  virtual output; configurable in `settings.toml`, and conflicts with other
  programs are reported.
- **Per-game profiles.** A new **Games** page lists your games and the
  profile each pedal set uses in them. When a game starts, OpenPedal
  switches to its profile; when it closes, the previous profile comes back.
  Add a game by picking it from the running programs or browsing for its
  `.exe`. The first running game in the list wins, a profile picked by hand
  is kept, and unsaved changes are never discarded. Turn it off with
  **Switch automatically** (`docs/game-profiles.md`).
- **Practice page.** A live trace of the last 6 seconds of throttle and
  brake, and a brake-target drill: choose a target and a tolerance, press
  and release, and see each press's peak, error and time to the band, plus
  presses on target, average error and consistency over the last 20
  (`docs/practice.md`).
- **Extra virtual axes.** Per pedal set, publish throttle and brake combined
  on one axis (vJoy X) for older games, and/or a rudder from the clutch and
  throttle (vJoy Rx) for flight simulators, next to the normal axes
  (`docs/combined-axes.md`).

## [0.4.0] – 2026-11-28

Use OpenPedal with any USB pedal set, and a website to download it.

### Added
- **Pedal setup: use any USB pedal set.** Devices without a definition are
  listed on the Devices page under "Other controllers", with a **Set up as
  pedals…** button. The dialog asks you to press the throttle, brake and
  clutch in turn, finds the axis each one moves (and whether it rests high),
  and saves an unverified definition in your data folder. The engine uses
  it at once, without a restart. **Set up again** on the device's card
  replaces it. Nothing is written to the device.
- **Catalogue of 23 known USB pedal sets** (`devices/catalog.toml`, from the
  community simracing hwdb): Fanatec CSL / CSL Elite, Heusinkveld Sprint /
  Ultimate, Asetek Invicta / Forte, Cammus, Simsonn, Leo Bodnar pedal
  controllers, Thrustmaster T-LCM and more appear by name.
- **Website** at <https://herrera99.github.io/OpenPedal/> (`site/`, deployed
  to GitHub Pages). It has an interactive pedal and response-curve demo
  that uses the app's own curve maths, live download links for the latest
  release, English and Spanish, and no cookies or trackers
  (`docs/website.md`).

## [0.3.0] – 2026-11-28

A full redesign of the interface: premium, red, and built to grow.

### Changed
- **New look.** Racing red is the brand colour. The design has near-black
  layered surfaces, consistent radii, spacing and type, an original icon
  set and a red logo. Dark and light themes are both tuned, and the app no
  longer picks up the Windows accent colour.
- **Navigation rail** with icons. Pages use a common header and panel
  layout. The pedal editor has a sticky action bar showing the save state
  ("All changes saved" / "Unsaved changes").
- Pedal tabs, meters and calibration rows follow the device's axes.
- Setup wizard and calibration are proper modal dialogs. Drivers show
  status pills and progress bars, and toasts appear at the bottom right.
- **Scalable UI code:** design tokens, a component library, one page file
  and one state global per feature (`docs/ui-ux.md`). Rust callbacks are
  registered on the feature globals.

### Fixed
- **Live bars changed size while a pedal was pressed** (the brake column
  followed the width of its percentage text). Meters now have a fixed
  width. A headless UI test checks their size and position.

### Added
- Full keyboard use of the new controls (arrows, Home/End, Enter, Escape)
  with visible focus. Every interactive target is at least 32 px high.
- Profile drop-down that scrolls for long lists.
- Headless UI tests (`crates/openpedal-app/src/ui_tests.rs`).

## [0.2.2] – 2026-11-28

### Fixed
- **Self-update did not install.** The update helper was started as a
  detached process, and Windows PowerShell without a console exits without
  running its script. The MSI was downloaded but never installed. The
  helper now runs with a hidden console, its script is passed with
  `-EncodedCommand` (no quoting issues), and it writes
  `%LOCALAPPDATA%\OpenPedal\logs\update-helper.log` and `update-msi.log`.
  Verified end to end on 2026-11-28 (0.2.0 → 0.2.1 from the app).
  **0.2.0 and 0.2.1 cannot update themselves**: download the next version
  manually once.

## [0.2.1] – 2026-11-28

### Fixed
- Uninstalling now removes the "Start with Windows" entry (it was left
  pointing at the deleted exe). Major upgrades keep it.
- CI: the icon check compared compressed PNG bytes, which differ between
  zlib builds; it now compares pixels.

## [0.2.0] – 2026-11-27

First public release: setup wizard, one-click drivers, real T3PM support,
self-update, tray, MSI installer.

### Added
- **Self-update** (ADR-0015): Ed25519-signed `latest.json` in every GitHub
  Release, opt-in daily check, *Check now*, update banner, *Skip this
  version*, verified MSI download and automatic restart.
- **Release workflow**: pushing a `vX.Y.Z` tag builds, checks, packages
  (MSI, portable ZIP, `SHA256SUMS`), signs the manifest and publishes the
  GitHub Release (`docs/release/releasing.md`).
- `openpedal-cli release keygen|manifest|sign|verify`.
- Settings: *Updates* and *About* cards (with the `AboutSlint` attribution
  required by the Slint Royalty-free License) and third-party licenses.
- `assets/THIRD-PARTY-NOTICES.txt` (generated, shipped in the MSI and ZIP).
- `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, issue/PR
  templates, and a user guide in English and Spanish.
- **System tray icon** with *Open* / *Quit*. Closing the window while a
  virtual output is active hides it to the tray, and "Start minimized" starts
  hidden in the tray.
- **App icon and logo** (original artwork): `assets/logo.svg`, PNG sizes and a
  multi-size ICO generated by `tools/make_icons.py`. The icon is embedded in
  the executable and shown in the window, taskbar and sidebar.
- **"System" theme** that follows the Windows app theme.
- Manual UI checklist with its first run: `docs/testing/manual-checklist.md`.
- **Tray menu**: a profile submenu for the selected pedal set, *Pause virtual
  output* (pedals visible to games again, preference unchanged), and a
  one-time notice when closing keeps the app in the tray. The first pedal set
  that arrives is selected automatically.
- **Per-unit identity** (review R42): the device-default calibration, editor
  and live configuration are keyed by model + USB serial when the device
  reports one, with a fallback to the model-wide calibration file. Profiles
  stay per model.
- **MSI installer** (ADR-0012): per-user, no UAC, Start-menu shortcut.
  Built with WiX v5 (`python -I tools/build_msi.py`) and by CI as an
  artifact. The CLI is installed as `openpedal-cli.exe`.
- Code signing study: `docs/release/code-signing.md` (Q7).
- **Real T3PM support (M0)**: the definition now holds values captured from
  the hardware (`044F:B678` "T-Pedals", throttle = Rz, brake = Z,
  clutch = Slider, inverted, 50 Hz) and is no longer a placeholder. The
  synthetic fixture is replaced by an anonymized real capture with a golden
  test.
- **First-run setup wizard**: welcome → pedals (live bars) → drivers
  (one-click install) → calibration → output. It opens on the first launch
  and from Settings, and can be skipped.
- **One-click driver install** (ADR-0014): "Install…" on the Setup page
  downloads the pinned official vJoy 2.2.2.0 / HidHide 1.5.230 installer,
  checks its size, SHA-256 and Authenticode signer, then opens the official
  wizard with a UAC prompt. Progress is shown, and the drivers are
  re-detected afterwards.
- `openpedal probe --features` reads feature reports (read-only), and
  `probe` shows USB serial numbers.

### Fixed
- vJoy (OpenPedal's own output) was listed as an unsupported game controller.
- A saved light theme was ignored at start-up.
- After a language switch, texts formatted in Rust stayed in the old language.
- The profile delete confirmation was English-only and showed the file name
  instead of the profile name.
- Imported profiles reused the original's display name; they now get
  "Name (2)". Import and export now show their own confirmation toasts.
- Removing the last curve point now gives a linear curve again and no longer
  leaves the profile marked as changed.
- Warning texts had poor contrast in the light theme.
- The diagnostics button is now labelled "Save diagnostics" in both
  languages, matching what it does.
- Fixes from Codex review round 4 (`docs/plan/v0.1.0-review-log.md`):
  - When the virtual output fails or the session stops, the pedal is
    un-hidden and virtual mode can be re-enabled (R32). A failed hand-over to
    the session rolls the hiding back.
  - Only one pedal set can use the virtual device at a time, and a vJoy
    device already owned in this process counts as busy (R33).
  - HidHide's inverted application list is detected and refused instead of
    blinding OpenPedal (R34).
  - Cloaking stays on while any virtual session needs it, including for
    pedals the user had hidden before (R35).
  - `--data-dir` no longer moves the recovery ledger for real hardware (R36).
  - "Unhide all pedals" also finds supported pedals in HidHide's list that
    are disconnected or were hidden by another copy (R37).
  - Simulation mode uses its own data folders and never opens vJoy (R38).
  - The calibration wizard really saves "Only this profile" (pinned as an
    explicit override) and only reports success once the file is written;
    on failure the wizard keeps its results (R39).
  - `openpedal replay` uses the saved device calibration (`--data-dir`,
    `--no-saved-calibration`) (R40).
  - Undo/redo keeps calibration inheritance after the device default
    changes (R41).
  - A profile from a newer version that cannot be read no longer replaces
    the active configuration, and it exports byte for byte (R43).
  - vJoy is loaded from its registered install folder, and an unloadable
    DLL is reported as such instead of "not installed" (R44).
  - Session retries keep their backoff unless the session ran for 30 s (R45).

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
