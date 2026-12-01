//! Per-game profiles (`docs/game-profiles.md`): which profile each pedal
//! set should use while a configured game runs.
//!
//! [`GameSwitcher`] is pure: the controller gives it the rules, the names
//! of the running programs and the state of each connected unit, and gets
//! back the profile changes to make. Rules of thumb:
//!
//! * The first rule (in list order) whose program runs is the active game.
//! * When it starts, each unit whose device has a profile for it switches
//!   to that profile; the previous one is remembered.
//! * When it stops, the previous profile comes back, unless the user picked
//!   another profile in the meantime (a manual choice always wins).
//! * Unsaved edits are never thrown away: such a unit is left alone and
//!   reported once.
//! * A unit plugged in while the game runs gets the game's profile too.

use std::collections::{BTreeMap, BTreeSet};

use openpedal_storage::{GameRule, exe_key};

/// One connected physical unit, as the switcher needs to see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitView {
    /// Physical unit key (editor key).
    pub unit: String,
    /// Device definition id (profile namespace).
    pub device: String,
    /// Slug of the profile the unit uses now; `None` for an unsaved one.
    pub current: Option<String>,
    /// The unit has unsaved edits.
    pub dirty: bool,
}

/// A profile change for the controller to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Load the game's profile on a unit.
    Apply {
        /// Unit key.
        unit: String,
        /// Device id.
        device: String,
        /// Profile slug.
        slug: String,
        /// Game display name.
        game: String,
    },
    /// The game closed: go back to the previous profile (`None`: the
    /// device's default profile).
    Restore {
        /// Unit key.
        unit: String,
        /// Device id.
        device: String,
        /// Profile slug to restore.
        slug: Option<String>,
    },
    /// The game's profile was not loaded because the unit has unsaved
    /// edits.
    Blocked {
        /// Unit key.
        unit: String,
        /// Game display name.
        game: String,
    },
}

#[derive(Debug, Clone)]
struct Applied {
    device: String,
    previous: Option<String>,
    slug: String,
}

/// Tracks the active game and the profiles it changed.
#[derive(Debug, Default)]
pub struct GameSwitcher {
    /// Executable key of the active game.
    active: Option<String>,
    /// Display name of the active game.
    active_name: String,
    /// Units switched for the active game.
    applied: BTreeMap<String, Applied>,
    /// Units already reported as blocked for the active game.
    blocked: BTreeSet<String>,
}

impl GameSwitcher {
    /// Display name of the game running now, if any.
    pub fn active_game(&self) -> Option<&str> {
        self.active.as_ref().map(|_| self.active_name.as_str())
    }

    /// Profile slug this switcher loaded on a unit, if any.
    #[cfg(test)]
    pub fn applied_slug(&self, unit: &str) -> Option<&str> {
        self.applied.get(unit).map(|a| a.slug.as_str())
    }

    /// Computes the profile changes for the current situation.
    ///
    /// `running` holds lower-case executable names (see
    /// [`openpedal_windows::processes::running_exe_names`]).
    pub fn poll(
        &mut self,
        rules: &[GameRule],
        enabled: bool,
        running: &BTreeSet<String>,
        units: &[UnitView],
    ) -> Vec<Action> {
        let game = if enabled {
            rules
                .iter()
                .find(|r| !r.exe.is_empty() && running.contains(&exe_key(&r.exe)))
        } else {
            None
        };
        let mut actions = Vec::new();
        let by_unit: BTreeMap<&str, &UnitView> =
            units.iter().map(|u| (u.unit.as_str(), u)).collect();

        // Units that went away lose their state: when they come back, the
        // engine starts them on the default profile again.
        self.applied.retain(|u, _| by_unit.contains_key(u.as_str()));
        self.blocked.retain(|u| by_unit.contains_key(u.as_str()));

        let key = game.map(|g| exe_key(&g.exe));
        if key != self.active {
            self.blocked.clear();
            // Give back the units the new game (if any) does not configure.
            let applied = std::mem::take(&mut self.applied);
            for (unit, a) in applied {
                let keeps = game.is_some_and(|g| g.profiles.contains_key(&a.device));
                if keeps {
                    self.applied.insert(unit, a);
                    continue;
                }
                let u = by_unit[unit.as_str()];
                // A manual choice during the game, or unsaved edits, win.
                if u.current.as_deref() == Some(a.slug.as_str())
                    && !u.dirty
                    && a.previous.as_deref() != Some(a.slug.as_str())
                {
                    actions.push(Action::Restore {
                        unit,
                        device: a.device,
                        slug: a.previous,
                    });
                }
            }
            self.active = key;
            self.active_name = game.map(|g| g.name.clone()).unwrap_or_default();
        }

        let Some(game) = game else {
            return actions;
        };
        for u in units {
            let Some(slug) = game.profiles.get(&u.device) else {
                continue;
            };
            if let Some(a) = self.applied.get(&u.unit) {
                // Already handled for this game, or carried over from the
                // previous game and to be switched to this game's profile.
                if &a.slug == slug || u.current.as_deref() != Some(a.slug.as_str()) {
                    continue;
                }
            } else if u.current.as_deref() == Some(slug.as_str()) {
                // Already on the game's profile: nothing to change or undo.
                self.applied.insert(
                    u.unit.clone(),
                    Applied {
                        device: u.device.clone(),
                        previous: u.current.clone(),
                        slug: slug.clone(),
                    },
                );
                continue;
            }
            if u.dirty {
                if self.blocked.insert(u.unit.clone()) {
                    actions.push(Action::Blocked {
                        unit: u.unit.clone(),
                        game: game.name.clone(),
                    });
                }
                continue;
            }
            let previous = self
                .applied
                .get(&u.unit)
                .map_or_else(|| u.current.clone(), |a| a.previous.clone());
            self.applied.insert(
                u.unit.clone(),
                Applied {
                    device: u.device.clone(),
                    previous,
                    slug: slug.clone(),
                },
            );
            actions.push(Action::Apply {
                unit: u.unit.clone(),
                device: u.device.clone(),
                slug: slug.clone(),
                game: game.name.clone(),
            });
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(exe: &str, profiles: &[(&str, &str)]) -> GameRule {
        let mut r = GameRule::for_exe(exe);
        for (d, s) in profiles {
            r.profiles.insert((*d).into(), (*s).into());
        }
        r
    }

    fn unit(unit: &str, device: &str, current: Option<&str>) -> UnitView {
        UnitView {
            unit: unit.into(),
            device: device.into(),
            current: current.map(Into::into),
            dirty: false,
        }
    }

    fn running(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    fn apply(u: &str, d: &str, s: &str, g: &str) -> Action {
        Action::Apply {
            unit: u.into(),
            device: d.into(),
            slug: s.into(),
            game: g.into(),
        }
    }

    fn restore(u: &str, d: &str, s: Option<&str>) -> Action {
        Action::Restore {
            unit: u.into(),
            device: d.into(),
            slug: s.map(Into::into),
        }
    }

    #[test]
    fn applies_on_start_and_restores_on_exit() {
        let rules = [rule("ACC.exe", &[("t3pm", "race")])];
        let mut sw = GameSwitcher::default();
        let idle = [unit("u1", "t3pm", Some("street"))];
        assert!(
            sw.poll(&rules, true, &running(&["explorer.exe"]), &idle)
                .is_empty()
        );
        assert_eq!(sw.active_game(), None);

        let acts = sw.poll(&rules, true, &running(&["acc.exe"]), &idle);
        assert_eq!(acts, [apply("u1", "t3pm", "race", "ACC")]);
        assert_eq!(sw.active_game(), Some("ACC"));
        assert_eq!(sw.applied_slug("u1"), Some("race"));

        // Next polls: the unit now uses the profile; nothing more to do.
        let on = [unit("u1", "t3pm", Some("race"))];
        assert!(
            sw.poll(&rules, true, &running(&["acc.exe"]), &on)
                .is_empty()
        );

        let acts = sw.poll(&rules, true, &running(&[]), &on);
        assert_eq!(acts, [restore("u1", "t3pm", Some("street"))]);
        assert_eq!(sw.active_game(), None);
        assert!(sw.poll(&rules, true, &running(&[]), &idle).is_empty());
    }

    #[test]
    fn manual_choice_during_the_game_is_kept() {
        let rules = [rule("acc.exe", &[("t3pm", "race")])];
        let mut sw = GameSwitcher::default();
        sw.poll(
            &rules,
            true,
            &running(&["acc.exe"]),
            &[unit("u1", "t3pm", Some("street"))],
        );
        // The user picks "wet" from the tray while racing.
        let wet = [unit("u1", "t3pm", Some("wet"))];
        assert!(
            sw.poll(&rules, true, &running(&["acc.exe"]), &wet)
                .is_empty()
        );
        assert!(sw.poll(&rules, true, &running(&[]), &wet).is_empty());
    }

    #[test]
    fn unsaved_edits_block_once_and_are_never_discarded() {
        let rules = [rule("acc.exe", &[("t3pm", "race")])];
        let mut sw = GameSwitcher::default();
        let mut u = unit("u1", "t3pm", Some("street"));
        u.dirty = true;
        let acts = sw.poll(
            &rules,
            true,
            &running(&["acc.exe"]),
            std::slice::from_ref(&u),
        );
        assert_eq!(
            acts,
            [Action::Blocked {
                unit: "u1".into(),
                game: "acc".into()
            }]
        );
        assert!(
            sw.poll(
                &rules,
                true,
                &running(&["acc.exe"]),
                std::slice::from_ref(&u)
            )
            .is_empty()
        );
        // Saved: the game's profile applies now.
        u.dirty = false;
        let acts = sw.poll(
            &rules,
            true,
            &running(&["acc.exe"]),
            std::slice::from_ref(&u),
        );
        assert_eq!(acts, [apply("u1", "t3pm", "race", "acc")]);
        // Edited during the game: no restore at exit.
        let edited = UnitView {
            current: Some("race".into()),
            dirty: true,
            ..u
        };
        assert!(sw.poll(&rules, true, &running(&[]), &[edited]).is_empty());
    }

    #[test]
    fn first_rule_wins_and_switching_games_keeps_the_original() {
        let rules = [
            rule("ams2.exe", &[("t3pm", "ams")]),
            rule("acc.exe", &[("t3pm", "race")]),
        ];
        let mut sw = GameSwitcher::default();
        let acts = sw.poll(
            &rules,
            true,
            &running(&["acc.exe", "ams2.exe"]),
            &[unit("u1", "t3pm", None)],
        );
        assert_eq!(acts, [apply("u1", "t3pm", "ams", "ams2")]);
        // AMS2 closes while ACC still runs: ACC's profile, same original.
        let acts = sw.poll(
            &rules,
            true,
            &running(&["acc.exe"]),
            &[unit("u1", "t3pm", Some("ams"))],
        );
        assert_eq!(acts, [apply("u1", "t3pm", "race", "acc")]);
        let acts = sw.poll(
            &rules,
            true,
            &running(&[]),
            &[unit("u1", "t3pm", Some("race"))],
        );
        assert_eq!(acts, [restore("u1", "t3pm", None)]);
    }

    #[test]
    fn game_without_a_profile_for_the_device_gives_it_back() {
        let rules = [
            rule("a.exe", &[("t3pm", "race")]),
            rule("b.exe", &[("other", "x")]),
        ];
        let mut sw = GameSwitcher::default();
        sw.poll(
            &rules,
            true,
            &running(&["a.exe"]),
            &[unit("u1", "t3pm", Some("street"))],
        );
        let acts = sw.poll(
            &rules,
            true,
            &running(&["b.exe"]),
            &[unit("u1", "t3pm", Some("race"))],
        );
        assert_eq!(acts, [restore("u1", "t3pm", Some("street"))]);
        assert_eq!(sw.active_game(), Some("b"));
    }

    #[test]
    fn hotplug_during_the_game_and_disabling() {
        let rules = [rule("acc.exe", &[("t3pm", "race"), ("fanatec", "f-race")])];
        let mut sw = GameSwitcher::default();
        let one = [unit("u1", "t3pm", Some("street"))];
        assert_eq!(sw.poll(&rules, true, &running(&["acc.exe"]), &one).len(), 1);
        let two = [
            unit("u1", "t3pm", Some("race")),
            unit("u2", "fanatec", Some("default")),
        ];
        let acts = sw.poll(&rules, true, &running(&["acc.exe"]), &two);
        assert_eq!(acts, [apply("u2", "fanatec", "f-race", "acc")]);
        // Unplugged and replugged: it starts on its default again.
        sw.poll(&rules, true, &running(&["acc.exe"]), &two[..1]);
        let acts = sw.poll(&rules, true, &running(&["acc.exe"]), &two);
        assert_eq!(acts, [apply("u2", "fanatec", "f-race", "acc")]);
        // Turning the feature off restores everything.
        let on = [
            unit("u1", "t3pm", Some("race")),
            unit("u2", "fanatec", Some("f-race")),
        ];
        let acts = sw.poll(&rules, false, &running(&["acc.exe"]), &on);
        assert_eq!(
            acts,
            [
                restore("u1", "t3pm", Some("street")),
                restore("u2", "fanatec", Some("default"))
            ]
        );
    }

    #[test]
    fn already_on_the_profile_is_left_as_is() {
        let rules = [rule("acc.exe", &[("t3pm", "race")])];
        let mut sw = GameSwitcher::default();
        let on = [unit("u1", "t3pm", Some("race"))];
        assert!(
            sw.poll(&rules, true, &running(&["acc.exe"]), &on)
                .is_empty()
        );
        assert!(sw.poll(&rules, true, &running(&[]), &on).is_empty());
    }
}
