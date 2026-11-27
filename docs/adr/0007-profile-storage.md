# ADR-0007: Profiles as versioned TOML files

- **Status:** Accepted
- **Date:** 2026-11-27

## Context
Users need to save, share, back up and sometimes hand-edit configurations.
The data is small and hierarchical.

## Decision
- Profiles and settings are **TOML** files, (de)serialized with `serde`, under
  `%APPDATA%\OpenPedal` (portable mode supported).
- Every file has `schema_version`, with explicit migrations and backups.
- Writes are atomic: write to a temp file, fsync, then rename.

## Alternatives considered
- **JSON:** universal, but less pleasant to hand-edit and has no comments.
- **SQLite:** overkill, and not diff- or share-friendly.

## Consequences
- Profiles are easy to share as single files and readable in git diffs.
- Floats are **not** rounded: `toml` writes the shortest representation that
  round-trips the `f32` exactly. Rounding could turn a valid value into an
  invalid one (for example, a small EMA alpha becoming 0). Every save is
  re-parsed and re-validated before the file is replaced.
