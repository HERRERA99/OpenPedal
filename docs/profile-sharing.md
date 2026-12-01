# Sharing profiles

Three ways to pass a profile on:

| Way | How | Best for |
| --- | --- | --- |
| **File** | Profiles → **Export…** / **Import…** (`.toml`) | Keeping backups, attaching to an issue |
| **Share code** | Profiles → **Copy code**; the other person copies it and presses **Paste code** | Chats and forums: one line of text |
| **Community gallery** | <https://herrera99.github.io/OpenPedal/#gallery>: **Copy code** or **Download .toml** | Starting from a reviewed setup |

## Share codes

`OPENPEDAL1:` followed by the profile's TOML, compressed with raw DEFLATE
and encoded as base64url without padding. A typical profile gives about 400
characters. Implemented twice, kept compatible by tests:

- the app: `openpedal-storage::share` (`encode`, `decode`,
  `ProfileStore::share_code`, `ProfileStore::import_share_code`);
- the website: `site/js/share.js`, with the browser's `CompressionStream`.
  A code made by the JavaScript is a fixture that the Rust tests import
  (`crates/openpedal-storage/tests/fixtures/js-share-code.txt`).

Rules:

- **Calibrations are never shared.** They describe one physical unit; on
  other pedals they would be wrong. The importer keeps its own calibration.
- Importing a code goes through the same checks as importing a file:
  migration, the device must be known, the profile must be valid for that
  device, and a name that already exists gets ` (2)`.
- Decoding tolerates line breaks and spaces inside the code and text before
  `OPENPEDAL1:` (chat apps wrap long lines). Codes longer than 128 KB, or
  that expand beyond 64 KB, are rejected.

## Community gallery

Profiles live in `community/profiles/<device id>/<name>.toml` and are added
by pull request (`community/README.md`). `cargo test -p openpedal-storage
--test community_profiles` checks that each one loads in the app, sits in
the folder of its device, has `notes`, and has no calibration.
`tools/build_site.py` writes them to `gallery.json`, and `site/js/gallery.js`
shows them on the website. The Pages workflow also runs when `community/`
changes.
