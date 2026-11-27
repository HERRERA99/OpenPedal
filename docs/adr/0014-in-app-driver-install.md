# ADR-0014: In-app driver install (download, verify, official wizard)

- **Status:** Accepted. Supersedes ADR-0010 and implements ADR-0008.
- **Date:** 2026-11-27

## Context
ADR-0010 kept v0.1 simple: the Setup page only opened the official download
pages. Users asked for one button that gets vJoy and HidHide installed.
ADR-0008 sets the rules: an explicit consent screen, only the official signed
installers, pinned and verified, and the main app never elevated.

## Decision
"Install…" on the Setup page:
1. Shows a consent dialog: what (name, version, size), where from (the
   official GitHub release), the expected signer, and that Windows will ask
   for administrator permission.
2. Downloads the pinned installer over HTTPS (`ureq`, rustls) into
   `%LOCALAPPDATA%\OpenPedal\downloads`. The size is capped at the pinned
   size.
3. Verifies the **exact size**, the **SHA-256** and the **Authenticode
   signature** (status `Valid`, signer CN pinned: "Nefarius Software
   Solutions e.U." for HidHide, "Brunner Elektronik AG" for vJoy). If any
   check fails, the file is deleted and nothing runs.
4. Runs the **official wizard** elevated (`Start-Process -Verb RunAs`). The
   user reads and accepts the driver license in the wizard. OpenPedal does
   not pass silent-install flags.
5. Maps the exit code (0 = done, 3010 = restart needed, 1602/UAC refused =
   cancelled), deletes the download, and re-detects the drivers.

Pinned packages (`openpedal_windows::installer`): HidHide 1.5.230 and vJoy
2.2.2.0 (Win10/11), verified on 2026-11-27. The "Official page" buttons stay
for users who prefer to install by hand.

## Alternatives considered
- **Silent install** (`/quiet` and similar): faster, but OpenPedal would
  accept third-party licenses on the user's behalf, and failures would be
  opaque. Rejected.
- **Always the latest release** through the GitHub API: no maintenance, but a
  new upstream file could not be verified against a pinned hash. It would
  rest on the signature alone. Rejected for now. Updating the pins is a
  one-line change per package with a test (`real_download_and_signature…`,
  ignored by default).
- **Bundling the installers** in the MSI: works offline, but makes the MSI
  bigger and ties our releases to theirs. Their licenses also need checking
  (Q4).

## Consequences
- One-click setup, and the trust model matches ADR-0008.
- Upstream releases must be tracked: when a pinned file changes, the
  verification fails safely and the user can still use "Official page".
- PowerShell is used for the signature check and the elevation. The file
  path is passed through an environment variable, never spliced into the
  script.
