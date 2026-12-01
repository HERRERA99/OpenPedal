# Manual UI checklist

Interactive checks that unit tests cannot cover. Run them before each release
on the release build:

```powershell
cargo build --release -p openpedal-app
.\target\release\openpedal-app.exe --simulate --data-dir C:\temp\openpedal-ui
```

`--data-dir` keeps the run away from your real profiles. Mark each item
✔ (works), ✖ (bug, link the fix) or — (not run, with the reason).

## Run log

### 2026-11-27 · v0.1.0+ · simulator · Windows 11 (second monitor, 1080p)

Driven with computer use. The real mouse was not used, so the ComboBox
note below still needs a human check.

| # | Check | Result |
| --- | --- | --- |
| 1 | Device Hub lists the simulated set with live bars | ✔ |
| 2 | "Open editor" opens the editor of that device | ✔ |
| 3 | Double-click on the curve adds a point | ✔ |
| 4 | Dragging a point reshapes the curve; it stays monotone | ✔ |
| 5 | Right-click removes a point | ✔ |
| 6 | Removing the last interior point returns to "Linear" and clears "Unsaved changes" | ✖ → fixed (`curve_edit::curve_from_points`) |
| 7 | Undo / Redo step through the edits | ✔ |
| 8 | Presets, dead zone, smoothing and invert update the live bars | ✔ |
| 9 | Save clears the `*` and shows "Profile saved" | ✔ |
| 10 | Clicking a pedal column switches the edited axis | ✔ |
| 11 | Calibration wizard: ranges grow, Finish → save to device default | ✔ (bars reach full at the *minimum* travel, by design) |
| 12 | Profiles: new, rename, duplicate, set default | ✔ |
| 13 | Delete asks for confirmation | ✖ → fixed: dialog was English-only and showed the file slug; now translated with the display name |
| 14 | Export writes a TOML file | ✔ (no feedback) → fixed: toast "Profile exported to …" |
| 15 | Import adds the profile | ✖ → fixed: same display name as the original and a "Profile saved" toast; now "Name (2)" and "Profile imported" |
| 16 | Language switch applies live | ✖ → fixed: texts built in Rust (smoothing "off", profile list) kept the old language |
| 17 | Theme dark / light | ✔ |
| 18 | Saved theme applies at start-up | ✖ → fixed: `theme-index` was set after `init`, so a saved light theme started dark |
| 19 | Theme "System" follows Windows | ✔ (new option) |
| 20 | Warning texts readable in the light theme | ✖ → fixed: darker amber in light mode |
| 21 | Settings button label matches its action | ✖ → fixed: "Copy diagnostics" (EN) vs "Generar diagnóstico" (ES); it writes a file, now "Save diagnostics" |
| 22 | Start minimized (`--minimized`) starts hidden in the tray | ✔ |
| 23 | Left click on the tray icon opens and focuses the window | ✔ (focus added after the first run) |
| 24 | Closing the window without virtual output quits the process | ✔ |
| 25 | Closing with virtual output active hides to the tray | — needs vJoy + HidHide |
| 26 | Tray menu Open / Quit | — the shell only allowed left clicks; covered by unit tests (`tray::action_for`) |
| 27 | Start with Windows toggle | — not toggled, to avoid changing the user's Run key; covered by `openpedal-windows` tests |
| 28 | Setup page shows vJoy / HidHide as missing with Download buttons | ✔ |

**Note (ComboBox):** with synthetic input, a ComboBox popup sometimes ignored
the first click on an item. Check with a real mouse. If it reproduces, it is
upstream in Slint.

### 2026-11-27 · real T3PM + vJoy 2.2.2.0 + HidHide 1.5.230 · first-run wizard

| # | Check | Result |
| --- | --- | --- |
| W1 | Wizard opens on first launch (fresh data folder) | ✔ |
| W2 | Pedals step finds "Thrustmaster T3PM" with live bars | ✔ (layout of the "Found" line fixed afterwards) |
| W3 | Drivers step shows vJoy 2.2.2.0 and HidHide 1.5.230 as installed | ✔ |
| W4 | "Calibrate now" opens the calibration dialog on top; *Next* disabled meanwhile | ✔ |
| W5 | Output step defaults to virtual; *Finish* activates it ("Virtual device active (vJoy)") | ✔ |
| V1 | HidHide after activation: cloaking on, T3PM blacklisted, OpenPedal on the allow-list, ledger `hidden` | ✔ |
| V2 | Other programs (the CLI) no longer see the T3PM, only vJoy | ✔ |
| V3 | vJoy reflects the pedals: Z (throttle) and Rz (brake) 1 → 32768 | ✔ (Y/clutch not exercised) |
| V4 | Forced close (`taskkill /F`) leaves the pedal hidden; the next start recovers it (cloaking off, list and ledger empty) and then re-activates the saved virtual preference | ✔ |
| V5 | Switching to "Monitor only" un-hides the pedal and turns cloaking off | ✔ |
| V6 | vJoy listed as an "unsupported controller" on the hub | ✖ → fixed (`HidDeviceInfo::is_vjoy`) |

### 2026-11-28 · self-update · installed MSI, app started by Explorer

| # | Check | Result |
| --- | --- | --- |
| U1 | "Check now" on 0.2.0 finds 0.2.1 (signed manifest from GitHub) | ✔ |
| U2 | "Update to 0.2.1" downloads and verifies the MSI, then closes the app and releases the hidden pedals | ✔ |
| U3 | The helper installs the MSI, reopens the app at 0.2.1 (settings kept) and deletes the download | ✖ → fixed: the helper never ran (`DETACHED_PROCESS` + PowerShell). ✔ after the fix (`msiexec exit 0` in `update-helper.log`) |

## Manual check for the maintainer (cannot be automated here)

- **Uninstall removes "Start with Windows"** (ADR-0012): install the MSI,
  turn on Settings → Start with Windows, uninstall from "Installed apps",
  then check that `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` has
  no `OpenPedal` value. The custom action was checked to run as the user on
  the real `Run` key (2026-11-28), but the test value could not be written
  from the automated session (its registry writes are virtualized).

## Still to cover with hardware

- Close-to-tray while virtual output is active (item 25).
- The clutch through vJoy (Y axis).
- A full calibration of the real T3PM through the wizard.
- An actual game session with the vJoy axes bound.

## Hardware session plan (prepared 2026-12-01)

Needs someone at the pedals. Use the installed app (or a release build)
with the real T3PM on the T.RJ12 adapter, vJoy and HidHide installed. Fill
in a new run-log section with the results.

| # | Check | How | Pass when |
| --- | --- | --- | --- |
| H1 | **Clutch through vJoy (Q9)** | Virtual output on. Open "vJoy Monitor" (or Windows `joy.cpl` → vJoy Device → Properties). Press the clutch slowly to the floor and release | The Y axis goes from rest to full and back, smoothly and in the same direction as in the editor; throttle Z and brake Rz still work |
| H2 | **Coexistence with Thrustmaster's drivers (Q5)** | Install Thrustmaster's official T3PM/T.RJ12 driver and control panel. Restart. Start OpenPedal | The T3PM is detected (`044F:B678`); live bars move; virtual output hides it and vJoy reflects it; Thrustmaster's panel shows no error while OpenPedal runs; closing OpenPedal unhides it. Note any conflict and whether the Thrustmaster panel still sees the pedals when OpenPedal is in "Monitor only" |
| H3 | **Pedal setup flow, end to end** | Hide the built-in definition: start with `--data-dir <temp>` and a copy of `devices/thrustmaster-t3pm.toml` with `pid = 0xFFFF` in `<temp>\data\devices\`. Devices → Other controllers → **Set up as pedals…**; press throttle, brake, clutch in turn; save | Each step detects one axis (throttle/brake/clutch match the T3PM definition: Z / Rz / Y), the summary lists three pedals, the device appears as a pedal set at once with live bars, and `custom-044f-b678.toml` exists in `<temp>\data\devices\`. Then **Set up again** replaces it |
| H4 | Calibration of the real T3PM through the wizard | Settings → Run the setup wizard | The three pedals reach 100 % and the saved calibration survives a restart |
| H5 | Close to tray while virtual output is active (item 25) | Virtual output on, close the window | The app stays in the tray, the notice shows once, pedals stay hidden; Quit from the tray unhides them |
| H6 | A real game session | Bind the vJoy axes in a game, drive a lap. Add the game on the Games page with its own profile | Inputs work in the game; the game's profile is applied when it starts and the previous one comes back when it closes |
| H7 | Extra axes on real vJoy | Setup & drivers -> turn on Combined, then Rudder, with the virtual output on. Watch vJoy Monitor | X rests at the centre, goes up with the throttle and down with the brake; Rx goes left with the clutch and right with the throttle; Z/Rz/Y still work; with Rx disabled in Configure vJoy, the toast names Rx and the output comes back without it |
