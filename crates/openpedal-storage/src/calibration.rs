//! Device-default calibrations and configuration resolution.

use std::collections::BTreeMap;
use std::path::Path;

use openpedal_core::{AxisConfig, AxisId, Calibration};
use openpedal_devices::DeviceDefinition;
use serde::{Deserialize, Serialize};

use crate::atomic::{self, write_atomic};
use crate::error::StorageError;
use crate::paths::Paths;
use crate::profile::Profile;

const CALIBRATION_VERSION: u32 = 1;

/// Calibrations shared by every profile of a device unless a profile
/// overrides them (see `docs/configuration.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCalibrations {
    /// Schema version.
    pub schema_version: u32,
    /// Per-axis calibration.
    #[serde(default)]
    pub axes: BTreeMap<AxisId, Calibration>,
}

impl Default for DeviceCalibrations {
    fn default() -> Self {
        Self {
            schema_version: CALIBRATION_VERSION,
            axes: BTreeMap::new(),
        }
    }
}

impl DeviceCalibrations {
    /// Loads the device-default calibrations (empty if none saved yet).
    pub fn load(paths: &Paths, device_id: &str) -> Result<Self, StorageError> {
        Self::load_file(&paths.calibration_file(device_id))
    }

    fn load_file(path: &Path) -> Result<Self, StorageError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = atomic::read_to_string(path)?;
        let c: Self = toml::from_str(&text).map_err(|source| StorageError::Parse {
            path: path.to_owned(),
            source,
        })?;
        if c.schema_version > CALIBRATION_VERSION {
            return Err(StorageError::ReadOnly {
                path: path.to_owned(),
                found: c.schema_version,
                supported: CALIBRATION_VERSION,
            });
        }
        for (axis, cal) in &c.axes {
            cal.validate().map_err(|source| StorageError::InvalidAxis {
                axis: *axis,
                source,
            })?;
        }
        Ok(c)
    }

    /// Saves atomically after validation.
    pub fn save(&self, paths: &Paths, device_id: &str) -> Result<(), StorageError> {
        for (axis, cal) in &self.axes {
            cal.validate().map_err(|source| StorageError::InvalidAxis {
                axis: *axis,
                source,
            })?;
        }
        let text = toml::to_string_pretty(self)?;
        write_atomic(&paths.calibration_file(device_id), text.as_bytes())
    }
}

/// Resolves the effective configuration of every axis of a device.
///
/// Precedence, field by field:
/// 1. a field the profile overrides;
/// 2. otherwise the device definition's default for that axis;
/// 3. otherwise the core default.
///
/// Calibration: profile override, else device-default calibration
/// ([`DeviceCalibrations`]), else `None` (the engine then uses the native
/// range).
///
/// Only the axes declared by the definition are returned; extra axes in the
/// profile are ignored.
pub fn resolve(
    def: &DeviceDefinition,
    profile: Option<&Profile>,
    device_defaults: &DeviceCalibrations,
) -> BTreeMap<AxisId, AxisConfig> {
    def.axes
        .iter()
        .map(|a| {
            let base = def.default_config(a.id);
            let mut cfg = profile
                .and_then(|p| p.axes.get(&a.id))
                .map_or_else(|| base.clone(), |o| o.apply(&base));
            if cfg.calibration.is_none() {
                cfg.calibration = device_defaults.axes.get(&a.id).copied();
            }
            (a.id, cfg)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpedal_core::AxisOverride;

    fn def() -> DeviceDefinition {
        DeviceDefinition::from_toml(
            r#"
schema_version = 1
[device]
id = "acme"
name = "ACME"
vendor = "ACME"
[[device.match]]
vid = 1
pid = 2
[[axes]]
id = "throttle"
hid_usage = 0x30
[[axes]]
id = "brake"
hid_usage = 0x31
[defaults.brake]
invert = true
deadzone = { lower = 0.03, upper = 0.03 }
"#,
        )
        .unwrap()
    }

    #[test]
    fn load_missing_is_empty_and_save_round_trips() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        assert_eq!(
            DeviceCalibrations::load(&paths, "acme").unwrap(),
            DeviceCalibrations::default()
        );
        let mut c = DeviceCalibrations::default();
        c.axes
            .insert(AxisId::Brake, Calibration { min: 5, max: 900 });
        c.save(&paths, "acme").unwrap();
        assert_eq!(DeviceCalibrations::load(&paths, "acme").unwrap(), c);
    }

    #[test]
    fn invalid_calibrations_rejected() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        let mut c = DeviceCalibrations::default();
        c.axes.insert(AxisId::Brake, Calibration { min: 9, max: 9 });
        assert!(c.save(&paths, "acme").is_err());
        std::fs::create_dir_all(paths.calibration_file("acme").parent().unwrap()).unwrap();
        std::fs::write(
            paths.calibration_file("acme"),
            "schema_version = 1\n[axes.brake]\nmin = 9\nmax = 1\n",
        )
        .unwrap();
        assert!(matches!(
            DeviceCalibrations::load(&paths, "acme"),
            Err(StorageError::InvalidAxis { .. })
        ));
        std::fs::write(paths.calibration_file("acme"), "schema_version = 7\n").unwrap();
        assert!(matches!(
            DeviceCalibrations::load(&paths, "acme"),
            Err(StorageError::ReadOnly { .. })
        ));
        std::fs::write(paths.calibration_file("acme"), "garbage = [").unwrap();
        assert!(matches!(
            DeviceCalibrations::load(&paths, "acme"),
            Err(StorageError::Parse { .. })
        ));
    }

    #[test]
    fn resolve_precedence() {
        let def = def();
        let mut defaults = DeviceCalibrations::default();
        defaults
            .axes
            .insert(AxisId::Throttle, Calibration { min: 1, max: 100 });
        defaults
            .axes
            .insert(AxisId::Brake, Calibration { min: 2, max: 200 });

        // No profile: definition defaults + device calibrations.
        let r = resolve(&def, None, &defaults);
        assert_eq!(r.len(), 2);
        assert!(r[&AxisId::Brake].invert, "definition default applied");
        assert_eq!(
            r[&AxisId::Throttle].calibration,
            Some(Calibration { min: 1, max: 100 })
        );

        // Profile with an override for throttle and no brake entry.
        let mut p = Profile::new("p", "acme");
        p.axes.insert(
            AxisId::Throttle,
            AxisOverride {
                calibration: Some(Calibration { min: 50, max: 60 }),
                ..Default::default()
            },
        );
        p.axes.insert(AxisId::Clutch, AxisOverride::default());
        let r = resolve(&def, Some(&p), &defaults);
        assert_eq!(
            r[&AxisId::Throttle].calibration,
            Some(Calibration { min: 50, max: 60 })
        );
        assert_eq!(
            r[&AxisId::Brake].calibration,
            Some(Calibration { min: 2, max: 200 })
        );
        assert!(!r.contains_key(&AxisId::Clutch), "undeclared axes ignored");

        // Review R16: a partial override keeps the definition defaults for
        // the fields it omits.
        p.axes.insert(
            AxisId::Brake,
            AxisOverride {
                invert: Some(false),
                ..Default::default()
            },
        );
        let r = resolve(&def, Some(&p), &defaults);
        assert!(!r[&AxisId::Brake].invert, "explicit override wins");
        assert_eq!(
            r[&AxisId::Brake].deadzone.lower,
            0.03,
            "omitted field inherited"
        );
        assert_eq!(
            r[&AxisId::Brake].calibration,
            Some(Calibration { min: 2, max: 200 })
        );

        // Nothing anywhere: None (engine uses native range).
        let r = resolve(&def, None, &DeviceCalibrations::default());
        assert_eq!(r[&AxisId::Throttle].calibration, None);
    }
}
