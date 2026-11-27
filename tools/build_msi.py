"""Builds the OpenPedal per-user MSI (ADR-0012).

Steps: `cargo build --release` for the app and the CLI, then WiX v5 (pinned
as a local .NET tool in `dotnet-tools.json`) compiles `installer/openpedal.wxs`
into `target/wix/OpenPedal-<version>-x64.msi`.

Usage:
    python -I tools/build_msi.py              # build everything
    python -I tools/build_msi.py --no-cargo   # reuse existing release binaries
    python -I tools/build_msi.py --dry-run    # print the commands only

Run the doctests with: python -I -m doctest tools/build_msi.py
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def workspace_version(cargo_toml: str) -> str:
    """Version from the `[workspace.package]` table of the root Cargo.toml.

    >>> workspace_version('[workspace.package]\\nversion = "1.2.3"\\nedition = "2024"')
    '1.2.3'
    >>> workspace_version('[package]\\nversion = "9.9.9"\\n[workspace.package]\\nversion = "0.4.0"')
    '0.4.0'
    >>> workspace_version('[workspace]\\nmembers = []')
    Traceback (most recent call last):
    ...
    ValueError: no [workspace.package] version in Cargo.toml
    """
    section = re.search(r"^\[workspace\.package\]\s*$(.*?)(?=^\[|\Z)", cargo_toml, re.M | re.S)
    if section:
        m = re.search(r'^version\s*=\s*"([^"]+)"', section.group(1), re.M)
        if m:
            return m.group(1)
    raise ValueError("no [workspace.package] version in Cargo.toml")


def msi_version(version: str) -> str:
    """MSI ProductVersion: numeric `major.minor.patch`, pre-release dropped.

    >>> msi_version("0.1.0")
    '0.1.0'
    >>> msi_version("1.2.3-beta.1")
    '1.2.3'
    >>> msi_version("256.0.0")
    Traceback (most recent call last):
    ...
    ValueError: MSI versions need major < 256 and minor < 256: 256.0.0
    """
    core = version.split("-", 1)[0].split("+", 1)[0]
    major, minor, patch = (int(x) for x in core.split("."))
    if major > 255 or minor > 255 or patch > 65535:
        raise ValueError(f"MSI versions need major < 256 and minor < 256: {version}")
    return f"{major}.{minor}.{patch}"


def commands(version: str, cargo: bool) -> list[list[str]]:
    """The commands to run, in order.

    >>> [c[0] for c in commands("0.1.0", cargo=True)]
    ['cargo', 'dotnet', 'dotnet']
    >>> commands("0.1.0", cargo=False)[-1][-1].endswith("OpenPedal-0.1.0-x64.msi")
    True
    """
    out = ROOT / "target" / "wix" / f"OpenPedal-{version}-x64.msi"
    cmds = []
    if cargo:
        cmds.append(
            ["cargo", "build", "--release", "--locked", "-p", "openpedal-app", "-p", "openpedal-cli"]
        )
    cmds.append(["dotnet", "tool", "restore"])
    cmds.append(
        [
            "dotnet", "tool", "run", "wix", "build", str(ROOT / "installer" / "openpedal.wxs"),
            "-arch", "x64",
            "-d", f"Version={msi_version(version)}",
            "-d", f"BinDir={ROOT / 'target' / 'release'}",
            "-d", f"AssetsDir={ROOT / 'assets'}",
            "-d", f"RootDir={ROOT}",
            "-o", str(out),
        ]
    )
    return cmds


def main(argv: list[str]) -> int:
    version = workspace_version((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    cmds = commands(version, cargo="--no-cargo" not in argv)
    for cmd in cmds:
        print("+", " ".join(cmd), flush=True)
        if "--dry-run" in argv:
            continue
        if subprocess.run(cmd, cwd=ROOT).returncode != 0:
            return 1
    if "--dry-run" not in argv:
        print(f"MSI: {cmds[-1][-1]}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
