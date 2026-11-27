# Device Support

## Goal

Adding support for a new pedal set should ideally require **only a
declarative device definition file** and a few recorded HID captures for
tests. Rust code is needed only for devices with non-standard protocols.

## Device definition (`devices/*.toml`)

Example. The **values are placeholders** until the M0 discovery spike captures
the real ones (see [open-questions.md](open-questions.md)):

```toml
schema_version = 1

[device]
id = "thrustmaster-t3pm"           # stable id, used as the profile key
name = "Thrustmaster T3PM"
vendor = "Thrustmaster"
driver = "generic-hid"             # or the name of a custom Rust driver

# One or more ways the device can show up on USB.
[[device.match]]
via = "t.rj12-usb-adapter"
vid = 0x044F                       # Thrustmaster
pid = 0x0000                       # TODO: capture in M0
usage_page = 0x01                  # Generic Desktop
usage = 0x04                       # Joystick

[[axes]]
id = "throttle"
hid_usage = 0x32                   # Z  (TODO: verify)
bits = 16
[[axes]]
id = "brake"
hid_usage = 0x35                   # Rz (TODO: verify)
bits = 16
[[axes]]
id = "clutch"
hid_usage = 0x31                   # Y  (TODO: verify)
bits = 16

[capabilities]
on_device_calibration = "unknown"  # yes | no | unknown → decided in M0
# polling_rate_hz = 500            # integer, omit while unknown

# Defaults per axis: any AxisConfig field except `calibration`
# (calibration is measured per device; v0.1 stores it per model, see configuration.md).
[defaults.brake]
curve = { kind = "preset", name = "brake-soft-start" }
deadzone = { lower = 0.03, upper = 0.03 }
```

The generic HID driver parses the device's **HID report descriptor** at
runtime and locates each axis by its usage, so byte offsets rarely need to be
hard-coded. Explicit `offset`/`bits` overrides are available for broken
descriptors.

## Custom drivers

You need one when:
- the device exposes a vendor-specific protocol (feature reports for on-device
  calibration, LEDs, firmware info);
- the pedals are only reachable **through a wheel base**, where they appear as
  axes of the wheel's HID device and must be separated from the wheel axes;
- reports need stateful decoding.

Custom drivers implement `DeviceDriver` (and optionally `OnDeviceConfig`) and
register themselves in `openpedal-devices::registry` by name. The TOML file
points at them with `driver = "<name>"`.

## Contributor workflow (`openpedal-cli`)

```powershell
openpedal probe                    # list HID devices with VID/PID/usages + dump the report descriptor
openpedal record --vid 044F --pid XXXX --seconds 20 -o t3pm-sweep.oprec
openpedal replay t3pm-sweep.oprec --device devices/thrustmaster-t3pm.toml   # print decoded axes
```

A device PR must include:
1. the TOML definition;
2. at least one recording that sweeps every pedal from rest to full travel;
3. a golden test that decodes the recording.

## Device: Thrustmaster T3PM (v1 target)

Facts to confirm in M0:
- **Connection modes:** (a) directly to the PC with the T.RJ12 USB adapter, or
  (b) through a Thrustmaster wheel base over RJ12. In mode (b) the pedal axes
  belong to the *wheel's* HID device, which probably needs a custom driver that
  only maps the pedal axes.
- **Sensors:** contactless magnetic (Hall effect), 3 pedals.
- **On-device configuration:** unknown. Thrustmaster stores calibration in
  device memory for some accessories that use the T.RJ12 adapter, so this is
  worth probing (feature reports in the HID descriptor). **No writes will be
  attempted** before the protocol is understood and a read-back/restore path
  exists.
- **Interaction with Thrustmaster's official drivers and control panel:** these
  may be installed at the same time. Coexistence must be checked.
