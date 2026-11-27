use serde::{Deserialize, Serialize};

/// Information about one HID interface, as reported by enumeration.
///
/// `path` uniquely identifies the interface while it stays connected.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct HidDeviceInfo {
    /// OS-specific device path (unique per interface).
    pub path: String,
    /// USB vendor id.
    pub vendor_id: u16,
    /// USB product id.
    pub product_id: u16,
    /// Top-level collection usage page.
    pub usage_page: u16,
    /// Top-level collection usage.
    pub usage: u16,
    /// USB interface number, if known.
    pub interface_number: Option<i32>,
    /// Manufacturer string, if available.
    pub manufacturer: Option<String>,
    /// Product string, if available.
    pub product: Option<String>,
    /// Serial number string, if available.
    pub serial_number: Option<String>,
}

impl HidDeviceInfo {
    /// Key of this physical unit for per-unit state such as calibration
    /// (review R42): `<device_id>--<serial>` when the device reports a
    /// usable USB serial, otherwise just `device_id` (all units of the model
    /// share it). The serial is lower-cased and reduced to `[a-z0-9]`, and
    /// the key stays a valid device id (at most 64 characters).
    pub fn unit_key(&self, device_id: &str) -> String {
        let serial: String = self
            .serial_number
            .as_deref()
            .unwrap_or("")
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let room = 64usize.saturating_sub(device_id.len() + 2);
        if serial.is_empty() || room == 0 {
            return device_id.to_owned();
        }
        let tail: String = serial
            .chars()
            .rev()
            .take(room)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("{device_id}--{tail}")
    }

    /// Human-readable name: product string, or `VID:PID` if missing.
    pub fn display_name(&self) -> String {
        match self.product.as_deref().map(str::trim) {
            Some(p) if !p.is_empty() => p.to_owned(),
            _ => format!("{:04X}:{:04X}", self.vendor_id, self.product_id),
        }
    }

    /// Whether this is a Generic Desktop joystick/gamepad/multi-axis
    /// controller (usage page 0x01, usages 0x04, 0x05 or 0x08).
    pub fn is_game_controller(&self) -> bool {
        self.usage_page == 0x01 && matches!(self.usage, 0x04 | 0x05 | 0x08)
    }

    /// Whether this is the vJoy virtual joystick (`1234:BEAD`), i.e.
    /// OpenPedal's own output, which must not be listed as a pedal.
    pub fn is_vjoy(&self) -> bool {
        self.vendor_id == 0x1234 && self.product_id == 0xBEAD
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_name_prefers_product() {
        let mut i = HidDeviceInfo {
            vendor_id: 0x044F,
            product_id: 0xB10A,
            product: Some("  T3PM  ".into()),
            ..Default::default()
        };
        assert_eq!(i.display_name(), "T3PM");
        i.product = Some("   ".into());
        assert_eq!(i.display_name(), "044F:B10A");
        i.product = None;
        assert_eq!(i.display_name(), "044F:B10A");
    }

    #[test]
    fn game_controller_detection() {
        let mut i = HidDeviceInfo {
            usage_page: 0x01,
            usage: 0x04,
            ..Default::default()
        };
        assert!(i.is_game_controller());
        i.usage = 0x05;
        assert!(i.is_game_controller());
        i.usage = 0x08;
        assert!(i.is_game_controller());
        i.usage = 0x06; // keyboard
        assert!(!i.is_game_controller());
        i.usage_page = 0x0C;
        i.usage = 0x04;
        assert!(!i.is_game_controller());
    }

    #[test]
    fn unit_key_uses_a_sanitized_serial() {
        let mut i = HidDeviceInfo::default();
        assert_eq!(i.unit_key("t3pm"), "t3pm");
        i.serial_number = Some("  ".into());
        assert_eq!(i.unit_key("t3pm"), "t3pm", "blank serial");
        i.serial_number = Some("AB-12 cd/9".into());
        assert_eq!(i.unit_key("t3pm"), "t3pm--ab12cd9");
        assert!(crate::is_valid_device_id(&i.unit_key("t3pm")));
        // Long serials keep their (more distinctive) end and fit in 64.
        i.serial_number = Some("X".repeat(100) + "END1");
        let k = i.unit_key("thrustmaster-t3pm");
        assert_eq!(k.len(), 64);
        assert!(k.ends_with("end1"));
        assert!(crate::is_valid_device_id(&k));
        // No room left for a serial.
        let long_id = "a".repeat(63);
        assert_eq!(i.unit_key(&long_id), long_id);
    }

    #[test]
    fn recognizes_vjoy() {
        let mut i = HidDeviceInfo {
            vendor_id: 0x1234,
            product_id: 0xBEAD,
            usage_page: 1,
            usage: 4,
            ..Default::default()
        };
        assert!(i.is_vjoy() && i.is_game_controller());
        i.product_id = 0xBEAE;
        assert!(!i.is_vjoy());
    }
}
