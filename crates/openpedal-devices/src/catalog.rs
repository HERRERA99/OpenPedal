//! The catalogue of known USB pedal sets (`devices/catalog.toml`).
//!
//! It only maps USB ids to a vendor and product name. Axis layouts are not
//! known for these devices; the app's pedal setup learns them (see
//! [`crate::learn`]).

use serde::Deserialize;

use crate::info::HidDeviceInfo;

/// The catalogue file compiled into the binary.
pub const CATALOG_TOML: &str = include_str!("../../../devices/catalog.toml");

/// One known pedal set.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownPedals {
    /// Manufacturer.
    pub vendor: String,
    /// Product name shown to the user.
    pub name: String,
    /// USB vendor id.
    pub vid: u16,
    /// USB product id.
    pub pid: u16,
    /// Where the ids come from.
    pub source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCatalog {
    schema_version: u32,
    #[serde(default)]
    pedals: Vec<KnownPedals>,
}

/// Known pedal sets, looked up by USB id.
#[derive(Debug, Clone, Default)]
pub struct PedalCatalog {
    entries: Vec<KnownPedals>,
}

impl PedalCatalog {
    /// Parses a catalogue file.
    pub fn from_toml(text: &str) -> Result<Self, String> {
        let raw: RawCatalog = toml::from_str(text).map_err(|e| e.to_string())?;
        if raw.schema_version != 1 {
            return Err(format!(
                "unsupported catalogue schema version {}",
                raw.schema_version
            ));
        }
        for (i, a) in raw.pedals.iter().enumerate() {
            if a.name.trim().is_empty() || a.vendor.trim().is_empty() {
                return Err(format!("entry {i}: vendor and name are required"));
            }
            if raw.pedals[..i]
                .iter()
                .any(|b| b.vid == a.vid && b.pid == a.pid)
            {
                return Err(format!("{:04X}:{:04X} is listed twice", a.vid, a.pid));
            }
        }
        Ok(Self {
            entries: raw.pedals,
        })
    }

    /// The catalogue compiled into the binary.
    ///
    /// # Panics
    /// Panics if the built-in file is invalid (a build defect covered by a
    /// unit test).
    pub fn builtin() -> Self {
        Self::from_toml(CATALOG_TOML)
            .unwrap_or_else(|e| panic!("devices/catalog.toml is invalid: {e}"))
    }

    /// All entries, in file order.
    pub fn entries(&self) -> &[KnownPedals] {
        &self.entries
    }

    /// The entry for a USB id, if known.
    pub fn lookup(&self, vid: u16, pid: u16) -> Option<&KnownPedals> {
        self.entries.iter().find(|e| e.vid == vid && e.pid == pid)
    }

    /// The entry for an enumerated device, if known.
    pub fn find(&self, info: &HidDeviceInfo) -> Option<&KnownPedals> {
        self.lookup(info.vendor_id, info.product_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::DeviceRegistry;

    #[test]
    fn builtin_catalogue_is_valid_and_not_empty() {
        let c = PedalCatalog::builtin();
        assert!(c.entries().len() >= 20);
        let csl = c.lookup(0x0EB7, 0x6205).expect("Fanatec CSL Pedals");
        assert_eq!(csl.vendor, "Fanatec");
        assert!(c.lookup(0x0000, 0x0000).is_none());
    }

    #[test]
    fn catalogue_does_not_shadow_builtin_definitions() {
        let c = PedalCatalog::builtin();
        let r = DeviceRegistry::with_builtins();
        for e in c.entries() {
            let info = HidDeviceInfo {
                vendor_id: e.vid,
                product_id: e.pid,
                usage_page: 0x01,
                usage: 0x04,
                ..Default::default()
            };
            assert!(
                r.find(&info).is_none(),
                "{} has a built-in definition",
                e.name
            );
        }
    }

    #[test]
    fn duplicates_and_bad_entries_are_rejected() {
        let one = "[[pedals]]\nvendor = \"A\"\nname = \"A\"\nvid = 1\npid = 2\nsource = \"x\"\n";
        let dup = format!("schema_version = 1\n{one}{one}");
        assert!(PedalCatalog::from_toml(&dup).unwrap_err().contains("twice"));
        let empty_name = "schema_version = 1\n[[pedals]]\nvendor = \"A\"\nname = \" \"\nvid = 1\npid = 2\nsource = \"x\"\n";
        assert!(PedalCatalog::from_toml(empty_name).is_err());
        assert!(PedalCatalog::from_toml("schema_version = 2").is_err());
        assert!(
            PedalCatalog::from_toml("schema_version = 1")
                .unwrap()
                .entries()
                .is_empty()
        );
    }

    #[test]
    fn find_uses_vid_and_pid() {
        let c = PedalCatalog::builtin();
        let info = HidDeviceInfo {
            vendor_id: 0x30B7,
            product_id: 0x1001,
            ..Default::default()
        };
        assert_eq!(c.find(&info).unwrap().name, "Heusinkveld Sprint Pedals");
    }
}
