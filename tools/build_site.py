"""Assembles the landing page (site/) into a folder GitHub Pages can serve.

The page's images come from the repository itself (the app logo, the UI icons
and the screenshots in docs/images), so they are copied in at build time
instead of being duplicated under site/. After copying, every local
src/href in the HTML is checked to exist.

Usage:
    python -I tools/build_site.py                  # build into target/site
    python -I tools/build_site.py --out DIR        # build somewhere else

It also writes gallery.json from community/profiles/ (the community
profile gallery, docs/profile-sharing.md).

>>> local_refs('<img src="img/a.png"><a href="#x"></a><a href="https://x">'
...            '<link href="css/s.css"><a href="mailto:a@b">')
['img/a.png', 'css/s.css']
>>> e = gallery_entries(ROOT)
>>> all(set(x) == {"device", "deviceName", "path", "name", "notes", "toml"} for x in e)
True
>>> [x["deviceName"] for x in e if x["device"] == "thrustmaster-t3pm"][:1]
['Thrustmaster T3PM']
"""
import glob
import json
import os
import re
import shutil
import sys
import tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SITE = os.path.join(ROOT, "site")

# (source glob relative to ROOT, destination folder relative to the output)
COPIES = [
    ("assets/logo.svg", "img"),
    ("assets/icons/openpedal-32.png", "img/icons"),
    ("assets/icons/openpedal-256.png", "img/icons"),
    ("assets/ui-icons/*.svg", "img/ui-icons"),
    ("docs/images/*.png", "img/screens"),
]

REF = re.compile(r'\b(?:src|href)="([^"]+)"')


def local_refs(html):
    """Relative URLs referenced by src/href, in order (no anchors or URLs)."""
    out = []
    for ref in REF.findall(html):
        if ref.startswith(("#", "http:", "https:", "mailto:", "//", "data:")):
            continue
        out.append(ref.split("#")[0].split("?")[0])
    return out


def gallery_entries(root):
    """Community profiles, sorted by device and name, with their TOML text."""
    names = {}
    for f in glob.glob(os.path.join(root, "devices", "*.toml")):
        with open(f, "rb") as fh:
            d = tomllib.load(fh)
        d = d.get("device", d)  # id and name live in [device]
        if d.get("id") and d.get("name"):
            names[d["id"]] = d["name"]
    entries = []
    for f in glob.glob(os.path.join(root, "community", "profiles", "*", "*.toml")):
        # Text mode already turns CRLF into LF.
        with open(f, encoding="utf-8") as fh:
            text = fh.read()
        p = tomllib.loads(text)
        entries.append({
            "device": p["device"],
            "deviceName": names.get(p["device"], p["device"]),
            "path": os.path.relpath(f, root).replace(os.sep, "/"),
            "name": p["name"],
            "notes": p.get("notes", ""),
            "toml": text,
        })
    entries.sort(key=lambda e: (e["deviceName"].lower(), e["name"].lower()))
    return entries


def build(out):
    if os.path.isdir(out):
        shutil.rmtree(out)
    shutil.copytree(SITE, out, ignore=shutil.ignore_patterns("tests", "*.md", "package.json"))
    for pattern, dest in COPIES:
        files = glob.glob(os.path.join(ROOT, pattern))
        if not files:
            raise SystemExit(f"build_site: nothing matches {pattern}")
        os.makedirs(os.path.join(out, dest), exist_ok=True)
        for f in files:
            shutil.copy2(f, os.path.join(out, dest, os.path.basename(f)))
    with open(os.path.join(out, "gallery.json"), "w", encoding="utf-8") as f:
        json.dump(gallery_entries(ROOT), f, ensure_ascii=False, indent=1)
    # Serve files as they are (no Jekyll processing on GitHub Pages).
    open(os.path.join(out, ".nojekyll"), "w").close()

    missing = []
    for page in glob.glob(os.path.join(out, "**", "*.html"), recursive=True):
        with open(page, encoding="utf-8") as f:
            html = f.read()
        base = os.path.dirname(page)
        missing += [r for r in local_refs(html) if not os.path.exists(os.path.join(base, r))]
    # Screenshot tabs build their URL from data-shot.
    with open(os.path.join(out, "index.html"), encoding="utf-8") as f:
        for shot in re.findall(r'data-shot="([^"]+)"', f.read()):
            if not os.path.exists(os.path.join(out, "img", "screens", shot + ".png")):
                missing.append(f"img/screens/{shot}.png")
    if missing:
        raise SystemExit("build_site: missing files: " + ", ".join(sorted(set(missing))))
    return out


def main():
    out = os.path.join(ROOT, "target", "site")
    if "--out" in sys.argv:
        out = os.path.abspath(sys.argv[sys.argv.index("--out") + 1])
    print("site built in", build(out))


if __name__ == "__main__":
    main()
