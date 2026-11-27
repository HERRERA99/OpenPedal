//! Scripted HID backend for tests.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openpedal_devices::HidDeviceInfo;

use crate::backend::{HidBackend, HidError, HidReader};

/// One scripted result of `read_timeout`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadStep {
    /// Return this report.
    Report(Vec<u8>),
    /// Return `Ok(0)` (timeout).
    Timeout,
    /// Return this error.
    Error(HidError),
}

#[derive(Debug, Default)]
struct State {
    devices: Vec<HidDeviceInfo>,
    descriptors: HashMap<String, Vec<u8>>,
    features: HashMap<(String, u8), Vec<u8>>,
    scripts: HashMap<String, VecDeque<ReadStep>>,
    fail_enumerate: bool,
    fail_open: HashMap<String, HidError>,
    opens: HashMap<String, usize>,
}

/// A fully scriptable in-memory backend. Clones share state, so a test can
/// keep a handle and change devices while an engine uses another clone.
#[derive(Debug, Clone, Default)]
pub struct MockHidBackend {
    state: Arc<Mutex<State>>,
}

impl MockHidBackend {
    /// An empty backend.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Plugs a device in, with its report descriptor.
    pub fn add_device(&self, info: HidDeviceInfo, descriptor: Vec<u8>) {
        let mut s = self.lock();
        s.descriptors.insert(info.path.clone(), descriptor);
        s.devices.retain(|d| d.path != info.path);
        s.devices.push(info);
    }

    /// Unplugs a device. Readers of it start returning `Disconnected`.
    pub fn remove_device(&self, path: &str) {
        let mut s = self.lock();
        s.devices.retain(|d| d.path != path);
    }

    /// Appends scripted read results for a device path.
    pub fn push_reads(&self, path: &str, steps: impl IntoIterator<Item = ReadStep>) {
        self.lock()
            .scripts
            .entry(path.to_owned())
            .or_default()
            .extend(steps);
    }

    /// Sets the payload returned for feature report `id` of `path`.
    pub fn set_feature_report(&self, path: &str, id: u8, payload: Vec<u8>) {
        self.lock().features.insert((path.to_owned(), id), payload);
    }

    /// Makes `enumerate` fail (or succeed again).
    pub fn set_enumerate_failure(&self, fail: bool) {
        self.lock().fail_enumerate = fail;
    }

    /// Makes `open` of `path` fail with `err` (`None` to clear).
    pub fn set_open_failure(&self, path: &str, err: Option<HidError>) {
        let mut s = self.lock();
        match err {
            Some(e) => {
                s.fail_open.insert(path.to_owned(), e);
            }
            None => {
                s.fail_open.remove(path);
            }
        }
    }

    /// How many times `path` was opened successfully.
    pub fn open_count(&self, path: &str) -> usize {
        self.lock().opens.get(path).copied().unwrap_or(0)
    }

    /// Number of scripted reads not consumed yet.
    pub fn pending_reads(&self, path: &str) -> usize {
        self.lock().scripts.get(path).map_or(0, VecDeque::len)
    }
}

impl HidBackend for MockHidBackend {
    fn enumerate(&self) -> Result<Vec<HidDeviceInfo>, HidError> {
        let s = self.lock();
        if s.fail_enumerate {
            return Err(HidError::Backend("mock enumerate failure".into()));
        }
        Ok(s.devices.clone())
    }

    fn open(&self, info: &HidDeviceInfo) -> Result<Box<dyn HidReader>, HidError> {
        let mut s = self.lock();
        if let Some(e) = s.fail_open.get(&info.path) {
            return Err(e.clone());
        }
        if !s.devices.iter().any(|d| d.path == info.path) {
            return Err(HidError::NotFound(info.path.clone()));
        }
        *s.opens.entry(info.path.clone()).or_default() += 1;
        Ok(Box::new(MockReader {
            backend: self.clone(),
            path: info.path.clone(),
        }))
    }
}

struct MockReader {
    backend: MockHidBackend,
    path: String,
}

impl HidReader for MockReader {
    fn read_timeout(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, HidError> {
        let step = {
            let mut s = self.backend.lock();
            if !s.devices.iter().any(|d| d.path == self.path) {
                return Err(HidError::Disconnected);
            }
            s.scripts.get_mut(&self.path).and_then(VecDeque::pop_front)
        };
        match step {
            Some(ReadStep::Report(r)) => {
                let n = r.len().min(buf.len());
                buf[..n].copy_from_slice(&r[..n]);
                Ok(n)
            }
            Some(ReadStep::Error(e)) => Err(e),
            Some(ReadStep::Timeout) | None => {
                // Keep idle readers from spinning in tests.
                std::thread::sleep(std::time::Duration::from_millis(u64::from(
                    timeout_ms.min(2),
                )));
                Ok(0)
            }
        }
    }

    fn report_descriptor(&self) -> Result<Vec<u8>, HidError> {
        self.backend
            .lock()
            .descriptors
            .get(&self.path)
            .cloned()
            .ok_or(HidError::Unsupported("no descriptor"))
    }

    fn feature_report(&self, report_id: u8, len: usize) -> Result<Vec<u8>, HidError> {
        let s = self.backend.lock();
        let mut p = s
            .features
            .get(&(self.path.clone(), report_id))
            .cloned()
            .ok_or(HidError::Unsupported("no feature report"))?;
        p.truncate(len);
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(path: &str) -> HidDeviceInfo {
        HidDeviceInfo {
            path: path.into(),
            vendor_id: 1,
            product_id: 2,
            ..Default::default()
        }
    }

    #[test]
    fn add_enumerate_remove() {
        let m = MockHidBackend::new();
        assert!(m.enumerate().unwrap().is_empty());
        m.add_device(info("a"), vec![1, 2]);
        m.add_device(info("a"), vec![3]);
        assert_eq!(m.enumerate().unwrap().len(), 1, "re-adding replaces");
        m.remove_device("a");
        assert!(m.enumerate().unwrap().is_empty());
    }

    #[test]
    fn scripted_reads() {
        let m = MockHidBackend::new();
        m.add_device(info("a"), vec![9]);
        m.push_reads(
            "a",
            [
                ReadStep::Report(vec![1, 2, 3]),
                ReadStep::Timeout,
                ReadStep::Error(HidError::Backend("x".into())),
            ],
        );
        let mut r = m.open(&info("a")).unwrap();
        assert_eq!(r.report_descriptor().unwrap(), vec![9]);
        let mut buf = [0u8; 2];
        assert_eq!(
            r.read_timeout(&mut buf, 5).unwrap(),
            2,
            "truncated to buffer"
        );
        assert_eq!(buf, [1, 2]);
        assert_eq!(r.read_timeout(&mut buf, 5).unwrap(), 0);
        assert!(r.read_timeout(&mut buf, 5).is_err());
        assert_eq!(
            r.read_timeout(&mut buf, 5).unwrap(),
            0,
            "exhausted = timeout"
        );
        assert_eq!(m.pending_reads("a"), 0);
        assert_eq!(m.open_count("a"), 1);
    }

    #[test]
    fn disconnect_and_failures() {
        let m = MockHidBackend::new();
        m.add_device(info("a"), vec![]);
        let mut r = m.open(&info("a")).unwrap();
        m.remove_device("a");
        assert_eq!(r.read_timeout(&mut [0; 4], 1), Err(HidError::Disconnected));
        assert!(matches!(m.open(&info("a")), Err(HidError::NotFound(_))));
        m.add_device(info("b"), vec![]);
        m.set_open_failure("b", Some(HidError::Backend("busy".into())));
        assert!(m.open(&info("b")).is_err());
        m.set_open_failure("b", None);
        assert!(m.open(&info("b")).is_ok());
        m.set_enumerate_failure(true);
        assert!(m.enumerate().is_err());
        m.set_enumerate_failure(false);
        assert_eq!(m.enumerate().unwrap().len(), 1);
    }

    #[test]
    fn missing_descriptor_is_unsupported() {
        let m = MockHidBackend::new();
        m.add_device(info("a"), vec![]);
        let r = m.open(&info("a")).unwrap();
        assert_eq!(r.report_descriptor().unwrap(), Vec::<u8>::new());
        m.lock().descriptors.clear();
        assert!(matches!(
            r.report_descriptor(),
            Err(HidError::Unsupported(_))
        ));
    }
}
