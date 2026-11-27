# ADR-0003: Windows-only for v1

- **Status:** Accepted
- **Date:** 2026-11-27

## Context
Almost all sim-racing happens on Windows, and the maintainer can only test
there.

## Decision
v1 targets **Windows 10/11 x64 only**. We do not build a cross-platform OS
abstraction layer up front. Windows-specific code is nevertheless confined to
`openpedal-windows`, `openpedal-hid` and the vJoy backend. That is plain good
modularity, not a portability commitment.

## Consequences
- Less code and testing surface for v1.
- A future Linux port would mostly mean new implementations of those three
  crates. `core`, `devices`, `storage`, `engine` and `app` should need little
  change.
