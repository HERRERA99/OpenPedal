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
- Floats are rounded to 4 decimals on save, to keep the files tidy.
