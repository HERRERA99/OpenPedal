# Security policy

OpenPedal installs third-party drivers (vJoy, HidHide), hides devices
system-wide and updates itself, so security reports matter a lot.

## Supported versions

Only the latest release receives fixes. The app can update itself
(Settings → Updates).

## Reporting a vulnerability

Please **do not open a public issue**. Report privately through GitHub:
**Security → Report a vulnerability** on
<https://github.com/HERRERA99/OpenPedal/security/advisories/new>.

Include what you found, how to reproduce it, and its impact. You will get an
answer within 7 days. Please allow time for a fix before disclosing.

## What is in scope

- The update mechanism: manifest signature, download verification, the
  install helper (ADR-0015).
- Driver installation: pinned hashes, signer checks, elevation (ADR-0014).
- Device hiding and recovery: anything that can leave a user's devices hidden
  or let another app hide them (ADR-0011).
- Parsing of untrusted files: profiles, device definitions, recordings and
  HID descriptors.

## Design notes for reviewers

- The app itself never runs elevated. Only the official vJoy/HidHide
  installers run elevated, after a consent dialog and verification.
- Update manifests are signed with Ed25519. The public key is in
  `assets/update-public-key.txt`.
- Paths and values are passed to PowerShell through environment variables,
  never spliced into the script text.
