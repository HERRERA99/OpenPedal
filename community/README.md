# Community profiles

Profiles shared by OpenPedal users, reviewed through pull requests and shown
in the gallery on the website (<https://herrera99.github.io/OpenPedal/#gallery>),
where each one can be copied as a share code (`docs/profile-sharing.md`) or
downloaded.

## Adding yours

1. In OpenPedal, **Profiles → Export…** the profile.
2. Put the file in `community/profiles/<device id>/<short-name>.toml`. The
   device id is the `device` line of the file (for example
   `thrustmaster-t3pm`). Use lower-case letters, digits and dashes for the
   file name.
3. Edit the file:
   - delete every `calibration = …` line: calibrations belong to one
     physical unit and would be wrong on other pedals;
   - write in `notes` what the profile is for (car class, game, style) and,
     if you like, your name or GitHub user.
4. Open a pull request. A reviewer checks that the profile makes sense, and
   CI checks that it loads (`cargo test -p openpedal-storage --test
   community_profiles`).

Only devices with a definition in `devices/` can have profiles here (pedal
sets set up through the in-app pedal setup are not in the repository yet).
Profiles are published under the repository's licence (MIT OR Apache-2.0).
