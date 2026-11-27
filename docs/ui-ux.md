# UI / UX Design

## Design language

- **Dark theme by default**, with a light theme and an option to follow the
  system setting. One accent color (default electric teal) plus semantic
  colors: throttle = green, brake = red, clutch = blue. These are used
  consistently in every chart.
- Large, readable live bars and numeric readouts, visible from a sitting race
  position.
- Rounded cards, generous spacing, subtle animations at 60 fps, kept under
  150 ms.
- Fully usable with the keyboard. Every control has an accessible label.
- All copy goes through `@tr()` and is available in English and Spanish from
  v1.

## Information architecture

```
┌ Sidebar ──────────┐┌ Main area ──────────────────────────────────────┐
│ ● Devices         ││                                                 │
│   T3PM  (running) ││   Device Hub  /  Pedal Editor  /  Setup / ...   │
│ ● Profiles        ││                                                 │
│ ● Setup & drivers ││                                                 │
│ ● Settings        ││                                                 │
└───────────────────┘└─────────────────────────────────────────────────┘
```

### 1. Device Hub (home)
- One card per detected pedal set: image or icon, name, connection mode,
  backend status ("Virtual output active", "Monitor only"), active profile
  selector, and three **live mini-bars**.
- Empty state: "Plug in your pedals". The app animates when a device arrives.
- Unsupported HID game controllers are listed in a collapsible "Other devices"
  section, with a link to the contribution guide.

### 2. Pedal Editor (per device)
- At the top, a **live input/output panel**: for each pedal, a raw bar and a
  processed bar side by side with percentages.
- **Tabs per pedal** (Throttle / Brake / Clutch), each containing:
  - **Curve editor.** Draggable points on a square chart, and a **live dot**
    moving along the curve at the current pedal position. Preset chips
    (Linear, Progressive, Aggressive, S-curve, Brake soft-start) and a gamma
    slider for quick tuning.
  - **Dead zones.** Two handles drawn directly on the travel bar
    (lower/upper), with shaded regions.
  - **Output range** and **Invert** toggle.
  - **Smoothing** slider showing the estimated added latency.
- **Undo/redo**, a "Revert to saved" button, and a visible "Unsaved changes"
  state. Changes are previewed live but only **saved** explicitly, or through
  an autosave option.
- **Compare mode:** shows the curve of another profile as a ghost line.

### 3. Calibration wizard
A modal, step-by-step flow:
1. "Release all pedals". The wizard captures the resting values.
2. Then one pedal at a time: "Press the **brake** fully, 3 times". A progress
   ring and a live bar are shown, and the step is confirmed automatically once
   the travel is stable.
3. Summary showing the detected ranges, with options to save to the profile or
   as the device default.

### 4. Profiles
- A list of profiles per device, with search, duplicate, rename, delete (with
  confirmation and undo), and import/export.
- One profile can be marked as **default for a device**.

### 5. Setup & drivers
- A checklist of required components (vJoy, HidHide), each showing ✔
  installed / ✖ missing / ⚠ outdated. Each item has a "why do I need this?"
  explanation, an **Install…** button and an **Official page** button.
  Install asks for consent, downloads the pinned official installer, checks
  its size, SHA-256 and digital signature, and opens its wizard elevated,
  showing progress on the page (ADR-0014).
- Pedal hiding status, plus an emergency **"Unhide all pedals"** button.

### 6. Settings
Language, theme (dark, light, or follow Windows), accent color, start with
Windows, start minimized to the tray, update check (opt-in), log level, and
"Save diagnostics" (writes a report file).

## First-run flow

Implemented as a five-step modal wizard (`crates/openpedal-app/src/wizard.rs`
for the step logic). It opens on the first launch
(`settings.first_run_done`) and again from *Settings → Run the setup wizard*:

```mermaid
flowchart LR
    W[1 Welcome] --> P[2 Pedals: wait for a supported set, live bars]
    P --> D[3 Drivers: vJoy + HidHide, one-click install]
    D --> C[4 Calibrate: opens the calibration dialog]
    C --> O[5 Output: virtual on if the drivers are ready]
    O --> E[Editor / Device Hub]
```

- *Next* waits on the pedals step until a supported set is connected, and
  is disabled while an install or calibration runs.
- The drivers step reuses the in-app installer (ADR-0014), with progress.
- *Finish* with "Use the virtual output" activates it for the selected pedal
  set and saves that preference.
- *Skip setup* is always available. The user then keeps working in
  **Monitor only** mode, and the wizard does not open again at start-up.

## Tray

Implemented in `crates/openpedal-app/src/tray.rs`. Closing the window hides
the app to the tray while a virtual backend is active, so games keep
receiving the tuned pedals. Otherwise closing quits. "Start minimized" starts
hidden in the tray. A left click or double click on the icon opens the
window. The menu offers *Open OpenPedal*, a *Profile* submenu (profiles of
the selected pedal set), *Pause virtual output* and *Quit*. Pausing un-hides
the pedals so games see them directly, without changing the saved backend
preference; choosing a backend in the editor ends the pause. The first time
closing keeps the app in the tray, a dialog explains why.

## Assets to produce

- **Done:** app logo (`assets/logo.svg`) and icon (`assets/icons/`, ICO with
  sizes 16 to 256 px). The motif is a white response curve with the
  live-position marker on a teal rounded square. `tools/make_icons.py`
  renders every size from one geometry definition, and CI checks that the
  files are up to date.
- **To do:** pedal glyphs for throttle/brake/clutch and an empty-state
  illustration.

All artwork is original. No Thrustmaster trademarks or product photos are
used.
