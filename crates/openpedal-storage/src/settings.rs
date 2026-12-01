//! Application settings.

use std::collections::BTreeMap;

use openpedal_core::BackendPreference;
use serde::{Deserialize, Serialize};

use crate::atomic::{self, write_atomic};
use crate::error::StorageError;
use crate::paths::Paths;
use crate::profile::refuse_newer;

const SETTINGS_VERSION: u32 = 1;

/// UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Follow the OS language (Spanish if it starts with `es`, else English).
    #[default]
    Auto,
    /// English.
    En,
    /// Spanish.
    Es,
}

impl Language {
    /// Resolves `Auto` against an OS locale string such as `es-ES`.
    pub fn resolve(self, os_locale: Option<&str>) -> Language {
        match self {
            Language::Auto => match os_locale {
                Some(l) if l.to_ascii_lowercase().starts_with("es") => Language::Es,
                _ => Language::En,
            },
            other => other,
        }
    }

    /// gettext language code (`"en"` / `"es"`). `Auto` maps to `"en"`.
    pub fn code(self) -> &'static str {
        match self {
            Language::Es => "es",
            Language::En | Language::Auto => "en",
        }
    }
}

/// Color theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Dark (default).
    #[default]
    Dark,
    /// Light.
    Light,
    /// Follow the OS.
    System,
}

/// Normalizes a program name or path to the key used to match running
/// processes: the file name only, lower-case (`C:\Games\ACC.exe` ->
/// `acc.exe`). Returns an empty string when there is no file name.
pub fn exe_key(name_or_path: &str) -> String {
    file_name(name_or_path).to_lowercase()
}

/// Last path component, trimmed.
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or_default().trim()
}

/// A game that switches profiles while it runs (`docs/game-profiles.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameRule {
    /// Name shown in the app (by default the executable name without
    /// `.exe`).
    pub name: String,
    /// Executable file name, e.g. `acc.exe`; matched case-insensitively.
    pub exe: String,
    /// Profile slug to use while the game runs, per device id. Devices
    /// without an entry keep their current profile.
    pub profiles: BTreeMap<String, String>,
}

impl GameRule {
    /// Creates a rule for an executable path or name.
    pub fn for_exe(path_or_name: &str) -> Self {
        let exe = exe_key(path_or_name);
        // The file name without `.exe`, keeping its capitalisation.
        let file = file_name(path_or_name);
        let name = file
            .len()
            .checked_sub(4)
            .filter(|&n| {
                file.get(n..)
                    .is_some_and(|e| e.eq_ignore_ascii_case(".exe"))
            })
            .map_or(file, |n| &file[..n])
            .to_owned();
        Self {
            name,
            exe,
            profiles: BTreeMap::new(),
        }
    }

    /// Whether this rule matches a running executable name.
    pub fn matches(&self, exe: &str) -> bool {
        !self.exe.is_empty() && exe_key(&self.exe) == exe_key(exe)
    }
}

/// Extra virtual axes of one device (docs/combined-axes.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OutputMix {
    /// Throttle and brake combined on one axis (vJoy X).
    pub combined: bool,
    /// Rudder from the clutch and throttle (vJoy Rx).
    pub rudder: bool,
}

/// System-wide keyboard shortcuts (off by default: they apply in every
/// program). Combinations use the form `Ctrl+Alt+N`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    /// Register the shortcuts.
    pub enabled: bool,
    /// Next profile of the selected pedal set.
    pub next_profile: String,
    /// Previous profile of the selected pedal set.
    pub previous_profile: String,
    /// Pause or resume the virtual output.
    pub pause: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            enabled: false,
            next_profile: "Ctrl+Alt+N".into(),
            previous_profile: "Ctrl+Alt+B".into(),
            pause: "Ctrl+Alt+P".into(),
        }
    }
}

/// Persistent application settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Schema version.
    pub schema_version: u32,
    /// UI language.
    pub language: Language,
    /// Theme.
    pub theme: Theme,
    /// Launch OpenPedal when Windows starts.
    pub start_with_windows: bool,
    /// Start with the window minimized.
    pub start_minimized: bool,
    /// Opt-in update check.
    pub check_updates: bool,
    /// Output backend per device id.
    pub backends: BTreeMap<String, BackendPreference>,
    /// Log level filter (`error`, `warn`, `info`, `debug`, `trace`).
    pub log_level: String,
    /// Whether the one-time "still running in the tray" notice was shown.
    pub tray_notice_shown: bool,
    /// Whether the first-run setup wizard was completed or skipped.
    pub first_run_done: bool,
    /// Version the user chose to skip in update notifications.
    pub skipped_version: Option<String>,
    /// Unix time of the last automatic update check.
    pub last_update_check: Option<u64>,
    /// Switch profiles automatically while a configured game runs.
    pub auto_switch: bool,
    /// Games with their own profiles, in priority order (the first running
    /// one wins).
    pub games: Vec<GameRule>,
    /// Extra virtual axes per device id.
    pub mixes: BTreeMap<String, OutputMix>,
    /// System-wide keyboard shortcuts.
    pub hotkeys: Hotkeys,
    /// Set when the file was written by a newer version; such settings are
    /// used but never saved back (review R24).
    #[serde(skip)]
    pub read_only: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_VERSION,
            language: Language::Auto,
            theme: Theme::Dark,
            start_with_windows: false,
            start_minimized: false,
            check_updates: false,
            backends: BTreeMap::new(),
            log_level: "info".into(),
            tray_notice_shown: false,
            first_run_done: false,
            skipped_version: None,
            last_update_check: None,
            auto_switch: true,
            games: Vec::new(),
            mixes: BTreeMap::new(),
            hotkeys: Hotkeys::default(),
            read_only: false,
        }
    }
}

impl Settings {
    /// Loads settings, falling back to defaults when the file is missing.
    ///
    /// A corrupt file is reported as an error so the caller can decide
    /// (the app shows a warning and continues with defaults without
    /// overwriting the file until the user changes a setting).
    pub fn load(paths: &Paths) -> Result<Self, StorageError> {
        let path = paths.settings_file();
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = atomic::read_to_string(&path)?;
        let mut s: Settings =
            toml::from_str(&text).map_err(|source| StorageError::Parse { path, source })?;
        s.read_only = s.schema_version > SETTINGS_VERSION;
        Ok(s)
    }

    /// Saves settings atomically.
    ///
    /// Refuses if these settings came from a newer version, or if the file
    /// on disk is now from a newer version.
    pub fn save(&self, paths: &Paths) -> Result<(), StorageError> {
        let path = paths.settings_file();
        if self.read_only {
            return Err(StorageError::ReadOnly {
                path,
                found: self.schema_version,
                supported: SETTINGS_VERSION,
            });
        }
        refuse_newer(&path, SETTINGS_VERSION)?;
        let text = toml::to_string_pretty(self)?;
        write_atomic(&path, text.as_bytes())
    }

    /// Backend preference for a device (default: monitor only).
    pub fn backend_for(&self, device_id: &str) -> BackendPreference {
        self.backends.get(device_id).copied().unwrap_or_default()
    }

    /// Extra virtual axes for a device (default: none).
    pub fn mix_for(&self, device_id: &str) -> OutputMix {
        self.mixes.get(device_id).copied().unwrap_or_default()
    }

    /// Sets the extra axes of a device; an empty mix is not stored.
    pub fn set_mix(&mut self, device_id: &str, mix: OutputMix) {
        if mix == OutputMix::default() {
            self.mixes.remove(device_id);
        } else {
            self.mixes.insert(device_id.to_owned(), mix);
        }
    }

    /// Index of the rule for an executable, if any.
    pub fn game_index(&self, exe: &str) -> Option<usize> {
        self.games.iter().position(|g| g.matches(exe))
    }

    /// Follows a profile rename in every game rule. Returns whether
    /// anything changed.
    pub fn rename_game_profile(&mut self, device: &str, old: &str, new: &str) -> bool {
        let mut changed = false;
        for g in &mut self.games {
            if let Some(slug) = g.profiles.get_mut(device)
                && slug == old
            {
                *slug = new.to_owned();
                changed = true;
            }
        }
        changed
    }

    /// Removes a deleted profile from every game rule. Returns whether
    /// anything changed.
    pub fn forget_game_profile(&mut self, device: &str, slug: &str) -> bool {
        let mut changed = false;
        for g in &mut self.games {
            if g.profiles.get(device).is_some_and(|s| s == slug) {
                g.profiles.remove(device);
                changed = true;
            }
        }
        changed
    }

    /// Normalized log level (unknown values fall back to `info`).
    pub fn log_level(&self) -> &str {
        match self.log_level.as_str() {
            l @ ("error" | "warn" | "info" | "debug" | "trace") => l,
            _ => "info",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_when_missing() {
        let d = tempfile::tempdir().unwrap();
        let s = Settings::load(&Paths::at(d.path())).unwrap();
        assert_eq!(s, Settings::default());
        assert_eq!(s.backend_for("x"), BackendPreference::MonitorOnly);
    }

    #[test]
    fn round_trip_and_partial_files() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        let mut s = Settings {
            language: Language::Es,
            theme: Theme::Light,
            start_with_windows: true,
            ..Default::default()
        };
        s.backends.insert("acme".into(), BackendPreference::Virtual);
        s.save(&paths).unwrap();
        assert_eq!(Settings::load(&paths).unwrap(), s);
        std::fs::write(
            paths.settings_file(),
            "language = \"es\"\nunknown_key = 1\n",
        )
        .unwrap();
        let partial = Settings::load(&paths).unwrap();
        assert_eq!(partial.language, Language::Es);
        assert_eq!(partial.theme, Theme::Dark);
    }

    #[test]
    fn newer_settings_are_read_only() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        std::fs::create_dir_all(paths.data_dir()).unwrap();
        let text = "schema_version = 99\ntheme = \"light\"\nfuture = 1\n";
        std::fs::write(paths.settings_file(), text).unwrap();
        let mut s = Settings::load(&paths).unwrap();
        assert!(s.read_only);
        assert_eq!(s.theme, Theme::Light);
        s.theme = Theme::Dark;
        assert!(matches!(s.save(&paths), Err(StorageError::ReadOnly { .. })));
        // A fresh default value must not overwrite the newer file either.
        assert!(matches!(
            Settings::default().save(&paths),
            Err(StorageError::ReadOnly { .. })
        ));
        assert_eq!(
            std::fs::read_to_string(paths.settings_file()).unwrap(),
            text
        );
    }

    #[test]
    fn corrupt_file_is_error() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        std::fs::create_dir_all(paths.data_dir()).unwrap();
        std::fs::write(paths.settings_file(), "language = 5").unwrap();
        assert!(matches!(
            Settings::load(&paths),
            Err(StorageError::Parse { .. })
        ));
    }

    #[test]
    fn language_resolution() {
        assert_eq!(Language::Auto.resolve(Some("es-ES")), Language::Es);
        assert_eq!(Language::Auto.resolve(Some("ES")), Language::Es);
        assert_eq!(Language::Auto.resolve(Some("en-US")), Language::En);
        assert_eq!(Language::Auto.resolve(None), Language::En);
        assert_eq!(Language::En.resolve(Some("es")), Language::En);
        assert_eq!(Language::Es.code(), "es");
        assert_eq!(Language::Auto.code(), "en");
    }

    #[test]
    fn output_mixes_round_trip_and_default() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        let mut s = Settings::default();
        assert_eq!(s.mix_for("t3pm"), OutputMix::default());
        let mix = OutputMix {
            combined: true,
            rudder: false,
        };
        s.set_mix("t3pm", mix);
        s.save(&paths).unwrap();
        let loaded = Settings::load(&paths).unwrap();
        assert_eq!(loaded.mix_for("t3pm"), mix);
        s.set_mix("t3pm", OutputMix::default());
        assert!(s.mixes.is_empty(), "an empty mix is not stored");
    }

    #[test]
    fn hotkeys_default_off_and_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        let mut s = Settings::default();
        assert!(!s.hotkeys.enabled);
        assert_eq!(s.hotkeys.pause, "Ctrl+Alt+P");
        s.hotkeys.enabled = true;
        s.hotkeys.next_profile = "Ctrl+Shift+F9".into();
        s.save(&paths).unwrap();
        assert_eq!(Settings::load(&paths).unwrap().hotkeys, s.hotkeys);
        std::fs::write(paths.settings_file(), "[hotkeys]\nenabled = true\n").unwrap();
        let partial = Settings::load(&paths).unwrap();
        assert!(partial.hotkeys.enabled);
        assert_eq!(partial.hotkeys.next_profile, "Ctrl+Alt+N");
    }

    #[test]
    fn exe_keys() {
        assert_eq!(
            exe_key(r"C:\Games\ACC\AC2-Win64-Shipping.EXE"),
            "ac2-win64-shipping.exe"
        );
        assert_eq!(exe_key("/opt/x/Game.exe"), "game.exe");
        assert_eq!(exe_key("  rFactor2.exe "), "rfactor2.exe");
        assert_eq!(exe_key(r"C:\dir\"), "");
    }

    #[test]
    fn game_rules_match_and_name() {
        let r = GameRule::for_exe(r"D:\Steam\iRacingSim64DX11.exe");
        assert_eq!(r.exe, "iracingsim64dx11.exe");
        assert_eq!(r.name, "iRacingSim64DX11");
        assert!(r.matches("IRACINGSIM64DX11.EXE"));
        assert!(!r.matches("iracingui.exe"));
        assert!(!GameRule::default().matches(""));
        assert_eq!(GameRule::for_exe("acc").name, "acc");
    }

    #[test]
    fn game_rules_round_trip_and_follow_profiles() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        let mut s = Settings::default();
        assert!(s.auto_switch);
        let mut acc = GameRule::for_exe("acc.exe");
        acc.profiles.insert("t3pm".into(), "race".into());
        let mut ams = GameRule::for_exe("AMS2AVX.exe");
        ams.profiles.insert("t3pm".into(), "race".into());
        ams.profiles.insert("other".into(), "race".into());
        s.games = vec![acc, ams];
        s.backends.insert("acme".into(), BackendPreference::Virtual);
        s.save(&paths).unwrap();
        assert_eq!(Settings::load(&paths).unwrap(), s);
        assert_eq!(s.game_index("ACC.EXE"), Some(0));
        assert_eq!(s.game_index("ams2avx.exe"), Some(1));
        assert_eq!(s.game_index("x.exe"), None);

        assert!(s.rename_game_profile("t3pm", "race", "race-2"));
        assert_eq!(s.games[0].profiles["t3pm"], "race-2");
        assert_eq!(
            s.games[1].profiles["other"], "race",
            "other devices untouched"
        );
        assert!(!s.rename_game_profile("t3pm", "race", "x"));
        assert!(s.forget_game_profile("t3pm", "race-2"));
        assert!(s.games.iter().all(|g| !g.profiles.contains_key("t3pm")));
        assert!(!s.forget_game_profile("t3pm", "race-2"));
    }

    #[test]
    fn old_settings_files_get_game_defaults() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        std::fs::create_dir_all(paths.data_dir()).unwrap();
        std::fs::write(
            paths.settings_file(),
            "schema_version = 1
theme = \"light\"
",
        )
        .unwrap();
        let s = Settings::load(&paths).unwrap();
        assert!(s.auto_switch);
        assert!(s.games.is_empty());
    }

    #[test]
    fn log_level_normalization() {
        let mut s = Settings::default();
        assert_eq!(s.log_level(), "info");
        s.log_level = "debug".into();
        assert_eq!(s.log_level(), "debug");
        s.log_level = "loud".into();
        assert_eq!(s.log_level(), "info");
    }
}
