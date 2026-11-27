//! The device registry: definitions known to OpenPedal and driver creation.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::definition::{DefinitionError, DeviceDefinition};
use crate::driver::{DeviceDriver, DriverError, GenericHidDriver};
use crate::info::HidDeviceInfo;

/// Definitions compiled into the binary: `(file name, contents)`.
pub const BUILTIN_DEFINITIONS: &[(&str, &str)] = &[
    (
        "thrustmaster-t3pm.toml",
        include_str!("../../../devices/thrustmaster-t3pm.toml"),
    ),
    (
        "openpedal-simulator.toml",
        include_str!("../../../devices/openpedal-simulator.toml"),
    ),
];

/// Registry errors.
#[derive(Debug, Error)]
pub enum RegistryError {
    /// A definition file failed to load.
    #[error("{path}: {source}")]
    Definition {
        /// File that failed.
        path: PathBuf,
        /// Cause.
        source: DefinitionError,
    },
    /// Directory or file I/O error.
    #[error("{path}: {source}")]
    Io {
        /// Path involved.
        path: PathBuf,
        /// Cause.
        source: std::io::Error,
    },
    /// The definition names a driver that does not exist.
    #[error("unknown driver `{0}`")]
    UnknownDriver(String),
    /// The driver could not be created.
    #[error(transparent)]
    Driver(#[from] DriverError),
}

/// Known device definitions.
#[derive(Debug, Clone, Default)]
pub struct DeviceRegistry {
    defs: Vec<DeviceDefinition>,
}

impl DeviceRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// A registry with all [`BUILTIN_DEFINITIONS`].
    ///
    /// # Panics
    /// Panics if a built-in definition is invalid. That is a build defect,
    /// and a unit test covers it.
    pub fn with_builtins() -> Self {
        let mut r = Self::new();
        for (name, text) in BUILTIN_DEFINITIONS {
            let def = DeviceDefinition::from_toml(text)
                .unwrap_or_else(|e| panic!("built-in definition {name} is invalid: {e}"));
            r.add(def);
        }
        r
    }

    /// Adds a definition. A definition with the same id replaces the
    /// existing one, so user files can override built-ins.
    pub fn add(&mut self, def: DeviceDefinition) {
        if let Some(existing) = self.defs.iter_mut().find(|d| d.id == def.id) {
            *existing = def;
        } else {
            self.defs.push(def);
        }
    }

    /// Loads every `*.toml` file in `dir` (non-recursive) and adds it.
    ///
    /// Returns one error per file that failed; valid files are still added.
    /// A missing directory is not an error.
    pub fn load_dir(&mut self, dir: &Path) -> Vec<RegistryError> {
        let mut errors = Vec::new();
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return errors,
            Err(source) => {
                errors.push(RegistryError::Io {
                    path: dir.to_owned(),
                    source,
                });
                return errors;
            }
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("toml"))
            })
            .collect();
        paths.sort();
        for path in paths {
            match std::fs::read_to_string(&path) {
                Ok(text) => match DeviceDefinition::from_toml(&text) {
                    Ok(def) => self.add(def),
                    Err(source) => errors.push(RegistryError::Definition { path, source }),
                },
                Err(source) => errors.push(RegistryError::Io { path, source }),
            }
        }
        errors
    }

    /// All definitions.
    pub fn definitions(&self) -> &[DeviceDefinition] {
        &self.defs
    }

    /// Looks a definition up by id.
    pub fn get(&self, id: &str) -> Option<&DeviceDefinition> {
        self.defs.iter().find(|d| d.id == id)
    }

    /// Finds the definition matching an enumerated device.
    pub fn find(&self, info: &HidDeviceInfo) -> Option<&DeviceDefinition> {
        self.defs.iter().find(|d| d.matches(info))
    }

    /// Creates the driver named by `def`.
    pub fn create_driver(
        def: &DeviceDefinition,
        report_descriptor: Option<&[u8]>,
    ) -> Result<Box<dyn DeviceDriver>, RegistryError> {
        match def.driver.as_str() {
            "generic-hid" => Ok(Box::new(GenericHidDriver::new(def, report_descriptor)?)),
            other => Err(RegistryError::UnknownDriver(other.to_owned())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptor::build_simple_axes_descriptor;

    const ACME: &str = r#"
schema_version = 1
[device]
id = "acme"
name = "ACME"
vendor = "ACME"
[[device.match]]
vid = 0x1111
pid = 0x2222
[[axes]]
id = "throttle"
hid_usage = 0x30
"#;

    fn tempdir() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "openpedal-registry-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn builtins_are_valid() {
        let r = DeviceRegistry::with_builtins();
        assert_eq!(r.definitions().len(), BUILTIN_DEFINITIONS.len());
        assert!(r.get("thrustmaster-t3pm").is_some());
        assert!(r.get("nope").is_none());
    }

    #[test]
    fn find_matches_vid_pid() {
        let mut r = DeviceRegistry::new();
        r.add(DeviceDefinition::from_toml(ACME).unwrap());
        let info = HidDeviceInfo {
            vendor_id: 0x1111,
            product_id: 0x2222,
            ..Default::default()
        };
        assert_eq!(r.find(&info).unwrap().id, "acme");
        let other = HidDeviceInfo {
            vendor_id: 0x1111,
            product_id: 0x9999,
            ..Default::default()
        };
        assert!(r.find(&other).is_none());
    }

    #[test]
    fn add_replaces_same_id() {
        let mut r = DeviceRegistry::new();
        r.add(DeviceDefinition::from_toml(ACME).unwrap());
        r.add(
            DeviceDefinition::from_toml(&ACME.replace("name = \"ACME\"", "name = \"New\""))
                .unwrap(),
        );
        assert_eq!(r.definitions().len(), 1);
        assert_eq!(r.get("acme").unwrap().name, "New");
    }

    #[test]
    fn load_dir_collects_valid_and_reports_invalid() {
        let dir = tempdir();
        std::fs::write(dir.join("a.toml"), ACME).unwrap();
        std::fs::write(dir.join("b.toml"), "not = [valid").unwrap();
        std::fs::write(dir.join("c.txt"), "ignored").unwrap();
        let mut r = DeviceRegistry::new();
        let errors = r.load_dir(&dir);
        assert_eq!(errors.len(), 1);
        assert!(matches!(errors[0], RegistryError::Definition { .. }));
        assert!(r.get("acme").is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn load_missing_dir_is_ok() {
        let mut r = DeviceRegistry::new();
        assert!(r.load_dir(Path::new("Z:/definitely/not/here")).is_empty());
    }

    #[test]
    fn create_driver_generic_and_unknown() {
        let def = DeviceDefinition::from_toml(ACME).unwrap();
        let desc = build_simple_axes_descriptor(&[0x30]);
        let drv = DeviceRegistry::create_driver(&def, Some(&desc)).unwrap();
        assert_eq!(drv.descriptor().id, "acme");
        let custom = DeviceDefinition::from_toml(
            &ACME.replace("vendor = \"ACME\"", "vendor = \"ACME\"\ndriver = \"magic\""),
        )
        .unwrap();
        assert!(matches!(
            DeviceRegistry::create_driver(&custom, Some(&desc)),
            Err(RegistryError::UnknownDriver(_))
        ));
        assert!(matches!(
            DeviceRegistry::create_driver(&def, None),
            Err(RegistryError::Driver(_))
        ));
    }
}
