# Configuration and Storage

## Locations

| What | Path |
| --- | --- |
| Profiles | `%APPDATA%\OpenPedal\profiles\<device-id>\<profile-slug>.toml` |
| App settings | `%APPDATA%\OpenPedal\settings.toml` |
| Hidden-device ledger | `%APPDATA%\OpenPedal\state\hidden-devices.toml` |
| Logs | `%LOCALAPPDATA%\OpenPedal\logs\` |
| Backups (before migrations or firmware writes) | `%APPDATA%\OpenPedal\backups\` |

The directories are resolved with the `directories` crate. A **portable mode**
is also available: if `portable.flag` sits next to the exe, everything is stored
next to the exe instead.

## Profile format

TOML, chosen because it is human-readable and editable and diff-friendly
([ADR-0007](adr/0007-profile-storage.md)):

```toml
schema_version = 1
name = "ACC - GT3"
device = "thrustmaster-t3pm"
created = 2026-11-27T15:00:00Z
modified = 2026-11-27T15:00:00Z
notes = "Soft brake start for trail braking"

[axes.throttle]
calibration = { min = 812, max = 64210 }
invert = false
deadzone = { lower = 0.02, upper = 0.01 }
curve = { kind = "linear" }
output = { min = 0.0, max = 1.0 }
smoothing = { kind = "none" }

[axes.brake]
calibration = { min = 1033, max = 61877 }
deadzone = { lower = 0.03, upper = 0.04 }
curve = { kind = "points", points = [[0.0,0.0],[0.3,0.15],[0.7,0.6],[1.0,1.0]] }
output = { min = 0.0, max = 0.92 }

[axes.clutch]
calibration = { min = 900, max = 63000 }
```

Rules:
- Missing fields fall back to the defaults from the device definition, then to
  core defaults.
- Calibration is stored **per profile** but can be shared. Settings can mark one
  calibration as "device default", and other profiles inherit it unless they
  override it. This saves users from recalibrating once per profile.
- Each physical unit is identified by its USB serial when one exists. When it
  does not, the profile applies to every unit of that model.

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
