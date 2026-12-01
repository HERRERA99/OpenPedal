# OpenPedal user guide

*[Versión en español](user-guide.es.md)*

OpenPedal lets you calibrate your sim-racing pedals, shape their response
(dead zones, curves, smoothing) and save profiles. Through a virtual joystick
it makes games see the tuned pedals.

**Pedals:** the **Thrustmaster T3PM** is supported and verified. Any other
USB pedal set can be used through the **pedal setup** (below): OpenPedal
recognises 23 popular models by name (Fanatec, Heusinkveld, Asetek, Cammus,
Simsonn, Leo Bodnar controllers and more), and DIY or unknown pedals work too.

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

## Other pedals: the pedal setup

If your pedals are not the T3PM, they appear on the **Devices** page under
**Other controllers**, by name when OpenPedal knows the model.

1. Click **Set up as pedals…**.
2. Keep every pedal at rest, click **Start**, then press the pedal it asks
   for (throttle, brake, clutch) all the way down and release it. A bar
   shows the movement and the detected axis. Use **Skip** for a pedal you do
   not have, or **Try again** if the wrong one moved.
3. Check the summary and click **Save**. The pedals appear as a normal
   device right away. Then **calibrate** them in the pedal editor.

The result is saved as a device definition in your OpenPedal data folder
(`devices\custom-<vid>-<pid>.toml`). It is marked *unverified*. Run the
setup again from the device's card (**Set up again**) to replace it. To make
your pedals officially supported, press **Share with OpenPedal…** on the
card: it copies the definition and opens a pre-filled "New pedal" issue on
GitHub, where you paste it and submit (see also
[CONTRIBUTING.md](../CONTRIBUTING.md)). Nothing is ever written to the
pedals.

Pedals that plug into a wheel base (not into the PC) are part of the wheel's
USB device, and are not supported yet.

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

### Smoothing filters and sensor check

**Smoothing** offers four filters: *Off*, *EMA* (steady smoothing), *1€*
(One Euro: smooth when the pedal is still, almost no delay when you press
fast; usually the best choice) and *Median* (removes the sudden spikes of a
worn sensor). The label shows the delay each one adds.

When you **calibrate**, OpenPedal also checks each sensor for jitter and
spikes, and suggests a dead zone and a filter; **Apply recommended
settings** puts them in the profile.

**Presets by pedal type**: *Brake: load cell* (near linear, for brakes that
measure force), *Brake: potentiometer* (progressive, for brakes that measure
travel) and *Clutch: bite point* (finer control around the middle).

## Profiles

Create, rename, duplicate, delete, import and export (`.toml`) on the
**Profiles** page. One profile per pedal set is the default. The tray icon
menu also switches profiles.

To share a profile in a chat or forum, select it and press **Copy code**;
whoever receives it copies the code and presses **Paste code**. Calibration
is not included. Ready-made profiles from the community are on the website:
<https://herrera99.github.io/OpenPedal/#gallery> ([details](profile-sharing.md)).

## Games: profiles that switch on their own

On the **Games** page, add the games you play: start a game and pick it
from the running programs, or browse for its `.exe`. Then choose the
profile each game should use. While the game runs, OpenPedal switches to
that profile; when it closes, your previous profile comes back.

- If several listed games run, the first one in the list wins.
- A profile you pick by hand during the game is kept.
- Unsaved changes in the pedal editor are never discarded: save or revert
  them and the game's profile is applied.
- **Switch automatically** turns the feature off without deleting the list.

Some games run through a launcher: add the program that runs while you
drive (Assetto Corsa Competizione is `AC2-Win64-Shipping.exe`). Details:
[game-profiles.md](game-profiles.md).

## Extra axes: combined pedals and rudder

For games that need them, **Setup & drivers → Extra axes** adds two
optional axes to the virtual device of the selected pedal set:

- **Combined throttle and brake** (vJoy X), for older games: centre at
  rest, the throttle moves it up and the brake down.
- **Rudder** (vJoy Rx), for flight simulators: the clutch steers left and
  the throttle right.

The normal pedal axes keep working. Details:
[combined-axes.md](combined-axes.md).

## Practice: brake control

The **Practice** page draws the last 6 seconds of throttle and brake, and
runs a drill: pick a brake target (for example 70 %) and a tolerance, then
press the brake and release, again and again. Each press shows its peak,
how far it was from the target and how long it took to get there; the
session totals show how many presses were on target and how consistent you
are (the spread of your peaks). Details: [practice.md](practice.md).

## Keyboard shortcuts in games

Turn on **Settings → Keyboard shortcuts that work in games** to control
OpenPedal without leaving the game:

| Shortcut | Action |
| --- | --- |
| Ctrl+Alt+N | Next profile of the selected pedal set |
| Ctrl+Alt+B | Previous profile |
| Ctrl+Alt+P | Pause or resume the virtual output |

They are off by default because they work in every program. If another
program already uses one, OpenPedal says so and the others keep working.
A shortcut never throws away unsaved changes. To change them, edit the
`[hotkeys]` section of `settings.toml` (for example
`next_profile = "Ctrl+Shift+F9"`; Ctrl, Alt or Win is required) and turn the
option off and on again.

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
- **Reporting a problem:** Settings → *Save diagnostics* saves a ZIP with a
  report, your settings, the recent logs and any pedal definitions you
  created. Look through it, then open an issue and attach it. OpenPedal
  never sends it anywhere by itself.
