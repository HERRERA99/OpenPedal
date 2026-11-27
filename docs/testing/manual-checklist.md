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

## Still to cover with hardware

- Virtual output on → play → off, forced close → recovery at start-up
  (ADR-0011).
- Close-to-tray while virtual output is active (item 25).
- The real T3PM through the calibration wizard.
