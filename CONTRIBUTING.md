# Contributing to OpenPedal

Thanks for helping. OpenPedal is a Windows app in Rust + Slint that
configures sim-racing pedals with no proper desktop tool. Contributions of
all sizes are welcome: bug reports, new pedal definitions, translations,
docs and code.

## Ways to help

- **Report a bug:** open an issue with the "Bug report" template. Attach the
  diagnostics file (Settings → Save diagnostics) when you can.
- **Add a pedal:** most pedals need **no code**, only a device definition
  (TOML). Follow [docs/device-support.md](docs/device-support.md):
  1. `openpedal-cli probe --descriptor --features` (read-only),
  2. `openpedal-cli record --vid XXXX --pid YYYY -o pedal.oprec`, pressing
     **one pedal at a time**,
  3. write `devices/<vendor>-<model>.toml`,
  4. anonymize the capture with a script like
     `tests/fixtures/make_t3pm_real.py` (it removes the serial and the device
     path), and add a golden test.
  Or open a "New pedal" issue with the `probe` output and we will help.
  **Shortcut:** run the in-app pedal setup (Devices → Set up as pedals…).
  It writes `devices\custom-<vid>-<pid>.toml` in your OpenPedal data
  folder, a working (unverified) definition to start from, and **Share with
  OpenPedal…** on the device's card opens a pre-filled "New pedal" issue
  with that definition in your clipboard.
- **Name a pedal set:** add its USB ids to
  [devices/catalog.toml](devices/catalog.toml) (vendor, name, VID, PID and
  where the ids come from) so the Devices page shows it by name.
- **Share a profile:** add a good setup to the website's community gallery,
  as explained in [community/README.md](community/README.md).
- **Translate:** the catalogs live in `i18n/<lang>/LC_MESSAGES/`. See
  "Translations" in [docs/development.md](docs/development.md).

## Development

Read [docs/development.md](docs/development.md) (build, run with
`--simulate`, tests, translations, icons, installer) and
[docs/architecture.md](docs/architecture.md).

Every change must pass the same checks as CI:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python -I tools/check_translations.py
python -I tools/make_icons.py --check
python -I tools/third_party_notices.py --check
```

Rules of the codebase:
- Tests for every new function. Pure logic stays out of UI and OS code so it
  can be unit-tested. OS access sits behind small traits with fakes.
- Code and docs in English. Every user-facing string goes through `@tr()`
  and gets its Spanish translation.
- `unsafe` is denied workspace-wide. Only `openpedal-output` (vJoy FFI) and
  `openpedal-windows` (Win32) allow it, with a `SAFETY:` comment per block.
- **Never write to a device** (output or SET_FEATURE reports) without an ADR
  (see ADR-0004 and ADR-0013).
- Decisions that are expensive to reverse get an ADR in `docs/adr/`.
- Keep `CHANGELOG.md` (`## [Unreleased]`) up to date.

## Pull requests

- One topic per PR, with a description of what changed and how you tested
  it (and on which pedals, if it touches devices).
- By contributing you agree that your work is licensed under
  **MIT OR Apache-2.0**, like the project.

## Code of conduct

This project follows the [Code of Conduct](CODE_OF_CONDUCT.md).
