//! Declarative device definitions (`devices/*.toml`).

use std::collections::BTreeMap;

use openpedal_core::{AxisConfig, AxisId, ConfigError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::info::HidDeviceInfo;

/// Current device-definition schema version.
pub const SCHEMA_VERSION: u32 = 1;

/// Whether `id` is a valid device id: 1–64 characters of lowercase ASCII
/// letters, digits and `-`, not starting or ending with `-`.
///
/// The same grammar guards every file-system path built from a device id,
/// so ids can never contain drive prefixes, separators or `..` (review R21).
pub fn is_valid_device_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && !id.starts_with('-')
        && !id.ends_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Errors loading or validating a definition.
#[derive(Debug, Error)]
pub enum DefinitionError {
    /// TOML syntax or schema error.
    #[error("invalid device definition: {0}")]
    Parse(#[from] toml::de::Error),
    /// Unsupported schema version.
    #[error("unsupported device definition schema version {0} (supported: {SCHEMA_VERSION})")]
    SchemaVersion(u32),
    /// Semantic validation error.
    #[error("invalid device definition `{id}`: {reason}")]
    Invalid {
        /// Device id (may be empty).
        id: String,
        /// What is wrong.
        reason: String,
    },
    /// A default axis configuration is invalid.
    #[error("invalid default config for axis `{axis}` of `{id}`: {source}")]
    InvalidDefault {
        /// Device id.
        id: String,
        /// Axis.
        axis: AxisId,
        /// Underlying error.
        source: ConfigError,
    },
}

/// Whether a device can store configuration on board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OnDeviceSupport {
    /// Supported and implemented.
    Yes,
    /// Not supported by the hardware.
    No,
    /// Not investigated yet.
    #[default]
    Unknown,
}

/// One way the device can appear on the bus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceMatch {
    /// Free-text connection mode (e.g. `"t.rj12-usb-adapter"`).
    #[serde(default)]
    pub via: Option<String>,
    /// USB vendor id.
    pub vid: u16,
    /// USB product id.
    pub pid: u16,
    /// Required top-level usage page, if any.
    #[serde(default)]
    pub usage_page: Option<u16>,
    /// Required top-level usage, if any.
    #[serde(default)]
    pub usage: Option<u16>,
    /// Required USB interface number, if any.
    #[serde(default)]
    pub interface: Option<i32>,
}

impl DeviceMatch {
    /// Whether an enumerated device satisfies this rule.
    pub fn matches(&self, info: &HidDeviceInfo) -> bool {
        self.vid == info.vendor_id
            && self.pid == info.product_id
            && self.usage_page.is_none_or(|p| p == info.usage_page)
            && self.usage.is_none_or(|u| u == info.usage)
            && self
                .interface
                .is_none_or(|i| Some(i) == info.interface_number)
    }
}

/// How to locate one axis in the device's input reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxisDefinition {
    /// Logical axis id.
    pub id: AxisId,
    /// HID usage page (default Generic Desktop, 0x01).
    #[serde(default = "default_usage_page")]
    pub hid_usage_page: u16,
    /// HID usage (e.g. 0x32 = Z). Used when the report descriptor is available.
    #[serde(default)]
    pub hid_usage: Option<u16>,
    /// Explicit bit offset in the report payload (overrides the descriptor).
    #[serde(default)]
    pub offset_bits: Option<usize>,
    /// Explicit field size in bits (required with `offset_bits`).
    #[serde(default)]
    pub bits: Option<usize>,
    /// Report id for explicit layouts (default 0 = no report ids).
    #[serde(default)]
    pub report_id: Option<u8>,
    /// Whether the explicit field is signed.
    #[serde(default)]
    pub signed: bool,
    /// Explicit logical minimum (defaults from size/sign).
    #[serde(default)]
    pub logical_min: Option<i32>,
    /// Explicit logical maximum (defaults from size/sign).
    #[serde(default)]
    pub logical_max: Option<i32>,
}

fn default_usage_page() -> u16 {
    0x01
}

/// Static capability flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    /// On-device calibration support.
    #[serde(default)]
    pub on_device_calibration: OnDeviceSupport,
    /// Report rate in Hz, if known.
    #[serde(default)]
    pub polling_rate_hz: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceSection {
    id: String,
    name: String,
    vendor: String,
    #[serde(default = "default_driver")]
    driver: String,
    #[serde(rename = "match", default)]
    matches: Vec<DeviceMatch>,
    #[serde(default)]
    placeholder: bool,
}

fn default_driver() -> String {
    "generic-hid".to_owned()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDefinition {
    schema_version: u32,
    device: DeviceSection,
    #[serde(default)]
    axes: Vec<AxisDefinition>,
    #[serde(default)]
    capabilities: Capabilities,
    #[serde(default)]
    defaults: BTreeMap<AxisId, AxisConfig>,
}

/// A validated device definition.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceDefinition {
    /// Stable id, used as the profile key (e.g. `thrustmaster-t3pm`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Vendor name.
    pub vendor: String,
    /// Driver name (`generic-hid` or a custom driver).
    pub driver: String,
    /// Matching rules.
    pub matches: Vec<DeviceMatch>,
    /// Whether the matching values are unverified placeholders.
    pub placeholder: bool,
    /// Axis layout.
    pub axes: Vec<AxisDefinition>,
    /// Capabilities.
    pub capabilities: Capabilities,
    /// Default configuration per axis.
    pub defaults: BTreeMap<AxisId, AxisConfig>,
}

impl DeviceDefinition {
    /// Parses and validates a TOML definition.
    pub fn from_toml(text: &str) -> Result<Self, DefinitionError> {
        let raw: RawDefinition = toml::from_str(text)?;
        if raw.schema_version != SCHEMA_VERSION {
            return Err(DefinitionError::SchemaVersion(raw.schema_version));
        }
        let def = DeviceDefinition {
            id: raw.device.id,
            name: raw.device.name,
            vendor: raw.device.vendor,
            driver: raw.device.driver,
            matches: raw.device.matches,
            placeholder: raw.device.placeholder,
            axes: raw.axes,
            capabilities: raw.capabilities,
            defaults: raw.defaults,
        };
        def.validate()?;
        Ok(def)
    }

    fn invalid(&self, reason: impl Into<String>) -> DefinitionError {
        DefinitionError::Invalid {
            id: self.id.clone(),
            reason: reason.into(),
        }
    }

    /// Semantic validation (ids, axes, defaults).
    pub fn validate(&self) -> Result<(), DefinitionError> {
        if !is_valid_device_id(&self.id) {
            return Err(self.invalid(
                "id must be 1-64 lowercase ascii letters, digits or '-' (not at the ends)",
            ));
        }
        if self.name.trim().is_empty() {
            return Err(self.invalid("name must not be empty"));
        }
        if self.matches.is_empty() {
            return Err(self.invalid("at least one [[device.match]] is required"));
        }
        if self.axes.is_empty() {
            return Err(self.invalid("at least one [[axes]] entry is required"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for a in &self.axes {
            if !seen.insert(a.id) {
                return Err(self.invalid(format!("duplicate axis `{}`", a.id)));
            }
            match (a.offset_bits, a.bits) {
                (Some(_), None) | (None, Some(_)) => {
                    return Err(self.invalid(format!(
                        "axis `{}`: offset_bits and bits must be given together",
                        a.id
                    )));
                }
                (None, None) if a.hid_usage.is_none() => {
                    return Err(self.invalid(format!(
                        "axis `{}`: needs hid_usage or offset_bits+bits",
                        a.id
                    )));
                }
                _ => {}
            }
            if let Some(b) = a.bits
                && !(1..=32).contains(&b)
            {
                return Err(self.invalid(format!("axis `{}`: bits must be 1..=32", a.id)));
            }
            if let (Some(lo), Some(hi)) = (a.logical_min, a.logical_max)
                && lo >= hi
            {
                return Err(self.invalid(format!(
                    "axis `{}`: logical_min must be < logical_max",
                    a.id
                )));
            }
        }
        for (axis, cfg) in &self.defaults {
            if !seen.contains(axis) {
                return Err(self.invalid(format!("defaults for unknown axis `{axis}`")));
            }
            // Calibration is per physical unit; it belongs to the user's
            // device-default calibration, never to a model definition
            // (review R27).
            if cfg.calibration.is_some() {
                return Err(self.invalid(format!(
                    "defaults for axis `{axis}` must not contain a calibration"
                )));
            }
            cfg.validate()
                .map_err(|source| DefinitionError::InvalidDefault {
                    id: self.id.clone(),
                    axis: *axis,
                    source,
                })?;
        }
        Ok(())
    }

    /// Whether any matching rule accepts the device.
    pub fn matches(&self, info: &HidDeviceInfo) -> bool {
        self.matches.iter().any(|m| m.matches(info))
    }

    /// Default configuration for an axis (falls back to core defaults).
    pub fn default_config(&self, axis: AxisId) -> AxisConfig {
        self.defaults.get(&axis).cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
schema_version = 1
[device]
id = "acme-pedals"
name = "ACME Pedals"
vendor = "ACME"
[[device.match]]
vid = 0x1234
pid = 0x5678
[[axes]]
id = "throttle"
hid_usage = 0x32
"#;

    fn with(extra: &str) -> String {
        format!("{MINIMAL}{extra}")
    }

    #[test]
    fn parses_minimal_definition_with_defaults() {
        let d = DeviceDefinition::from_toml(MINIMAL).unwrap();
        assert_eq!(d.id, "acme-pedals");
        assert_eq!(d.driver, "generic-hid");
        assert!(!d.placeholder);
        assert_eq!(d.axes[0].hid_usage_page, 0x01);
        assert_eq!(
            d.capabilities.on_device_calibration,
            OnDeviceSupport::Unknown
        );
        assert_eq!(d.capabilities.polling_rate_hz, None);
        assert_eq!(d.default_config(AxisId::Throttle), AxisConfig::default());
    }

    #[test]
    fn parses_bundled_t3pm_definition() {
        let d =
            DeviceDefinition::from_toml(include_str!("../../../devices/thrustmaster-t3pm.toml"))
                .unwrap();
        assert_eq!(d.id, "thrustmaster-t3pm");
        assert_eq!(d.axes.len(), 3);
        assert!(!d.placeholder, "verified on hardware in M0");
        // Captured on a real T3PM ("T-Pedals"): throttle = Rz, brake = Z,
        // clutch = Slider, every axis inverted (1023 at rest).
        assert_eq!((d.matches[0].vid, d.matches[0].pid), (0x044F, 0xB678));
        assert_eq!(d.matches[0].usage, Some(0x05));
        let usage = |id| d.axes.iter().find(|a| a.id == id).unwrap().hid_usage;
        assert_eq!(usage(AxisId::Throttle), Some(0x35));
        assert_eq!(usage(AxisId::Brake), Some(0x32));
        assert_eq!(usage(AxisId::Clutch), Some(0x36));
        for axis in [AxisId::Throttle, AxisId::Brake, AxisId::Clutch] {
            assert!(d.default_config(axis).invert, "{axis:?}");
        }
        assert_eq!(d.capabilities.on_device_calibration, OnDeviceSupport::No);
        assert_eq!(d.capabilities.polling_rate_hz, Some(50));
    }

    #[test]
    fn rejects_schema_version() {
        let t = MINIMAL.replace("schema_version = 1", "schema_version = 2");
        assert!(matches!(
            DeviceDefinition::from_toml(&t),
            Err(DefinitionError::SchemaVersion(2))
        ));
    }

    #[test]
    fn rejects_unknown_fields_and_bad_enum() {
        assert!(DeviceDefinition::from_toml(&with("bogus = 1\n")).is_err());
        let t = with("[capabilities]\non_device_calibration = \"maybe\"\n");
        assert!(matches!(
            DeviceDefinition::from_toml(&t),
            Err(DefinitionError::Parse(_))
        ));
        let ok = with("[capabilities]\non_device_calibration = \"no\"\npolling_rate_hz = 500\n");
        let d = DeviceDefinition::from_toml(&ok).unwrap();
        assert_eq!(d.capabilities.on_device_calibration, OnDeviceSupport::No);
        assert_eq!(d.capabilities.polling_rate_hz, Some(500));
    }

    #[test]
    fn rejects_bad_ids_and_names() {
        let t = MINIMAL.replace("acme-pedals", "ACME Pedals");
        assert!(matches!(
            DeviceDefinition::from_toml(&t),
            Err(DefinitionError::Invalid { .. })
        ));
        let t = MINIMAL.replace("name = \"ACME Pedals\"", "name = \" \"");
        assert!(DeviceDefinition::from_toml(&t).is_err());
    }

    #[test]
    fn rejects_missing_matches_or_axes() {
        let no_match = MINIMAL.replace("[[device.match]]\nvid = 0x1234\npid = 0x5678\n", "");
        assert!(DeviceDefinition::from_toml(&no_match).is_err());
        let no_axes = MINIMAL.replace("[[axes]]\nid = \"throttle\"\nhid_usage = 0x32\n", "");
        assert!(DeviceDefinition::from_toml(&no_axes).is_err());
    }

    #[test]
    fn rejects_axis_layout_errors() {
        let dup = with("[[axes]]\nid = \"throttle\"\nhid_usage = 0x31\n");
        assert!(DeviceDefinition::from_toml(&dup).is_err());
        let half = with("[[axes]]\nid = \"brake\"\noffset_bits = 0\n");
        assert!(DeviceDefinition::from_toml(&half).is_err());
        let nothing = with("[[axes]]\nid = \"brake\"\n");
        assert!(DeviceDefinition::from_toml(&nothing).is_err());
        let big = with("[[axes]]\nid = \"brake\"\noffset_bits = 0\nbits = 40\n");
        assert!(DeviceDefinition::from_toml(&big).is_err());
        let range = with(
            "[[axes]]\nid = \"brake\"\noffset_bits = 0\nbits = 8\nlogical_min = 5\nlogical_max = 5\n",
        );
        assert!(DeviceDefinition::from_toml(&range).is_err());
        let ok = with("[[axes]]\nid = \"brake\"\noffset_bits = 16\nbits = 12\n");
        assert!(DeviceDefinition::from_toml(&ok).is_ok());
    }

    #[test]
    fn rejects_invalid_or_orphan_defaults() {
        let bad = with("[defaults.throttle]\ndeadzone = { lower = 0.6, upper = 0.6 }\n");
        assert!(matches!(
            DeviceDefinition::from_toml(&bad),
            Err(DefinitionError::InvalidDefault { .. })
        ));
        let calibrated = with("[defaults.throttle]\ncalibration = { min = 0, max = 10 }\n");
        assert!(matches!(
            DeviceDefinition::from_toml(&calibrated),
            Err(DefinitionError::Invalid { .. })
        ));
        let orphan = with("[defaults.clutch]\ninvert = true\n");
        assert!(DeviceDefinition::from_toml(&orphan).is_err());
        let good = with("[defaults.throttle]\ninvert = true\n");
        let d = DeviceDefinition::from_toml(&good).unwrap();
        assert!(d.default_config(AxisId::Throttle).invert);
    }

    #[test]
    fn device_id_grammar() {
        for ok in ["a", "thrustmaster-t3pm", "x1", &"a".repeat(64)] {
            assert!(is_valid_device_id(ok), "{ok}");
        }
        for bad in [
            "",
            "-a",
            "a-",
            "C:escape",
            "a/b",
            "a\\b",
            "..",
            "A",
            "a b",
            "aé",
            &"a".repeat(65),
        ] {
            assert!(!is_valid_device_id(bad), "{bad}");
        }
    }

    #[test]
    fn match_rules() {
        let m = DeviceMatch {
            via: None,
            vid: 1,
            pid: 2,
            usage_page: Some(0x01),
            usage: Some(0x04),
            interface: Some(0),
        };
        let mut info = HidDeviceInfo {
            vendor_id: 1,
            product_id: 2,
            usage_page: 0x01,
            usage: 0x04,
            interface_number: Some(0),
            ..Default::default()
        };
        assert!(m.matches(&info));
        info.usage = 0x05;
        assert!(!m.matches(&info));
        info.usage = 0x04;
        info.interface_number = None;
        assert!(!m.matches(&info));
        let loose = DeviceMatch {
            usage_page: None,
            usage: None,
            interface: None,
            ..m.clone()
        };
        assert!(loose.matches(&info));
        info.product_id = 3;
        assert!(!loose.matches(&info));
    }
}
