# ADR-0001: Rust as the implementation language

- **Status:** Accepted
- **Date:** 2026-11-27

## Context
The app runs a real-time input path (HID read → process → virtual output) that
must add under 1 ms of latency. It runs for hours in the background next to
demanding games, and it talks to low-level Windows APIs.

## Decision
The whole application is written in Rust (stable toolchain, edition 2024),
organized as a Cargo workspace.

## Alternatives considered
- **C#/.NET (WPF/WinUI):** strong Windows UI story, but GC pauses on the hot
  path and a heavier runtime.
- **C++/Qt:** fast and mature, but memory-safety risk and a slower developer
  loop.

## Consequences
- Predictable latency with no GC, memory safety, and a single native binary.
- Windows APIs are accessed through the `windows` crate. HID goes through
  `hidapi`.
- Some Windows-specific integration (vJoy SDK, HidHide control) needs FFI
  wrappers, which we keep small and isolated.
