//! Telemetry published by device sessions for the UI.

use std::sync::{Mutex, PoisonError, TryLockError};

use openpedal_core::AxisId;
use openpedal_output::BackendKind;

use crate::latency::LatencyStats;
use crate::session::SessionState;

/// Live values of one axis.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AxisTelemetry {
    /// Axis id.
    pub id: Option<AxisId>,
    /// Raw device value (`None` until first seen).
    pub raw: Option<i32>,
    /// After calibration/invert (`0..=1`).
    pub calibrated: f32,
    /// Curve input after dead zones (`0..=1`).
    pub curve_input: f32,
    /// Final output (`0..=1`).
    pub output: f32,
}

/// Live calibration progress of one axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalibrationProgress {
    /// Axis.
    pub axis: AxisId,
    /// Smallest and largest raw value seen.
    pub extremes: Option<(i32, i32)>,
    /// Progress towards the minimum travel (`0..=1`).
    pub progress: f32,
}

/// Snapshot of one device session.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceTelemetry {
    /// HID path (session key).
    pub path: String,
    /// Device definition id.
    pub device_id: String,
    /// Physical unit key ([`HidDeviceInfo::unit_key`]); equals `device_id`
    /// when the device has no serial.
    ///
    /// [`HidDeviceInfo::unit_key`]: openpedal_devices::HidDeviceInfo::unit_key
    pub unit: String,
    /// Display name.
    pub name: String,
    /// Session state.
    pub state: SessionState,
    /// Per-axis values, in definition order.
    pub axes: Vec<AxisTelemetry>,
    /// Processing latency.
    pub latency: LatencyStats,
    /// Active output backend.
    pub backend: BackendKind,
    /// Calibration progress while calibrating.
    pub calibration: Vec<CalibrationProgress>,
    /// Reports processed since the session started.
    pub reports: u64,
    /// Last error, if any.
    pub error: Option<String>,
    /// Whether the device definition holds unverified placeholder values.
    pub placeholder: bool,
}

/// A single-value mailbox: writers replace, readers copy.
///
/// The real-time thread publishes with [`LatestSlot::try_publish`], which
/// never blocks: if the UI happens to be reading, that update is skipped
/// and the next one goes through.
#[derive(Debug, Default)]
pub struct LatestSlot<T> {
    value: Mutex<Option<T>>,
}

impl<T: Clone> LatestSlot<T> {
    /// Empty slot.
    pub fn new() -> Self {
        Self {
            value: Mutex::new(None),
        }
    }

    /// Publishes without blocking. Returns `false` if skipped.
    pub fn try_publish(&self, v: T) -> bool {
        match self.value.try_lock() {
            Ok(mut g) => {
                *g = Some(v);
                true
            }
            Err(TryLockError::Poisoned(p)) => {
                *p.into_inner() = Some(v);
                true
            }
            Err(TryLockError::WouldBlock) => false,
        }
    }

    /// Publishes, waiting for the lock (for non-real-time callers).
    pub fn publish(&self, v: T) {
        *self.value.lock().unwrap_or_else(PoisonError::into_inner) = Some(v);
    }

    /// Latest value, if any.
    pub fn get(&self) -> Option<T> {
        self.value
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn publish_and_get() {
        let s = LatestSlot::new();
        assert_eq!(s.get(), None::<i32>);
        assert!(s.try_publish(1));
        s.publish(2);
        assert_eq!(s.get(), Some(2));
    }

    #[test]
    fn try_publish_skips_when_locked() {
        let s = Arc::new(LatestSlot::new());
        s.publish(1);
        let guard = s.value.lock().unwrap();
        assert!(!s.try_publish(5));
        drop(guard);
        assert_eq!(s.get(), Some(1));
        assert!(s.try_publish(5));
        assert_eq!(s.get(), Some(5));
    }

    #[test]
    fn concurrent_readers_and_writer() {
        let s = Arc::new(LatestSlot::new());
        let w = {
            let s = s.clone();
            std::thread::spawn(move || {
                for i in 0..10_000 {
                    s.try_publish(i);
                }
                s.publish(-1);
            })
        };
        for _ in 0..1000 {
            let _ = s.get();
        }
        w.join().unwrap();
        assert_eq!(s.get(), Some(-1));
    }
}
