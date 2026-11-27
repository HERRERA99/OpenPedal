# ADR-0002: Slint as the UI framework

- **Status:** Accepted
- **Date:** 2026-11-27

## Context
We want a modern, intuitive UI with smooth, high-frequency live visuals: input
bars, an animated curve editor. It should ship as a small native binary with
no web runtime.

## Decision
The UI is built with **Slint**: declarative `.slint` markup compiled into the
Rust binary.

## Alternatives considered
- **Tauri + web front-end:** the most flexible styling, but two tech stacks, a
  WebView dependency, and IPC overhead for live telemetry.
- **egui:** very fast to iterate, but its immediate-mode look is closer to a
  dev tool than a consumer app.
- **Iced:** clean Elm architecture, but a less mature widget ecosystem.

## Consequences
- Custom widgets are needed: the curve editor and dead-zone handles. Slint's
  `Path` and `TouchArea` primitives are enough for them.
- i18n through `@tr()` with gettext.
- Licensing: Slint offers GPLv3, a Royalty-Free license (free for desktop
  apps, with attribution), and commercial licenses. Because OpenPedal is
  MIT/Apache-2.0, we plan to use the **Royalty-Free license** and show the
  attribution in the About screen. *Re-verify the current terms at scaffolding
  time.*
