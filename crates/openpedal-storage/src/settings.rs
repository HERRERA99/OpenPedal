//! Application settings.

use std::collections::BTreeMap;

use openpedal_core::BackendPreference;
use serde::{Deserialize, Serialize};

use crate::atomic::{self, write_atomic};
use crate::error::StorageError;
use crate::paths::Paths;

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
        toml::from_str(&text).map_err(|source| StorageError::Parse { path, source })
    }

    /// Saves settings atomically.
    pub fn save(&self, paths: &Paths) -> Result<(), StorageError> {
        let text = toml::to_string_pretty(self)?;
        write_atomic(&paths.settings_file(), text.as_bytes())
    }

    /// Backend preference for a device (default: monitor only).
    pub fn backend_for(&self, device_id: &str) -> BackendPreference {
        self.backends.get(device_id).copied().unwrap_or_default()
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
    fn log_level_normalization() {
        let mut s = Settings::default();
        assert_eq!(s.log_level(), "info");
        s.log_level = "debug".into();
        assert_eq!(s.log_level(), "debug");
        s.log_level = "loud".into();
        assert_eq!(s.log_level(), "info");
    }
}
