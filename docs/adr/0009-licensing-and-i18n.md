# ADR-0009: MIT/Apache-2.0 license, English codebase, ES/EN UI

- **Status:** Accepted
- **Date:** 2026-11-27

## Context
We want community contributions, especially new device definitions, and the
maintainer is a Spanish speaker.

## Decision
- The project is dual-licensed **MIT OR Apache-2.0**, the Rust ecosystem
  convention.
- Code, comments, docs and commit messages are in **English**.
- The UI is localized from day one with gettext catalogs. v1 ships **English
  and Spanish**.
- No vendor trademarks in logos or icons. Product names are used only to
  identify compatibility.

## Consequences
- Every user-facing string goes through `@tr()` / `tr!()`. CI checks that the
  catalogs are complete.
- Third-party licenses are audited with `cargo deny`, and an attributions
  screen lists them.
- The `LICENSE-MIT` and `LICENSE-APACHE` files are added when the workspace is
  scaffolded (M1).
