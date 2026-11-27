use std::path::{Path, PathBuf};

use openpedal_devices::is_valid_device_id;

use crate::error::StorageError;

/// File placed next to the executable to enable portable mode.
pub const PORTABLE_FLAG: &str = "portable.flag";
/// Folder name under the Windows base directories.
const APP_DIR: &str = "OpenPedal";

/// Resolved storage locations.
///
/// * `data` is the roaming data root (`%APPDATA%\OpenPedal`): profiles,
///   settings, calibrations, backups, user device definitions.
/// * `local` is the machine-local root (`%LOCALAPPDATA%\OpenPedal`): logs.
/// * `state` holds **hardware recovery state** (the HidHide ledger). It is
///   always `%LOCALAPPDATA%\OpenPedal\state`, even in portable mode, so every
///   copy of OpenPedal run by the same user finds the same ledger
///   (review R22).
///
/// In portable mode `data` and `local` live in `<exe dir>\OpenPedalData`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    data: PathBuf,
    local: PathBuf,
    state: PathBuf,
    portable: bool,
}

/// Per-user Windows base directories (`%APPDATA%`, `%LOCALAPPDATA%`).
fn base_dirs() -> Result<(PathBuf, PathBuf), StorageError> {
    let b = directories::BaseDirs::new().ok_or(StorageError::NoHomeDir)?;
    // On Windows: config_dir = FOLDERID_RoamingAppData,
    // data_local_dir = FOLDERID_LocalAppData (no extra suffixes, unlike
    // ProjectDirs; review R29).
    Ok((
        b.config_dir().to_path_buf(),
        b.data_local_dir().to_path_buf(),
    ))
}

impl Paths {
    /// Uses explicit roots (tests, custom setups).
    pub fn at(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        Self {
            data: root.join("data"),
            local: root.join("local"),
            state: root.join("local").join("state"),
            portable: false,
        }
    }

    /// Portable layout next to an executable directory; recovery state goes
    /// to `state_dir`.
    pub fn portable_with_state(exe_dir: impl AsRef<Path>, state_dir: impl AsRef<Path>) -> Self {
        let root = exe_dir.as_ref().join("OpenPedalData");
        Self {
            data: root.clone(),
            local: root,
            state: state_dir.as_ref().to_path_buf(),
            portable: true,
        }
    }

    /// The canonical recovery-state directory
    /// (`%LOCALAPPDATA%\OpenPedal\state`, review R22/R36).
    pub fn canonical_state_dir() -> Result<PathBuf, StorageError> {
        let (_, local) = base_dirs()?;
        Ok(local.join(APP_DIR).join("state"))
    }

    /// Same layout with recovery state in `state_dir`. Real-hardware runs
    /// with a custom data directory use the canonical state directory, so a
    /// pedal hidden by that run is still restored by a normal launch
    /// (review R36).
    #[must_use]
    pub fn with_state_dir(mut self, state_dir: impl AsRef<Path>) -> Self {
        self.state = state_dir.as_ref().to_path_buf();
        self
    }

    /// Separate per-user locations for simulation mode
    /// (`%APPDATA%\OpenPedal\simulator`, `%LOCALAPPDATA%\OpenPedal\simulator`),
    /// so a simulator running next to the real app never shares settings,
    /// profiles or recovery state with it (review R38).
    pub fn simulator() -> Result<Self, StorageError> {
        let (roaming, local) = base_dirs()?;
        let local = local.join(APP_DIR).join("simulator");
        Ok(Self {
            data: roaming.join(APP_DIR).join("simulator"),
            state: local.join("state"),
            local,
            portable: false,
        })
    }

    /// Resolves the standard locations: portable if [`PORTABLE_FLAG`] exists
    /// next to the running executable, otherwise per-user directories.
    pub fn resolve() -> Result<Self, StorageError> {
        let (roaming, local) = base_dirs()?;
        let state = local.join(APP_DIR).join("state");
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
            && dir.join(PORTABLE_FLAG).exists()
        {
            return Ok(Self::portable_with_state(dir, state));
        }
        Ok(Self {
            data: roaming.join(APP_DIR),
            local: local.join(APP_DIR),
            state,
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
    ///
    /// # Errors
    /// Rejects ids that are not valid device ids, so a crafted id can never
    /// escape the profile root (review R21).
    pub fn profiles_dir(&self, device_id: &str) -> Result<PathBuf, StorageError> {
        check_device_id(device_id)?;
        Ok(self.profiles_root().join(device_id))
    }
    /// Device-default calibration file (validated id, see [`profiles_dir`](Self::profiles_dir)).
    pub fn calibration_file(&self, device_id: &str) -> Result<PathBuf, StorageError> {
        check_device_id(device_id)?;
        Ok(self
            .data
            .join("calibration")
            .join(format!("{device_id}.toml")))
    }
    /// Settings file.
    pub fn settings_file(&self) -> PathBuf {
        self.data.join("settings.toml")
    }
    /// Hidden-devices ledger (canonical per-user location).
    pub fn ledger_file(&self) -> PathBuf {
        self.state.join("hidden-devices.toml")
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

/// Validates a device id before it is used in a path.
pub fn check_device_id(id: &str) -> Result<(), StorageError> {
    if is_valid_device_id(id) {
        Ok(())
    } else {
        Err(StorageError::InvalidProfile(format!(
            "invalid device id `{id}`"
        )))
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
        assert_eq!(
            p.profiles_dir("dev").unwrap(),
            Path::new("R/data/profiles/dev")
        );
        assert_eq!(
            p.calibration_file("dev").unwrap(),
            Path::new("R/data/calibration/dev.toml")
        );
        assert_eq!(p.settings_file(), Path::new("R/data/settings.toml"));
        assert_eq!(
            p.ledger_file(),
            Path::new("R/local/state/hidden-devices.toml")
        );
        assert_eq!(p.backups_dir(), Path::new("R/data/backups"));
        assert_eq!(p.user_devices_dir(), Path::new("R/data/devices"));
        assert_eq!(p.logs_dir(), Path::new("R/local/logs"));
    }

    #[test]
    fn hostile_device_ids_are_rejected() {
        let p = Paths::at("R");
        for bad in ["C:escape", "..", "a/b", r"a\b", "", "Dev"] {
            assert!(p.profiles_dir(bad).is_err(), "{bad}");
            assert!(p.calibration_file(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn portable_layout_keeps_state_separate() {
        let p = Paths::portable_with_state("E", "S");
        assert!(p.is_portable());
        assert_eq!(p.data_dir(), Path::new("E/OpenPedalData"));
        assert_eq!(p.local_dir(), p.data_dir());
        assert_eq!(p.ledger_file(), Path::new("S/hidden-devices.toml"));
    }

    #[test]
    fn resolve_uses_documented_windows_locations() {
        // Review R29: exactly %APPDATA%\OpenPedal and %LOCALAPPDATA%\OpenPedal.
        let p = Paths::resolve().unwrap();
        assert!(!p.is_portable());
        let appdata = PathBuf::from(std::env::var_os("APPDATA").unwrap());
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
        assert_eq!(p.data_dir(), appdata.join("OpenPedal"));
        assert_eq!(p.local_dir(), local.join("OpenPedal"));
        assert_eq!(
            p.ledger_file(),
            local
                .join("OpenPedal")
                .join("state")
                .join("hidden-devices.toml")
        );
        assert_eq!(
            p.profiles_dir("x").unwrap(),
            appdata.join("OpenPedal").join("profiles").join("x")
        );
    }

    #[test]
    fn custom_root_can_keep_canonical_state() {
        let p = Paths::at(r"C:\x").with_state_dir(r"C:\canon\state");
        assert_eq!(p.data_dir(), Path::new(r"C:\x\data"));
        assert_eq!(
            p.ledger_file(),
            Path::new(r"C:\canon\state\hidden-devices.toml")
        );
    }

    #[test]
    fn simulator_paths_are_separate_from_the_real_app() {
        let real = Paths::resolve().unwrap();
        let sim = Paths::simulator().unwrap();
        assert_ne!(real.settings_file(), sim.settings_file());
        assert_ne!(real.ledger_file(), sim.ledger_file());
        assert!(sim.data_dir().ends_with(r"OpenPedal\simulator"));
        assert_eq!(
            Paths::canonical_state_dir()
                .unwrap()
                .join("hidden-devices.toml"),
            real.ledger_file()
        );
    }
}
