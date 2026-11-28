# OpenPedal user guide

*[Versión en español](user-guide.es.md)*

OpenPedal lets you calibrate your sim-racing pedals, shape their response
(dead zones, curves, smoothing) and save profiles. Through a virtual joystick
it makes games see the tuned pedals. First supported set: **Thrustmaster
T3PM**.

## Install

1. Download `OpenPedal-X.Y.Z-x64.msi` from the
   [latest release](https://github.com/HERRERA99/OpenPedal/releases/latest)
   and run it. It installs for your user only (no administrator rights), in
   `%LOCALAPPDATA%\Programs\OpenPedal`, and adds a Start-menu entry.
   - **Portable:** unzip `OpenPedal-X.Y.Z-x64-portable.zip` anywhere. Settings
     and profiles stay in that folder.
2. **Windows warnings:** until releases are code-signed, SmartScreen may show
   "Windows protected your PC" (choose *More info → Run anyway*). **Smart App
   Control** may block the app outright. You can check the file against
   `SHA256SUMS` in the release.

## First start: the setup wizard

The wizard walks you through:
1. **Pedals:** plug them in (the T3PM through its T.RJ12 USB adapter). The
   bars move when you press.
2. **Drivers:** games need **vJoy** (a virtual joystick) and **HidHide** (it
   hides the physical pedals so games do not read them twice). *Install…*
   downloads the official installer, checks its digital signature and opens
   its wizard. Windows asks for administrator permission. HidHide may ask
   you to restart.
3. **Calibration:** press each pedal fully and slowly, three times.
4. **Output:** turn on the virtual output. You can also turn on automatic
   update checks.

You can skip it and run it again later from **Settings → Run the setup
wizard**.

## In your game

Bind the axes of **"vJoy Device"**, not those of the pedals: throttle =
**Z**, brake = **Rz**, clutch = **Y**. While the virtual output is on, the
physical pedals are hidden from games.

## Tuning (Pedal editor)

- Click a pedal column to edit that pedal.
- **Curve:** presets (Linear, Progressive, Aggressive, S-curve, Brake soft
  start), gamma, or your own points: drag to move, double-click to add,
  right-click to remove.
- **Dead zones** at rest and at full press, **output range**, **smoothing**
  (with its added latency) and **invert**.
- **Undo/Redo**, **Revert**, and **Save** (changes apply live but are saved
  only when you press Save).
- **Calibrate…** saves to the device (shared by all profiles) or to the
  current profile only.

## Profiles

Create, rename, duplicate, delete, import and export (`.toml`) on the
**Profiles** page. One profile per pedal set is the default. The tray icon
menu also switches profiles.

## Tray

With the virtual output on, closing the window keeps OpenPedal in the
notification area (look under **^**), so games keep working. The tray menu
offers *Open*, *Profile*, *Pause virtual output* (the pedals become visible
to games again) and *Quit*.

## Updates

**Settings → Updates**: automatic checks (once a day, opt-in) or *Check now*.
When a new version is out, a banner offers *Update*: the app downloads it,
checks it, installs it and restarts. *Skip this version* hides the notice.

## Troubleshooting

- **A pedal disappeared from games:** open OpenPedal → **Setup & drivers →
  Unhide all pedals**. OpenPedal also restores hidden pedals at start-up
  after a crash.
- **"vJoy Device" does not move in the game:** check that the virtual output
  is on (Pedal editor, top right) and that you bound the vJoy axes.
- **Pedals not detected:** reconnect the USB cable. Other controllers
  appear under "Other game controllers (not supported yet)": see
  [CONTRIBUTING.md](../CONTRIBUTING.md) to add yours.
- **An update did not install:** see
  `%LOCALAPPDATA%\OpenPedal\logs\update-helper.log` and `update-msi.log`, or
  download the MSI from the releases page.
- **Reporting a problem:** Settings → *Save diagnostics*, then open an issue
  and attach that file.
