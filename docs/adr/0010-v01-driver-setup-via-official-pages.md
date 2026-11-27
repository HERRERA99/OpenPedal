# ADR-0010: v0.1 links to the official driver pages instead of installing

- **Status:** Accepted (amends ADR-0008 for v0.1)
- **Date:** 2026-11-27

## Context
ADR-0008 plans consent-based installation of vJoy and HidHide, using pinned
official installers verified by SHA-256. We do not yet know whether we may
redistribute those installers (Q4), and the exact versions and hashes have not
been chosen.

## Decision
For v0.1, the Setup page:
- detects both drivers (registry uninstall entries plus the location of
  `HidHideCLI.exe`) and shows their status;
- opens the **official release pages** in the browser when the user clicks
  "Download…". Only fixed `https://github.com/...` URLs are opened, and they
  are validated before use;
- never downloads or executes anything itself.

## Consequences
- No elevated helper process and no hash maintenance yet.
- One extra manual step for users.
- ADR-0008 remains the target for 1.0, once Q4 is answered.
