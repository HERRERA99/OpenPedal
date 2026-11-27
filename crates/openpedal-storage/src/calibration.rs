//! Device-default calibrations and configuration resolution.

use std::collections::BTreeMap;
use std::path::Path;

use openpedal_core::{AxisConfig, AxisId, Calibration};
use openpedal_devices::DeviceDefinition;
use serde::{Deserialize, Serialize};

use crate::atomic::{self, write_atomic};
use crate::error::StorageError;
use crate::paths::Paths;
use crate::profile::{Profile, refuse_newer};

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

fn validate_all(axes: &BTreeMap<AxisId, Calibration>) -> Result<(), StorageError> {
    for (axis, cal) in axes {
        cal.validate().map_err(|source| StorageError::InvalidAxis {
            axis: *axis,
            source,
        })?;
    }
    Ok(())
}

impl DeviceCalibrations {
    /// Loads the device-default calibrations (empty if none saved yet).
    pub fn load(paths: &Paths, device_id: &str) -> Result<Self, StorageError> {
        Self::load_file(&paths.calibration_file(device_id)?)
    }

    /// Calibration of one physical unit (`unit` from
    /// `HidDeviceInfo::unit_key`). Until that unit has its own file, the
    /// model-wide file is used, so data saved before per-unit identity keeps
    /// working (review R42). Save with `save(paths, unit)`.
    pub fn load_for_unit(paths: &Paths, device_id: &str, unit: &str) -> Result<Self, StorageError> {
        if unit != device_id && paths.calibration_file(unit)?.exists() {
            return Self::load(paths, unit);
        }
        Self::load(paths, device_id)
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
        validate_all(&c.axes)?;
        Ok(c)
    }

    /// Saves atomically after validation. Refuses to overwrite a file
    /// written by a newer version (review R24).
    pub fn save(&self, paths: &Paths, device_id: &str) -> Result<(), StorageError> {
        validate_all(&self.axes)?;
        let path = paths.calibration_file(device_id)?;
        refuse_newer(&path, CALIBRATION_VERSION)?;
        let text = toml::to_string_pretty(self)?;
        write_atomic(&path, text.as_bytes())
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
/// range). Definitions cannot carry calibrations (review R27).
///
/// The profile must target `def` and only configure axes it has
/// ([`Profile::validate_for`], review R30), and every resolved configuration
/// is validated.
pub fn resolve(
    def: &DeviceDefinition,
    profile: Option<&Profile>,
    device_defaults: &DeviceCalibrations,
) -> Result<BTreeMap<AxisId, AxisConfig>, StorageError> {
    if let Some(p) = profile {
        p.validate_for(def)?;
    }
    let mut out = BTreeMap::new();
    for a in &def.axes {
        let base = def.default_config(a.id);
        let mut cfg = profile
            .and_then(|p| p.axes.get(&a.id))
            .map_or_else(|| base.clone(), |o| o.apply(&base));
        if cfg.calibration.is_none() {
            cfg.calibration = device_defaults.axes.get(&a.id).copied();
        }
        cfg.validate()
            .map_err(|source| StorageError::InvalidAxis { axis: a.id, source })?;
        out.insert(a.id, cfg);
    }
    Ok(out)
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
        let file = paths.calibration_file("acme").unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            "schema_version = 1\n[axes.brake]\nmin = 9\nmax = 1\n",
        )
        .unwrap();
        assert!(matches!(
            DeviceCalibrations::load(&paths, "acme"),
            Err(StorageError::InvalidAxis { .. })
        ));
        std::fs::write(&file, "schema_version = 7\n").unwrap();
        assert!(matches!(
            DeviceCalibrations::load(&paths, "acme"),
            Err(StorageError::ReadOnly { .. })
        ));
        std::fs::write(&file, "garbage = [").unwrap();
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
        let r = resolve(&def, None, &defaults).unwrap();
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
        let r = resolve(&def, Some(&p), &defaults).unwrap();
        assert_eq!(
            r[&AxisId::Throttle].calibration,
            Some(Calibration { min: 50, max: 60 })
        );
        assert_eq!(
            r[&AxisId::Brake].calibration,
            Some(Calibration { min: 2, max: 200 })
        );
        p.axes.insert(AxisId::Clutch, AxisOverride::default());
        assert!(matches!(
            resolve(&def, Some(&p), &defaults),
            Err(StorageError::UnknownAxis { .. })
        ));
        p.axes.remove(&AxisId::Clutch);
        let other = Profile::new("o", "other");
        assert!(matches!(
            resolve(&def, Some(&other), &defaults),
            Err(StorageError::DeviceMismatch { .. })
        ));

        // Review R16: a partial override keeps the definition defaults for
        // the fields it omits.
        p.axes.insert(
            AxisId::Brake,
            AxisOverride {
                invert: Some(false),
                ..Default::default()
            },
        );
        let r = resolve(&def, Some(&p), &defaults).unwrap();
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
        let r = resolve(&def, None, &DeviceCalibrations::default()).unwrap();
        assert_eq!(r[&AxisId::Throttle].calibration, None);
    }

    #[test]
    fn unit_calibration_falls_back_to_the_model_file() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        let mut model = DeviceCalibrations::default();
        model
            .axes
            .insert(AxisId::Brake, Calibration { min: 1, max: 900 });
        model.save(&paths, "t3pm").unwrap();
        let got = DeviceCalibrations::load_for_unit(&paths, "t3pm", "t3pm--sn1").unwrap();
        assert_eq!(got, model, "no unit file yet");
        let mut unit = DeviceCalibrations::default();
        unit.axes
            .insert(AxisId::Brake, Calibration { min: 5, max: 800 });
        unit.save(&paths, "t3pm--sn1").unwrap();
        assert_eq!(
            DeviceCalibrations::load_for_unit(&paths, "t3pm", "t3pm--sn1").unwrap(),
            unit
        );
        assert_eq!(
            DeviceCalibrations::load_for_unit(&paths, "t3pm", "t3pm--sn2").unwrap(),
            model,
            "other units are unaffected"
        );
        assert_eq!(
            DeviceCalibrations::load_for_unit(&paths, "t3pm", "t3pm").unwrap(),
            model
        );
    }
}
