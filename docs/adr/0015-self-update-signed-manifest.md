# ADR-0015: Self-update from GitHub Releases with a signed manifest

- **Status:** Accepted
- **Date:** 2026-11-27

## Context
OpenPedal is distributed from GitHub Releases
(`github.com/HERRERA99/OpenPedal`) and from the maintainer's website, which
links to those releases. The app must manage its own updates. An updater is
a powerful attack channel: whoever controls what it downloads controls the
user's machine. Releases are not code-signed yet (Q7).

## Decision
- **Source of truth:** every GitHub Release carries `latest.json` (version,
  date, notes URL, MSI URL, size, SHA-256, optional Authenticode signer) and
  `latest.json.sig`, an **Ed25519** signature of the exact manifest bytes.
  The app reads `releases/latest/download/latest.json`, i.e. the latest
  *stable* release. Pre-releases (`vX.Y.Z-…`) are never offered.
- **Trust anchor:** the public key is compiled into the app
  (`assets/update-public-key.txt`). The private key lives only on the
  maintainer's machine (`%USERPROFILE%\.openpedal\update-signing.key`) and in
  the `OPENPEDAL_UPDATE_KEY` repository secret, which CI uses to sign. A
  hacked website, a hacked mirror, or a GitHub account without that key
  cannot push an update. URLs inside the manifest must point to this
  repository's releases.
- **Download checks:** exact size and SHA-256 from the signed manifest, plus
  the Authenticode signer once releases are code-signed.
- **Install:** only the MSI-installed copy (`%LOCALAPPDATA%\Programs\OpenPedal`)
  updates itself. A detached helper waits for the app to exit, runs
  `msiexec /i … /passive` (per-user, no UAC, ADR-0012), starts the new
  version and deletes the MSI. The app quits through its normal shutdown,
  so virtual output is released and no pedal stays hidden. Portable and
  development copies open the release page instead.
- **Privacy:** checking is **opt-in** (Settings, or a switch in the first-run
  wizard), at most once a day. The request carries nothing but the HTTP
  request to GitHub. "Check now" works even when automatic checks are off.
- **Control:** "Skip this version" hides the notification until a newer one
  is out.

## Alternatives considered
- **Trusting HTTPS + GitHub only:** simpler, but a single compromised token
  could ship malware to every user. Rejected.
- **Manifest on the maintainer's website:** more control, but one more server
  to secure and keep online. The website can still read `latest.json` from
  GitHub to show the current version.
- **An updater framework (e.g. Velopack, Squirrel):** feature-rich, but it
  would replace the MSI/WiX setup from ADR-0012 and add a runtime. The
  needs here are small and already covered by the driver installer code.
- **Signing the MSI only** (no manifest signature): impossible until Q7 is
  resolved, and code signing alone does not protect the version metadata.

## Consequences
- Losing the private key means users cannot be updated automatically: they
  must download a release with a new key by hand. Keep a backup offline.
- Releases are cut by pushing a tag (`.github/workflows/release.yml`). See
  `docs/release/releasing.md`.
- Downgrades are never offered, and pre-releases need a manual download.
