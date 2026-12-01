# Privacy policy

OpenPedal will not transfer any information to other networked systems
unless specifically requested by the user or the person installing or
operating it.

It has no telemetry, analytics, crash reporting or accounts. Everything it
stores stays on your computer: profiles, calibrations, settings and logs,
in `%APPDATA%\OpenPedal` and `%LOCALAPPDATA%\OpenPedal` (or next to the
program in portable mode).

## Network access, and when it happens

| What | When | Where it connects | What is sent |
| --- | --- | --- | --- |
| Update check | Only if you turn on **Check for updates** (off by default), at most once a day, or when you press **Check now** | `github.com` / `api.github.com` (the OpenPedal releases) | A normal HTTPS request: your IP address and the program's user agent, as with any download. No identifiers or data about you or your pedals |
| Update download | Only when you press **Install** on an available update | GitHub release files | Same as above |
| Driver installation | Only when you press **Install** for vJoy or HidHide | The official GitHub release of that driver | Same as above |
| Links | When you click a link (release page, repository, licenses) | Your web browser opens it | Whatever your browser sends |

The diagnostics report (**Settings → Save diagnostics**) is written to a
file you choose. OpenPedal never sends it anywhere; you decide whether to
attach it to a bug report.

## Local information it reads

- **Your controllers** (USB HID devices), to read the pedals.
- **The names of the running programs**, only while the Games list is not
  empty, to switch profiles per game. The names are compared locally and
  never stored or sent; only the games you add are saved in the settings.

## Changes to your system, always with your consent

- **vJoy and HidHide** are installed only when you ask, with their own
  installers and licence screens. They have their own uninstallers.
- **Hiding the physical pedals** (HidHide) happens only while the virtual
  output is on, and is undone when it is turned off or OpenPedal closes,
  also after a crash (see ADR-0011). **Unhide all pedals** undoes it by hand.
- **Start with Windows** adds a value under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` only while the option
  is on. Uninstalling removes it.
- Uninstall OpenPedal from **Settings → Apps** (or delete the portable
  folder). Your profiles stay in `%APPDATA%\OpenPedal` until you delete them.

## Third-party components

vJoy and HidHide are separate programs from their own publishers, covered by
their own terms. The libraries built into OpenPedal are listed in
[assets/THIRD-PARTY-NOTICES.txt](assets/THIRD-PARTY-NOTICES.txt). None of
them sends data on its own.

Questions: open an issue at <https://github.com/HERRERA99/OpenPedal/issues>.
