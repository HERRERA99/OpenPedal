//! The real HID backend, built on `hidapi` (Windows-native implementation).

use std::ffi::CString;
use std::sync::Mutex;

use hidapi::{HidApi, HidDevice};
use openpedal_devices::HidDeviceInfo;

use crate::backend::{HidBackend, HidError, HidReader};

/// Maximum report descriptor size defined by the HID specification.
const MAX_DESCRIPTOR: usize = 4096;

/// HID backend over the OS HID stack.
pub struct HidApiBackend {
    api: Mutex<HidApi>,
}

impl std::fmt::Debug for HidApiBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HidApiBackend").finish_non_exhaustive()
    }
}

impl HidApiBackend {
    /// Initializes the HID library.
    pub fn new() -> Result<Self, HidError> {
        let api = HidApi::new().map_err(|e| HidError::Backend(e.to_string()))?;
        Ok(Self {
            api: Mutex::new(api),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HidApi> {
        // A poisoned lock only means another thread panicked while holding
        // it; the HidApi handle itself is still valid.
        self.api
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

impl HidBackend for HidApiBackend {
    fn enumerate(&self) -> Result<Vec<HidDeviceInfo>, HidError> {
        let mut api = self.lock();
        api.refresh_devices()
            .map_err(|e| HidError::Backend(e.to_string()))?;
        Ok(api
            .device_list()
            .map(|d| HidDeviceInfo {
                path: d.path().to_string_lossy().into_owned(),
                vendor_id: d.vendor_id(),
                product_id: d.product_id(),
                usage_page: d.usage_page(),
                usage: d.usage(),
                interface_number: Some(d.interface_number()).filter(|&n| n >= 0),
                manufacturer: non_empty(d.manufacturer_string()),
                product: non_empty(d.product_string()),
                serial_number: non_empty(d.serial_number()),
            })
            .collect())
    }

    fn open(&self, info: &HidDeviceInfo) -> Result<Box<dyn HidReader>, HidError> {
        let path =
            CString::new(info.path.clone()).map_err(|_| HidError::NotFound(info.path.clone()))?;
        let api = self.lock();
        let device = api
            .open_path(&path)
            .map_err(|e| HidError::Backend(e.to_string()))?;
        Ok(Box::new(HidApiReader { device }))
    }
}

struct HidApiReader {
    device: HidDevice,
}

impl HidReader for HidApiReader {
    fn read_timeout(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, HidError> {
        let timeout = i32::try_from(timeout_ms).unwrap_or(i32::MAX);
        self.device
            .read_timeout(buf, timeout)
            .map_err(|e| HidError::Backend(e.to_string()))
    }

    fn report_descriptor(&self) -> Result<Vec<u8>, HidError> {
        let mut buf = vec![0u8; MAX_DESCRIPTOR];
        let n = self
            .device
            .get_report_descriptor(&mut buf)
            .map_err(|e| HidError::Backend(e.to_string()))?;
        buf.truncate(n);
        Ok(buf)
    }

    fn feature_report(&self, report_id: u8, len: usize) -> Result<Vec<u8>, HidError> {
        // hidapi wants the report id in byte 0 and returns it there.
        let mut buf = vec![0u8; len.saturating_add(1).min(4096)];
        buf[0] = report_id;
        let n = self
            .device
            .get_feature_report(&mut buf)
            .map_err(|e| HidError::Backend(e.to_string()))?;
        buf.truncate(n);
        Ok(feature_payload(buf))
    }
}

/// Strips the leading report-id byte that hidapi includes in feature
/// reports (also for devices without report ids, where it is 0).
fn feature_payload(mut buf: Vec<u8>) -> Vec<u8> {
    if buf.is_empty() {
        return buf;
    }
    buf.remove(0);
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_empty_trims_and_filters() {
        assert_eq!(non_empty(Some("  x ")), Some("x".to_owned()));
        assert_eq!(non_empty(Some("   ")), None);
        assert_eq!(non_empty(None), None);
    }

    /// Talks to the real OS HID stack; it must succeed on any Windows machine
    /// (even with no game controllers attached).
    #[test]
    fn enumerates_real_devices_without_error() {
        let backend = HidApiBackend::new().expect("hidapi init");
        let list = backend.enumerate().expect("enumerate");
        for d in &list {
            assert!(!d.path.is_empty());
        }
    }

    #[test]
    fn opening_a_bogus_path_fails_cleanly() {
        let backend = HidApiBackend::new().unwrap();
        let info = HidDeviceInfo {
            path: r"\\?\hid#nope#0#{4d1e55b2-f16f-11cf-88cb-001111000030}".into(),
            ..Default::default()
        };
        assert!(backend.open(&info).is_err());
        let nul = HidDeviceInfo {
            path: "a\0b".into(),
            ..Default::default()
        };
        assert!(matches!(backend.open(&nul), Err(HidError::NotFound(_))));
    }

    #[test]
    fn feature_payload_drops_the_report_id_byte() {
        assert_eq!(feature_payload(vec![0, 1, 2]), vec![1, 2]);
        assert_eq!(feature_payload(vec![7]), Vec::<u8>::new());
        assert_eq!(feature_payload(Vec::new()), Vec::<u8>::new());
    }
}
