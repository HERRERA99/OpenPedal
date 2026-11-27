# ADR-0008: Consent-based installation of third-party drivers

- **Status:** Accepted
- **Date:** 2026-11-27

## Context
The virtual path needs vJoy and HidHide. Both require admin rights and install
kernel-level components. Installing them silently would be a security and
trust problem.

## Decision
- OpenPedal **never** installs anything without an explicit click on a screen
  that says what will be installed, where it comes from, and why.
- Only the **official signed installers** are used, pinned to known versions
  and **verified by SHA-256** before they run. Whether they are downloaded on
  demand or bundled depends on their licenses (open question Q4).
- Installation runs in a separate elevated helper process (UAC), so the main
  app itself never runs as admin.
- OpenPedal's own uninstaller offers to remove those dependencies, but does
  not remove them by default, because other tools may use them.

## Consequences
- Users get a trustworthy setup flow, and antivirus warnings are less likely.
- We must track upstream releases and update the pinned hashes.
