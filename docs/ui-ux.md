# UI / UX Design

## Design language (v0.3.0)

![Pedal editor](images/02-editor.png)

- **Racing red is the brand colour.** It marks the primary action on each
  screen, the active navigation item, selections, focus rings and progress.
  Pedals keep their own colours everywhere: throttle green `#22C55E`, brake
  red `#FF3B3B`, clutch blue `#3B82F6`.
- **Dark theme by default**, with a light theme and *follow Windows*. Each
  colour is a token with a dark and a light value, so both themes stay
  consistent.
- **Premium, quiet surfaces:** a near-black background, layered card
  surfaces with thin borders, 6/10/14 px radii, a 4 px spacing scale, Segoe
  UI Variable, and short 120 to 180 ms transitions.
- **Large, stable live readouts.** Every pedal meter has a fixed width, so
  the bars never shift while a pedal is pressed (a 0.2.x bug). A headless
  test checks the meters' size and position for any mix of values
  (`crates/openpedal-app/src/ui_tests.rs`).
- **Usable with the keyboard.** Tab reaches every control and focus is
  visible. Sliders, toggles, the segmented control and drop-downs respond to
  the arrow keys, Home/End, Enter/Space and Escape. Every interactive target
  is at least 32 px high, and every control has an accessible label.
  Sliders and drop-downs expose the increment, decrement, set-value and
  expand actions to assistive technology.
- **Dialogs are modal for the keyboard too.** When the wizard or the
  calibration dialog opens it takes focus, and the window behind it is
  hidden, so Tab cycles inside the dialog. Long content scrolls while the
  footer buttons stay in view.
- **Own controls instead of std-widgets.** The Fluent widgets take the
  Windows accent colour, so OpenPedal draws its own Button, Toggle, Slider,
  SegmentedControl, Chip, TextField and Select in the brand palette.
  `ScrollView` and `AboutSlint` still come from std-widgets.
- Icons are original 24 px line SVGs with a 1.75 px stroke, tinted at
  runtime (`assets/ui-icons/`). There is one illustration for the empty
  state (`assets/ui-illustrations/`).
- All copy goes through `@tr()` and is available in English and Spanish.

## UI architecture (scalable by design)

```
crates/openpedal-app/ui/
├─ tokens/      theme.slint (colours, spacing, type, motion), icons.slint
├─ components/  basics · controls · feedback · layout · pedals
├─ pages/       hub · editor · profiles · setup · settings · dialogs
├─ state.slint  one global per feature (HubState, EditorState, …)
└─ app.slint    shell: NavRail + pages + modals + toast
```

- Pages read and write their **feature global** directly. `AppWindow`
  keeps the historical property names as two-way aliases, so the Rust
  controller keeps calling `ui.set_*()`. Callbacks are registered on the
  exported globals: `ui.global::<EditorState>().on_save(...)`.
- **Adding a feature:** add a global in `state.slint`, a page in `pages/`,
  a `NavEntry` in the rail's model (icon and label) and one
  `if ShellState.page == …` line in `app.slint`. No existing page changes.
- Meters, pedal tabs and calibration rows are generated from the axis
  models, so pedal sets with any number of axes work.
- Translations: the msgctxt is the enclosing component.
  `tools/check_translations.py` scans `ui/` recursively, and when a string
  moves to another component, `--update` carries its translation over by
  msgid.

## Information architecture

```
┌ Navigation rail ──┐┌ Page ──────────────────────────────────────────┐
│ ▣ OpenPedal v…    ││ Title                      [primary actions]   │
│ ▌Devices          ││ subtitle                                       │
│  Pedal editor     ││ ┌ Panel ─────────┐ ┌ Panel ─────────────────┐  │
│  Profiles         ││ │ icon · title    │ │ …                      │  │
│  Setup & drivers  ││ └─────────────────┘ └────────────────────────┘  │
│  Settings         ││ (editor) sticky bar: status · Undo Redo Save   │
│ [Simulation mode] ││                                                │
└───────────────────┘└────────────────────────────────────────────────┘
```

### 1. Device Hub (home)
- One card per detected pedal set: image or icon, name, connection mode,
  backend status ("Virtual output active", "Monitor only"), active profile
  selector, and three **live mini-bars**.
- Empty state: "Plug in your pedals". The app animates when a device arrives.
- Devices without a definition (game controllers, and catalogue pedal sets)
  are listed under **Other controllers**, named from the catalogue when
  known, each with **Set up as pedals…**. Cards of devices set up that way
  add **Set up again**.
- **Pedal setup dialog** (`PedalSetupDialog`, `PedalSetupState`): an intro,
  then one step per pedal (throttle green, brake red, clutch blue). Each step
  has a live bar, "waiting" / "axis X is moving, release it" / "detected on
  axis X", and the actions Back, Try again, Skip (or "No clutch") and Next.
  Next stays disabled until the pedal has been pressed and released. A
  summary step lists the learned axes and has Save. If the device stops
  answering, only Cancel remains. See device-support.md.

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
Four panels: **General** (language, theme: dark, light or follow Windows,
start with Windows, start minimized to the tray), **Assistance** (run the
setup wizard, save diagnostics), **Updates** (opt-in daily check, *Check
now*, install) and **About** (version, licences, Slint attribution).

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

## Assets

- **App logo and icon** (`assets/logo.svg`, `assets/icons/`, ICO with sizes
  16 to 256 px): a white response curve with the live-position marker on a
  racing-red rounded square. `tools/make_icons.py` renders every size from
  one geometry definition, and CI checks that the files are up to date.
- **UI icons** (`assets/ui-icons/*.svg`, 30 icons): 24 px grid, 1.75 px
  round stroke, `currentColor`, tinted by `Icon { tint: … }`. They are
  listed once in `ui/tokens/icons.slint`.
- **Empty-state illustration** (`assets/ui-illustrations/no-pedals.svg`).

The v0.3.0 icons, illustration and logo were drawn with OpenAI Codex as
original SVG artwork, then reviewed. All artwork is original. No
Thrustmaster trademarks or product photos are used.
