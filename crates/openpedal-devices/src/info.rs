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
}
