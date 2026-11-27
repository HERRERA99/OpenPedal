use openpedal_devices::HidDeviceInfo;
use thiserror::Error;

/// HID errors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HidError {
    /// The device is gone (unplugged).
    #[error("device disconnected")]
    Disconnected,
    /// The device path is not (or no longer) present.
    #[error("device not found: {0}")]
    NotFound(String),
    /// The OS or the HID library reported an error.
    #[error("HID error: {0}")]
    Backend(String),
    /// The backend cannot provide this information.
    #[error("not supported: {0}")]
    Unsupported(&'static str),
}

/// Something that can list and open HID devices.
pub trait HidBackend: Send + Sync {
    /// Lists HID interfaces currently present.
    ///
    /// An `Err` means the list is unknown, which is not the same as empty:
    /// callers must keep their previous snapshot.
    fn enumerate(&self) -> Result<Vec<HidDeviceInfo>, HidError>;

    /// Opens a device for reading.
    fn open(&self, info: &HidDeviceInfo) -> Result<Box<dyn HidReader>, HidError>;
}

/// An open HID device.
pub trait HidReader: Send {
    /// Reads one input report into `buf`, waiting at most `timeout_ms`.
    ///
    /// Returns the report length, or `Ok(0)` on timeout.
    fn read_timeout(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, HidError>;

    /// The device's HID report descriptor, if the OS can provide it.
    fn report_descriptor(&self) -> Result<Vec<u8>, HidError>;

    /// Reads feature report `report_id` (`0` when the device uses no report
    /// ids) and returns its payload, without the report-id byte. `len` is
    /// the payload size from the descriptor.
    ///
    /// This is a GET_FEATURE request only. OpenPedal never sends SET_FEATURE
    /// or output reports to a device (ADR-0004: on-device writes need M0
    /// evidence and explicit user consent).
    fn feature_report(&self, report_id: u8, len: usize) -> Result<Vec<u8>, HidError> {
        let _ = (report_id, len);
        Err(HidError::Unsupported("feature reports"))
    }
}
