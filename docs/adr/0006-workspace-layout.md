# ADR-0006: Layered Cargo workspace with a pure core

- **Status:** Accepted
- **Date:** 2026-11-27

## Context
The code must be reusable for other pedals and easy to test without hardware.

## Decision
The project is a Cargo workspace with the crates listed in
`architecture.md §2`, following a strict inward dependency rule:
`core ← devices ← {hid, output, storage, windows} ← engine ← {app, cli}`.
`openpedal-core` performs no I/O and has no OS dependencies.

Device support is **data-driven first**: a TOML definition plus a generic HID
driver. Rust drivers are only for quirks.

## Consequences
- The core and device decoding can be tested with recorded fixtures in CI,
  with no hardware.
- Slightly more boilerplate (several crates) in exchange for clear boundaries.
- `openpedal-cli` gives contributors a way to add devices without touching the
  UI.
