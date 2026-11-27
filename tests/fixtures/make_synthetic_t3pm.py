"""Generates t3pm-synthetic.oprec, a SYNTHETIC recording matching the
placeholder T3PM definition (devices/thrustmaster-t3pm.toml).

It is not a capture of real hardware. It exists so `openpedal replay` and
the decoding tests have a deterministic input until a real capture (M0)
replaces it.

Run:  python -I tests/fixtures/make_synthetic_t3pm.py
"""
import json
import os

USAGES = [0x32, 0x35, 0x31]  # throttle = Z, brake = Rz, clutch = Y


def descriptor():
    # Mirrors openpedal_devices::descriptor::build_simple_axes_descriptor.
    d = [0x05, 0x01, 0x09, 0x04, 0xA1, 0x01]
    for u in USAGES:
        d += [0x0A, u & 0xFF, u >> 8]
    d += [0x15, 0x00, 0x27, 0xFF, 0xFF, 0x00, 0x00, 0x75, 0x10, 0x95, len(USAGES), 0x81, 0x02, 0xC0]
    return bytes(d)


def report(throttle, brake, clutch):
    return b"".join(v.to_bytes(2, "little") for v in (throttle, brake, clutch))


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    header = {
        "format": "oprec",
        "version": 1,
        "device": {
            "path": "synthetic://t3pm",
            "vendor_id": 0x044F,
            "product_id": 0x0000,
            "usage_page": 1,
            "usage": 4,
            "interface_number": 0,
            "manufacturer": "Thrustmaster (synthetic)",
            "product": "T3PM (synthetic)",
            "serial_number": None,
        },
        "descriptor": descriptor().hex(),
    }
    lines = [json.dumps(header, separators=(",", ":"))]
    steps = 200
    for i in range(steps):
        # Brake: triangle 1000 -> 64000 -> 1000. Throttle at rest. Clutch idle.
        phase = i / (steps - 1)
        tri = phase * 2 if phase < 0.5 else 2 - phase * 2
        brake = round(1000 + tri * 63000)
        lines.append(json.dumps({"t_us": i * 2000, "data": report(0, brake, 2000).hex()}, separators=(",", ":")))
    with open(os.path.join(here, "t3pm-synthetic.oprec"), "w", newline="\n") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
