# Open Questions

Track unresolved items here. When an item is resolved, move the answer into
the relevant doc or ADR and strike it through.

| # | Question | Impact | How to resolve |
| --- | --- | --- | --- |
| Q1 | How is the T3PM connected for testing: T.RJ12 USB adapter, through a wheel base, or both? | Decides whether a custom "via wheel base" driver is needed in v1 | **Answered (M0):** through the T.RJ12 USB adapter it enumerates as "T-Pedals" `044F:B678`. The wheel-base mode (pedals inside the wheel's HID device) is not supported in v1; it would need its own capture |
| Q2 | Does the T3PM (or the T.RJ12 adapter) accept feature reports for calibration or settings stored on the device? | Decides whether `OnDeviceBackend` ships in v1 | **Answered for v1 (M0, ADR-0013):** the only feature report returns 8 constant bytes; nothing to read back or restore, so no on-device path. A USB capture of Thrustmaster's own tools could reopen it later |
| Q3 | What are the native resolution and polling rate of each axis? | Smoothing latency estimates | **Answered (M0):** 10 bits (0–1023), reports every 20 ms while moving |
| Q4 | Can we redistribute vJoy (BrunnerInnovation fork) and HidHide installers, or must we download them from upstream? | Installer design (ADR-0008) | Check both licenses. Default plan: download pinned versions from the official release pages and verify SHA-256 |
| Q5 | Does OpenPedal coexist with Thrustmaster's official drivers and control panel? | Setup instructions, conflict detection | Manual test in M3 |
| Q6 | Which games will be used for acceptance testing? | v1 success criteria | Maintainer answer |
| Q8 | Are the `HidHideCLI.exe` flags used by `openpedal-windows::hidhide` (`--cloak-on/off/state`, `--dev-hide/unhide/list`, `--app-reg/list`, `--inv-state`) and their output format correct? If `--inv-state` is not recognized, OpenPedal assumes a normal (non-inverted) application list and logs a warning. | Virtual mode on real systems | Run them against an installed HidHide; adjust `Command::args`/`parse_list` |
| Q9 | Does the user's vJoy device 1 need specific axes enabled (Y, Z, Rz)? | First-run UX | Test with vJoyConf; document or automate |
| Q7 | Will we obtain a code-signing certificate for 1.0? | SmartScreen warnings **and Smart App Control, which outright blocks unsigned exes**. Seen on the maintainer's machine: os error 4551 | **Required for 1.0.** Study and recommendation: [release/code-signing.md](release/code-signing.md) (SignPath Foundation first, Azure Artifact Signing as fallback) |
