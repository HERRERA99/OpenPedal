# ADR-0011: Hardware recovery state and single-instance ownership

- **Status:** Accepted
- **Date:** 2026-11-27
- **Origin:** Codex plan reviews R05, R06, R12, R13, R14, R22, R28.

## Context
Hiding a physical pedal with HidHide is a system-wide change. If OpenPedal
crashed while a pedal was hidden, the pedal would disappear from every game.
HidHide's cloaking flag is **global**: turning it on hides every blacklisted
device, not only ours. And two running copies of OpenPedal could fight over
the same pedal.

## Decision
1. **One hardware owner per machine.** The app holds the named mutex
   `Global\OpenPedal.HardwareOwner` from start-up until it exits. Windows
   releases it automatically if the app crashes. The name does not depend on
   the data folder, so installed and portable copies exclude each other.
   Simulation mode uses a separate mutex and never touches HidHide.
2. **A durable ledger** at `%LOCALAPPDATA%\OpenPedal\state\hidden-devices.toml`
   (the same location in portable mode). It records:
   - each device OpenPedal hides: `Pending` is written before hiding and
     becomes `Hidden` after. A `pre_existing` flag marks devices the user had
     already hidden; OpenPedal never un-hides those, and the flag is never
     re-observed for a device that already has an entry;
   - a cloaking record, present only if OpenPedal turned cloaking on.
   Each mutation is saved before the in-memory state changes; if the save
   fails, memory is restored.
3. **`VirtualOutputCoordinator`** (in `openpedal-engine`) is the only code
   allowed to hide devices or change cloaking. Activation runs in this order:
   allow-list, open vJoy, record, hide, cloak. Any failure rolls back.
   Cloaking is **refused** if turning it on would also hide devices that are
   not ours. At start-up, reconciliation releases everything left over.
4. **"Unhide all pedals"** un-hides every known pedal whatever the ledger
   says. This covers state recorded by another Windows user, whose ledger we
   cannot read.

## Consequences
- Crash safety is covered by unit tests at every failure point
  (`coordinator.rs`).
- Cross-user recovery relies on the manual "Unhide all" button. This is a
  documented limitation.
