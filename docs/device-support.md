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
# (calibration is stored per physical unit, see configuration.md).
[defaults.brake]
curve = { kind = "preset", name = "brake-soft-start" }
deadzone = { lower = 0.03, upper = 0.03 }
```

The generic HID driver parses the device's **HID report descriptor** at
runtime and locates each axis by its usage, so byte offsets rarely need to be
hard-coded. Explicit `offset`/`bits` overrides are available for broken
descriptors.

## Pedal setup (learned, unverified definitions)

For pedals without a definition, the app writes one by itself. Since 0.4.0
the Devices page lists every game controller without a definition (and any
catalogue pedal set with a Generic Desktop collection) under "Other
controllers", with **Set up as pedals…**:

1. `AxisProbe` (`openpedal-engine`) opens the device read-only, parses its
   report descriptor and keeps the latest value of every **candidate axis**:
   Input fields on page 0x01 X..Wheel (0x30–0x38) or page 0x02 rudder,
   throttle, accelerator, brake, clutch, at least 6 bits wide and 64
   logical steps.
2. For each pedal (throttle, brake, clutch; any can be skipped),
   `PedalLearner` (`openpedal-devices::learn`) takes the rest position of
   every axis (the first reading, for devices that report only on change),
   picks the axis that moved most (at least 50 % of its range, not already
   used), and finishes once it returns to within 15 % of rest. An axis that
   rests above the middle is inverted.
3. `build_definition` writes `custom-<vid>-<pid>` with `placeholder = true`,
   a match on VID/PID and the interface's usage page and usage, the axes by
   `hid_usage` (or by explicit bit offset when two fields share a usage),
   and default `invert` and 2 % dead zones. The text is parsed again before
   it is saved to `<data>\devices\`, and `Engine::add_definition` starts
   the session at once.

A learned file is a good starting point for an official definition: rename
the id, check the axes with `openpedal-cli replay`, add a recording and a
golden test (see the contributor workflow below).

### Sharing a learned definition

**Share with OpenPedal…** on a learned device's card copies
`custom-<vid>-<pid>.toml` to the clipboard and opens the "New pedal" issue
form (`.github/ISSUE_TEMPLATE/new_pedal.yml`) with the title, model and a
device summary (VID:PID, manufacturer, product, usage) filled in through the
URL (`crates/openpedal-app/src/promote.rs`). The definition goes through the
clipboard, into the form's *Definition* field, because long URLs can be cut
when Windows opens them; the URL stays under 1,800 characters. Maintainers
then review it, ask for a recording if needed, and add it to `devices/`.

## Catalogue of known pedal sets (`devices/catalog.toml`)

Names and USB ids only, no axis layouts, so a catalogue entry never drives
a session by itself. It is used to show the real name on the Devices page
and in the pedal setup, and to list a pedal set even when its top-level
collection is not a joystick. It was seeded from the community
[simracing hwdb](https://github.com/JacKeTUs/simracing-hwdb). Tests check
that it parses, that no id appears twice, and that it does not shadow a
built-in definition.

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

### Measured in M0 (2026-11-27, Windows 11, T.RJ12 USB adapter)

| Item | Value |
| --- | --- |
| USB id | `044F:B678`, manufacturer "Thrustmaster", product **"T-Pedals"**, reports a USB serial |
| Top-level collection | Generic Desktop **Gamepad** (0x01:0x05), no report ids |
| Axes | 3 × 16-bit, logical `0..=1023` (10-bit resolution) |
| Mapping | **throttle = Rz (0x35)**, **brake = Z (0x32)**, **clutch = Slider (0x36)**. Confirmed by pressing each pedal alone |
| Direction | Inverted: 1023 at rest, 0 fully pressed (the definition sets `invert = true`). The clutch rests at ~1005 |
| Rate | Reports only while something moves, one every 20 ms (50 Hz) |
| Other reports | 37 vendor input bytes (page 0xFF00) after the axes; a 32-byte vendor output report; one feature report (page 0xFFF0) declared as 63 bytes |
| Feature report | Returns 8 constant bytes `f2 00 00 00 00 01 01 03` (read with `openpedal probe --features`, GET_FEATURE only). No calibration state is readable |

Consequence: the T3PM uses the **virtual path** (vJoy + HidHide). On-device
configuration is not pursued (ADR-0013). The capture used by the golden test
is `tests/fixtures/t3pm-real.oprec`, anonymized by
`tests/fixtures/make_t3pm_real.py`.

Still open:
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
