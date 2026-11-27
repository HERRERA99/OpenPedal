# Configuration and Storage

## Locations

| What | Path |
| --- | --- |
| Profiles | `%APPDATA%\OpenPedal\profiles\<device-id>\<profile-slug>.toml` |
| App settings | `%APPDATA%\OpenPedal\settings.toml` |
| Device-default calibrations | `%APPDATA%\OpenPedal\calibration\<device-id>.toml` |
| User device definitions | `%APPDATA%\OpenPedal\devices\*.toml` |
| Hidden-device ledger | `%LOCALAPPDATA%\OpenPedal\state\hidden-devices.toml` (also in portable mode, ADR-0011) |
| Logs | `%LOCALAPPDATA%\OpenPedal\logs\` |
| Backups (before migrations or firmware writes) | `%APPDATA%\OpenPedal\backups\` |

The base folders come from `directories::BaseDirs`. A **portable mode** is
also available: if `portable.flag` sits next to the exe, data is stored in
`<exe dir>\OpenPedalData`. The recovery ledger stays in `%LOCALAPPDATA%`, so
every copy of OpenPedal run by the same user shares it. Device ids are
validated before they are used in any path.

## Profile format

TOML, chosen because it is human-readable and editable and diff-friendly
([ADR-0007](adr/0007-profile-storage.md)):

```toml
schema_version = 1
name = "ACC - GT3"
device = "thrustmaster-t3pm"
created = "2026-11-27T15:00:00Z"
modified = "2026-11-27T15:00:00Z"
notes = "Soft brake start for trail braking"

# Every axis section and every field is optional: only what the user changed
# is stored ("overrides"). The rest is inherited.
[axes.throttle]
deadzone = { lower = 0.02, upper = 0.01 }

[axes.brake]
calibration = { min = 1033, max = 61877 }   # profile-specific calibration
deadzone = { lower = 0.03, upper = 0.04 }
curve = { kind = "points", points = [[0.0,0.0],[0.3,0.15],[0.7,0.6],[1.0,1.0]] }
output = { min = 0.0, max = 0.92 }
smoothing = { kind = "ema", alpha = 0.5 }
```

Rules:
- Each field resolves to the profile override, then the device definition's
  default for that axis, then the core default (`storage::resolve`).
- Calibration resolves to the profile override, then the **device-default
  calibration** (`calibration/<device-id>.toml`, written by the wizard's
  "Device default" button), then the native range. Users calibrate once and
  every profile inherits it.
- The editor saves only what changed (`AxisOverride::from_edit`), so later
  changes to device defaults still reach untouched fields.
- Curve points must start at (0,0), end at (1,1), increase in x by at least
  0.005 and never decrease in y. Floors and ceilings go in `output`.
- Imports are validated against the target device's definition: same device
  id, only that device's axes, and valid resolved values.
- **Physical units** are identified by a *unit key*: `<device id>--<serial>`
  when the device reports a USB serial (lower-cased, letters and digits
  only), otherwise the device id. The device-default calibration
  (`calibration/<unit key>.toml`), the editor and the live configuration
  are per unit, so two identical pedal sets with serials calibrate
  independently. Until a unit has its own file, the model-wide
  `calibration/<device id>.toml` is used, so older data keeps working.
  Without a serial, every unit of the model shares one calibration.
- **Profiles are per model**: identical pedal sets share the same profile
  list (curves and dead zones are preferences, not properties of the
  hardware). A profile-only calibration therefore applies to every unit
  that uses that profile (review R42).

## Versioning and migrations

- Every file carries `schema_version`.
- `openpedal-storage` holds a chain of migrations `vN → vN+1`. Before
  migrating, the original file is copied to `backups/`.
- Unknown future versions are opened **read-only**, and the user is warned.

## Writing safely

Writes are atomic: the file is written to `*.tmp`, `fsync`ed, then renamed. A
crash can therefore never leave a half-written profile.

## Import and export

- One profile is exported as a single `.toml` file. A full backup is a `.zip`
  of the whole profiles directory.
- Imports are validated against the schema and the device definition. Invalid
  values are rejected, with field-level messages.
