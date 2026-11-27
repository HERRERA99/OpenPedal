"""Assembles the files of a GitHub Release into dist/ (ADR-0015).

Run after `python -I tools/build_msi.py` (which builds the release binaries
and the MSI). Produces:

    dist/OpenPedal-<v>-x64.msi           per-user installer
    dist/OpenPedal-<v>-x64-portable.zip  OpenPedal.exe + CLI + licenses + portable.flag
    dist/latest.json                     update manifest (sign it next)
    dist/release-notes.md                this version's CHANGELOG section
    dist/SHA256SUMS                      checksums of the binaries

Signing `latest.json` is a separate step, because it needs the private key:
    target/release/openpedal.exe release sign dist/latest.json   (OPENPEDAL_UPDATE_KEY)

Usage: python -I tools/package_release.py [--date YYYY-MM-DD]
Doctests: python -I -m doctest tools/package_release.py
"""

from __future__ import annotations

import datetime as _dt
import hashlib
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"
sys.path.insert(0, str(ROOT / "tools"))
from build_msi import workspace_version  # noqa: E402


def changelog_section(changelog: str, version: str) -> str:
    """Body of the `## [version]` section (falls back to `[Unreleased]`).

    >>> cl = "# C\\n\\n## [Unreleased]\\n- u\\n\\n## [0.2.0] - 2026-12-01\\n### Added\\n- a\\n\\n## [0.1.0]\\n- old\\n"
    >>> changelog_section(cl, "0.2.0")
    '### Added\\n- a'
    >>> changelog_section(cl, "9.9.9")
    '- u'
    >>> changelog_section("nothing", "1.0.0")
    ''
    """
    def body(header: str) -> str | None:
        pattern = r"^## \[" + re.escape(header) + r"\][^\n]*\n(.*?)(?=^## \[|\Z)"
        m = re.search(pattern, changelog, re.M | re.S)
        return m.group(1).strip() if m else None

    return body(version) or body("Unreleased") or ""


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def sums_line(digest: str, name: str) -> str:
    """One `sha256sum`-compatible line (binary mode).

    >>> sums_line("ab" * 32, "x.msi")
    'abababababababababababababababababababababababababababababababab *x.msi'
    """
    return f"{digest} *{name}"


def main(argv: list[str]) -> int:
    version = workspace_version((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    date = argv[argv.index("--date") + 1] if "--date" in argv else _dt.date.today().isoformat()
    rel = ROOT / "target" / "release"
    msi_src = ROOT / "target" / "wix" / f"OpenPedal-{version}-x64.msi"
    if not msi_src.exists():
        print(f"missing {msi_src}: run tools/build_msi.py first")
        return 1
    if DIST.exists():
        shutil.rmtree(DIST)
    DIST.mkdir()
    msi = DIST / msi_src.name
    shutil.copy2(msi_src, msi)

    zip_path = DIST / f"OpenPedal-{version}-x64-portable.zip"
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED) as z:
        z.write(rel / "openpedal-app.exe", "OpenPedal/OpenPedal.exe")
        z.write(rel / "openpedal.exe", "OpenPedal/openpedal-cli.exe")
        for f in ("LICENSE-MIT", "LICENSE-APACHE"):
            z.write(ROOT / f, f"OpenPedal/{f}")
        z.write(ROOT / "assets" / "THIRD-PARTY-NOTICES.txt", "OpenPedal/THIRD-PARTY-NOTICES.txt")
        # Keeps all data next to the exe (see Paths::resolve).
        z.writestr("OpenPedal/portable.flag", "")

    subprocess.run(
        [str(rel / "openpedal.exe"), "release", "manifest", "--version", version,
         "--date", date, "--msi", str(msi), "-o", str(DIST / "latest.json")],
        check=True,
    )
    notes = changelog_section((ROOT / "CHANGELOG.md").read_text(encoding="utf-8"), version)
    (DIST / "release-notes.md").write_text(notes + "\n", encoding="utf-8", newline="\n")
    lines = [sums_line(sha256(p), p.name) for p in (msi, zip_path)]
    (DIST / "SHA256SUMS").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    for p in sorted(DIST.iterdir()):
        print(f"{p.name}  {p.stat().st_size} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
