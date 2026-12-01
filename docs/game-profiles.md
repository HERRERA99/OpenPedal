# Per-game profiles

OpenPedal can switch each pedal set to a different profile while a given
game runs, and switch it back when the game closes. The user sets it up on
the **Games** page.

## Behaviour

- **Detection.** Every 2 seconds the app lists the running programs with one
  Toolhelp snapshot (`openpedal-windows::processes`). It only looks at
  executable file names, compared case-insensitively (`acc.exe`). It needs no
  extra rights and reads nothing from the games. Nothing is polled while the
  game list is empty.
- **Rules.** A rule is a game (display name and `.exe` name) with, for each
  device id, the profile to use. A device without a profile in the rule
  keeps its current profile ("Keep current profile").
- **Priority.** If several listed games run at once, the first one in the
  list is the active game.
- **Start.** When the active game appears, each connected unit whose device
  has a profile for it loads that profile, and the profile it had before is
  remembered. A unit plugged in while the game runs gets the game's profile
  too.
- **Stop.** When the game closes, or another game without a profile for the
  device becomes active, or automatic switching is turned off, the previous
  profile comes back. If the previous one was an unsaved new profile, the
  device's default profile is loaded.
- **The user wins.** If the user picks another profile while the game runs
  (pedal editor or tray), it is kept when the game closes.
- **No lost work.** A unit with unsaved changes in the pedal editor is never
  switched or restored. A toast says once that the game's profile was not
  applied; saving or reverting lets it apply on the next check.
- Renaming a profile updates the rules; deleting one removes it from them.

The decision logic is the pure `GameSwitcher` in
`crates/openpedal-app/src/games.rs`, unit-tested without Windows or a UI.
`app.rs` only lists the processes, builds the unit views and loads profiles.

## Adding a game

- **From the running programs:** start the game, then pick it on the Games
  page and press **Add**. The list shows this user's processes that live
  outside the Windows folder (OpenPedal itself is hidden).
- **Browse…:** pick the game's `.exe` file.

Some games start through a launcher. Add the program that runs while you
drive: for example Assetto Corsa Competizione runs `AC2-Win64-Shipping.exe`,
not `acc.exe`. Picking it from the running programs avoids guessing.

## Storage

The rules live in `settings.toml` (`docs/configuration.md`):

```toml
auto_switch = true

[[games]]
name = "AC2-Win64-Shipping"
exe = "ac2-win64-shipping.exe"

[games.profiles]
thrustmaster-t3pm = "race"   # device id = profile slug
```

Both keys are optional, so older settings files load unchanged
(`auto_switch` defaults to on, the list to empty). Versions before 0.5.0
ignore them, but drop them if they save the settings.
