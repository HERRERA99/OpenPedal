"""Keeps the gettext catalogs in sync with the Slint UI (ADR-0009).

Slint looks translations up by (context, msgid), where the context is the
name of the component or global that contains the @tr() call. The UI lives in
several folders (tokens/, components/, pages/), so every *.slint file below
ui/ is scanned. When a string moves to another component its context changes;
--update carries the existing translation over by msgid.

Usage:
    python -I tools/check_translations.py            # check, exit 1 if incomplete
    python -I tools/check_translations.py --list     # print context|msgid
    python -I tools/check_translations.py --update   # rewrite catalogs with
        msgctxt entries, keeping existing translations (matched by msgid)
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
UI = os.path.join(ROOT, "crates", "openpedal-app", "ui")
I18N = os.path.join(ROOT, "i18n")

TR = re.compile(r'@tr\("((?:[^"\\]|\\.)*)"')
OWNER = re.compile(r'\b(?:component|global)\s+([A-Za-z_][A-Za-z0-9_-]*)')
COMMENT = re.compile(r'//[^\n]*|/\*.*?\*/', re.S)
PO_ENTRY = re.compile(
    r'^(?:msgctxt "((?:[^"\\]|\\.)*)"\s*\n)?msgid "((?:[^"\\]|\\.)*)"\s*\nmsgstr "((?:[^"\\]|\\.)*)"',
    re.M,
)


def strip_comments(text):
    """Blank out comments, keeping offsets, so words like "component" in a
    comment are not taken for a declaration. String literals containing
    "//" (URLs) are kept: only comments outside quotes are removed."""
    out, i, n, in_str = [], 0, len(text), False
    while i < n:
        c = text[i]
        if in_str:
            out.append(c)
            if c == "\\" and i + 1 < n:
                out.append(text[i + 1])
                i += 2
                continue
            if c == '"':
                in_str = False
            i += 1
            continue
        if c == '"':
            in_str = True
            out.append(c)
            i += 1
            continue
        m = COMMENT.match(text, i)
        if m:
            out.append(re.sub(r"[^\n]", " ", m.group(0)))
            i = m.end()
            continue
        out.append(c)
        i += 1
    return "".join(out)


def entries_in(text, seen):
    """Append the (context, msgid) pairs of one file to `seen`."""
    text = strip_comments(text)
    owners = [(m.start(), m.group(1)) for m in OWNER.finditer(text)]
    for m in TR.finditer(text):
        ctx = ""
        for pos, name in owners:
            if pos < m.start():
                ctx = name
        key = (ctx, m.group(1))
        if key not in seen:
            seen.append(key)


def ui_files():
    return sorted(glob.glob(os.path.join(UI, "**", "*.slint"), recursive=True))


def entries():
    """(context, msgid) pairs in source order, without duplicates."""
    seen = []
    for path in ui_files():
        with open(path, encoding="utf-8") as f:
            entries_in(f.read(), seen)
    return seen


def self_test():
    """Regression checks for the context rules (review R001)."""
    sample = (
        "// The enclosing component name is the context.\n"
        "component Inner inherits Rectangle { Text { text: @tr(\"a\"); } }\n"
        "/* component Fake */\n"
        "export component Outer inherits Window {\n"
        "    Text { text: \"https://x//\" + @tr(\"b\"); }\n"
        "}\n"
    )
    got = []
    entries_in(sample, got)
    assert got == [("Inner", "a"), ("Outer", "b")], got
    nested = [f for f in ui_files() if os.path.dirname(f) != UI]
    assert nested, "no *.slint files found in ui/ subfolders"


def catalog(path):
    """{(ctx, msgid): msgstr} and {msgid: msgstr} (context-free fallback)."""
    with open(path, encoding="utf-8") as f:
        text = f.read()
    by_key, by_id = {}, {}
    for m in PO_ENTRY.finditer(text):
        ctx, mid, mstr = m.group(1) or "", m.group(2), m.group(3)
        if mid:
            by_key[(ctx, mid)] = mstr
            by_id.setdefault(mid, mstr)
    return by_key, by_id


def write(path, lang, ents, by_key, by_id):
    out = [
        'msgid ""',
        'msgstr ""',
        '"Project-Id-Version: OpenPedal\\n"',
        f'"Language: {lang}\\n"',
        '"MIME-Version: 1.0\\n"',
        '"Content-Type: text/plain; charset=UTF-8\\n"',
        '"Content-Transfer-Encoding: 8bit\\n"',
        "",
    ]
    for ctx, mid in ents:
        mstr = by_key.get((ctx, mid)) or by_id.get(mid, "")
        out += [f'msgctxt "{ctx}"', f'msgid "{mid}"', f'msgstr "{mstr}"', ""]
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(out))


def main():
    self_test()
    ents = entries()
    if "--list" in sys.argv:
        for ctx, mid in ents:
            print(f"{ctx}|{mid}")
        return 0
    ok = True
    for po in sorted(glob.glob(os.path.join(I18N, "*", "LC_MESSAGES", "openpedal-app.po"))):
        lang = po.split(os.sep)[-3]
        by_key, by_id = catalog(po)
        if "--update" in sys.argv:
            write(po, lang, ents, by_key, by_id)
            by_key, by_id = catalog(po)
        missing = [e for e in ents if not by_key.get(e)]
        unused = [k for k in by_key if k not in ents]
        print(f"{lang}: {len(ents) - len(missing)}/{len(ents)} translated, {len(unused)} unused")
        for ctx, mid in missing:
            print(f"  missing: [{ctx}] {mid}")
            ok = False
        for ctx, mid in unused:
            print(f"  unused:  [{ctx}] {mid}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
