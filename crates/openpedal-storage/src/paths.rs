use std::path::{Path, PathBuf};

use crate::error::StorageError;

/// File placed next to the executable to enable portable mode.
pub const PORTABLE_FLAG: &str = "portable.flag";

/// Resolved storage locations.
///
/// * `data` is the roaming data root (`%APPDATA%\OpenPedal`): profiles,
///   settings, calibrations, ledger, backups, user device definitions.
/// * `local` is the machine-local root (`%LOCALAPPDATA%\OpenPedal`): logs.
///
/// In portable mode both live in `<exe dir>\OpenPedalData`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    data: PathBuf,
    local: PathBuf,
    portable: bool,
}

impl Paths {
    /// Uses explicit roots (tests, custom setups).
    pub fn at(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        Self {
            data: root.join("data"),
            local: root.join("local"),
            portable: false,
        }
    }

    /// Portable layout rooted next to an executable directory.
    pub fn portable(exe_dir: impl AsRef<Path>) -> Self {
        let root = exe_dir.as_ref().join("OpenPedalData");
        Self {
            data: root.clone(),
            local: root,
            portable: true,
        }
    }

    /// Resolves the standard locations: portable if [`PORTABLE_FLAG`] exists
    /// next to the running executable, otherwise per-user directories.
    pub fn resolve() -> Result<Self, StorageError> {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
            && dir.join(PORTABLE_FLAG).exists()
        {
            return Ok(Self::portable(dir));
        }
        let dirs =
            directories::ProjectDirs::from("", "", "OpenPedal").ok_or(StorageError::NoHomeDir)?;
        Ok(Self {
            data: dirs.config_dir().to_path_buf(),
            local: dirs.data_local_dir().to_path_buf(),
            portable: false,
        })
    }

    /// Whether portable mode is active.
    pub fn is_portable(&self) -> bool {
        self.portable
    }
    /// Roaming data root.
    pub fn data_dir(&self) -> &Path {
        &self.data
    }
    /// Local data root.
    pub fn local_dir(&self) -> &Path {
        &self.local
    }
    /// Root of all profiles.
    pub fn profiles_root(&self) -> PathBuf {
        self.data.join("profiles")
    }
    /// Profiles of one device.
    pub fn profiles_dir(&self, device_id: &str) -> PathBuf {
        self.profiles_root().join(device_id)
    }
    /// Device-default calibration file.
    pub fn calibration_file(&self, device_id: &str) -> PathBuf {
        self.data
            .join("calibration")
            .join(format!("{device_id}.toml"))
    }
    /// Settings file.
    pub fn settings_file(&self) -> PathBuf {
        self.data.join("settings.toml")
    }
    /// Hidden-devices ledger.
    pub fn ledger_file(&self) -> PathBuf {
        self.data.join("state").join("hidden-devices.toml")
    }
    /// Backups directory.
    pub fn backups_dir(&self) -> PathBuf {
        self.data.join("backups")
    }
    /// User-supplied device definitions.
    pub fn user_devices_dir(&self) -> PathBuf {
        self.data.join("devices")
    }
    /// Log directory.
    pub fn logs_dir(&self) -> PathBuf {
        self.local.join("logs")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_layout() {
        let p = Paths::at("R");
        assert!(!p.is_portable());
        assert_eq!(p.data_dir(), Path::new("R/data"));
        assert_eq!(p.local_dir(), Path::new("R/local"));
        assert_eq!(p.profiles_dir("dev"), Path::new("R/data/profiles/dev"));
        assert_eq!(
            p.calibration_file("dev"),
            Path::new("R/data/calibration/dev.toml")
        );
        assert_eq!(p.settings_file(), Path::new("R/data/settings.toml"));
        assert_eq!(
            p.ledger_file(),
            Path::new("R/data/state/hidden-devices.toml")
        );
        assert_eq!(p.backups_dir(), Path::new("R/data/backups"));
        assert_eq!(p.user_devices_dir(), Path::new("R/data/devices"));
        assert_eq!(p.logs_dir(), Path::new("R/local/logs"));
    }

    #[test]
    fn portable_layout_shares_root() {
        let p = Paths::portable("E");
        assert!(p.is_portable());
        assert_eq!(p.data_dir(), Path::new("E/OpenPedalData"));
        assert_eq!(p.local_dir(), p.data_dir());
    }

    #[test]
    fn resolve_returns_openpedal_dirs() {
        // The test binary has no portable.flag next to it.
        let p = Paths::resolve().unwrap();
        assert!(!p.is_portable());
        assert!(p.data_dir().to_string_lossy().contains("OpenPedal"));
        assert!(p.local_dir().to_string_lossy().contains("OpenPedal"));
    }
}
