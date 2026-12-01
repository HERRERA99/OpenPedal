use std::sync::{Arc, Mutex, PoisonError};

use openpedal_core::AxisId;
use thiserror::Error;

/// Kind of output backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackendKind {
    /// Values are published through a virtual joystick.
    VirtualDevice,
    /// Values are written into the device itself.
    OnDevice,
    /// Values are not published (monitor only).
    Null,
}

/// Errors from output backends.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OutputError {
    /// The required driver is not installed (e.g. vJoy).
    #[error("{0} is not installed")]
    DriverMissing(&'static str),
    /// The driver is installed but disabled.
    #[error("{0} is installed but disabled")]
    DriverDisabled(&'static str),
    /// The virtual device is not configured.
    #[error("virtual device {0} is not configured")]
    DeviceMissing(u32),
    /// Another application owns the virtual device.
    #[error("virtual device {0} is in use by another application")]
    DeviceBusy(u32),
    /// The virtual device lacks an axis we need.
    #[error(
        "virtual device {device} has no axis for `{axis}`; enable it in the vJoy configuration"
    )]
    AxisMissing {
        /// vJoy device id.
        device: u32,
        /// Missing axis.
        axis: AxisId,
    },
    /// The virtual device lacks an axis a mixed output needs.
    #[error("virtual device {device} has no {axis} axis; enable it in the vJoy configuration")]
    UsageMissing {
        /// vJoy device id.
        device: u32,
        /// vJoy axis name (`X`, `Rx`).
        axis: &'static str,
    },
    /// The axis has no mapping in this backend.
    #[error("axis `{0}` cannot be mapped to an output axis")]
    Unmappable(AxisId),
    /// The backend is not open.
    #[error("output backend is not open")]
    NotOpen,
    /// The driver call failed.
    #[error("output driver call failed: {0}")]
    Driver(String),
}

/// Axes a backend must publish.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutputLayout {
    /// Axes in the order frames will contain them.
    pub axes: Vec<AxisId>,
}

/// A sink for processed axis values (`0.0..=1.0`).
pub trait OutputBackend: Send {
    /// What kind of backend this is.
    fn kind(&self) -> BackendKind;
    /// Prepares the backend for the given axes.
    fn open(&mut self, layout: &OutputLayout) -> Result<(), OutputError>;
    /// Publishes one frame of `(axis, value)` pairs.
    fn write(&mut self, frame: &[(AxisId, f32)]) -> Result<(), OutputError>;
    /// Releases resources. Safe to call more than once.
    fn close(&mut self);
}

/// Monitor-only backend: accepts and discards everything.
#[derive(Debug, Clone, Copy, Default)]
pub struct NullBackend;

impl OutputBackend for NullBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Null
    }
    fn open(&mut self, _layout: &OutputLayout) -> Result<(), OutputError> {
        Ok(())
    }
    fn write(&mut self, _frame: &[(AxisId, f32)]) -> Result<(), OutputError> {
        Ok(())
    }
    fn close(&mut self) {}
}

#[derive(Debug, Default)]
struct RecState {
    open: bool,
    opened: usize,
    closed: usize,
    frames: Vec<Vec<(AxisId, f32)>>,
    fail_open: Option<OutputError>,
    fail_write: Option<OutputError>,
}

/// Records every frame. Use [`RecordingBackend::handle`] to inspect it while
/// the backend is owned by an engine.
#[derive(Debug, Clone, Default)]
pub struct RecordingBackend {
    state: Arc<Mutex<RecState>>,
}

/// Inspection/fault-injection handle for a [`RecordingBackend`].
#[derive(Debug, Clone)]
pub struct RecordingHandle {
    state: Arc<Mutex<RecState>>,
}

impl RecordingBackend {
    /// Creates an empty recorder.
    pub fn new() -> Self {
        Self::default()
    }
    /// A handle sharing this recorder's state.
    pub fn handle(&self) -> RecordingHandle {
        RecordingHandle {
            state: self.state.clone(),
        }
    }
}

impl RecordingHandle {
    fn with<T>(&self, f: impl FnOnce(&mut RecState) -> T) -> T {
        f(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner))
    }
    /// All frames written so far.
    pub fn frames(&self) -> Vec<Vec<(AxisId, f32)>> {
        self.with(|s| s.frames.clone())
    }
    /// Whether the backend is currently open.
    pub fn is_open(&self) -> bool {
        self.with(|s| s.open)
    }
    /// `(open count, close count)`.
    pub fn open_close_counts(&self) -> (usize, usize) {
        self.with(|s| (s.opened, s.closed))
    }
    /// Makes the next `open` calls fail with `err`.
    pub fn fail_open(&self, err: Option<OutputError>) {
        self.with(|s| s.fail_open = err);
    }
    /// Makes the next `write` calls fail with `err`.
    pub fn fail_write(&self, err: Option<OutputError>) {
        self.with(|s| s.fail_write = err);
    }
}

impl OutputBackend for RecordingBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::VirtualDevice
    }
    fn open(&mut self, _layout: &OutputLayout) -> Result<(), OutputError> {
        self.handle().with(|s| {
            if let Some(e) = s.fail_open.clone() {
                return Err(e);
            }
            s.open = true;
            s.opened += 1;
            Ok(())
        })
    }
    fn write(&mut self, frame: &[(AxisId, f32)]) -> Result<(), OutputError> {
        self.handle().with(|s| {
            if !s.open {
                return Err(OutputError::NotOpen);
            }
            if let Some(e) = s.fail_write.clone() {
                return Err(e);
            }
            s.frames.push(frame.to_vec());
            Ok(())
        })
    }
    fn close(&mut self) {
        self.handle().with(|s| {
            if s.open {
                s.open = false;
                s.closed += 1;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_backend_accepts_everything() {
        let mut b = NullBackend;
        assert_eq!(b.kind(), BackendKind::Null);
        b.open(&OutputLayout::default()).unwrap();
        b.write(&[(AxisId::Brake, 0.5)]).unwrap();
        b.close();
        b.close();
    }

    #[test]
    fn recording_backend_lifecycle() {
        let mut b = RecordingBackend::new();
        let h = b.handle();
        assert_eq!(b.write(&[]), Err(OutputError::NotOpen));
        b.open(&OutputLayout {
            axes: vec![AxisId::Throttle],
        })
        .unwrap();
        assert!(h.is_open());
        b.write(&[(AxisId::Throttle, 0.25)]).unwrap();
        assert_eq!(h.frames(), vec![vec![(AxisId::Throttle, 0.25)]]);
        b.close();
        b.close();
        assert!(!h.is_open());
        assert_eq!(h.open_close_counts(), (1, 1));
        assert_eq!(b.kind(), BackendKind::VirtualDevice);
    }

    #[test]
    fn recording_backend_fault_injection() {
        let mut b = RecordingBackend::new();
        let h = b.handle();
        h.fail_open(Some(OutputError::DriverMissing("vJoy")));
        assert_eq!(
            b.open(&OutputLayout::default()),
            Err(OutputError::DriverMissing("vJoy"))
        );
        h.fail_open(None);
        b.open(&OutputLayout::default()).unwrap();
        h.fail_write(Some(OutputError::Driver("x".into())));
        assert!(b.write(&[]).is_err());
        h.fail_write(None);
        assert!(b.write(&[]).is_ok());
    }

    #[test]
    fn error_messages_are_helpful() {
        let e = OutputError::AxisMissing {
            device: 1,
            axis: AxisId::Clutch,
        };
        assert!(e.to_string().contains("clutch"));
        assert!(
            OutputError::DeviceBusy(2)
                .to_string()
                .contains("another application")
        );
    }
}
