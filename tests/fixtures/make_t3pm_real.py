"""Builds t3pm-real.oprec from real T3PM captures (roadmap M0).

The fixture joins three captures made with `openpedal record` on
2026-11-27, one after the other (timestamps are shifted):

1. throttle only, pressed 3 times,
2. brake only, pressed fully,
3. free sweeps of every pedal (the only clutch movement).

The header is anonymized before the file goes into a public repository: the
Windows device instance path and the USB serial number are replaced. Report
bytes are kept exactly as captured.

Usage:
    python -I tests/fixtures/make_t3pm_real.py THROTTLE.oprec BRAKE.oprec SWEEPS.oprec
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

OUT = Path(__file__).resolve().parent / "t3pm-real.oprec"
FAKE_PATH = r"\\?\HID#VID_044F&PID_B678#fixture#{4d1e55b2-f16f-11cf-88cb-001111000030}"
GAP_US = 1_000_000


def anonymize(header: dict) -> dict:
    """Replaces the identifying fields of a recording header.

    >>> h = anonymize({"device": {"path": "x", "serial_number": "S1", "vendor_id": 1}})
    >>> h["device"]["path"].endswith("#fixture#{4d1e55b2-f16f-11cf-88cb-001111000030}")
    True
    >>> h["device"]["serial_number"] is None, h["device"]["vendor_id"]
    (True, 1)
    """
    device = dict(header["device"])
    device["path"] = FAKE_PATH
    device["serial_number"] = None
    return {**header, "device": device}


def join(captures: list[list[str]]) -> list[str]:
    """Joins captures: the first header (anonymized) and every report, with
    each capture shifted to start after the previous one.

    >>> a = ['{"format":"oprec","device":{"path":"p","serial_number":"s"}}', '{"t_us":5,"data":"00"}']
    >>> b = ['{"format":"oprec","device":{"path":"p","serial_number":"s"}}', '{"t_us":7,"data":"01"}']
    >>> [json.loads(l).get("t_us") for l in join([a, b])]
    [None, 0, 1000000]
    """
    first = json.loads(captures[0][0])
    out = [json.dumps(anonymize(first), separators=(",", ":"))]
    offset = 0
    for lines in captures:
        reports = [json.loads(l) for l in lines[1:] if l.strip()]
        if not reports:
            continue
        start = reports[0]["t_us"]
        for r in reports:
            r = {**r, "t_us": offset + r["t_us"] - start}
            out.append(json.dumps(r, separators=(",", ":")))
        offset += reports[-1]["t_us"] - start + GAP_US
    return out


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print(__doc__)
        return 2
    captures = [Path(p).read_text(encoding="utf-8").splitlines() for p in argv]
    OUT.write_text("\n".join(join(captures)) + "\n", encoding="utf-8", newline="\n")
    print(f"wrote {OUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
