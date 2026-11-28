//! Raw axis reading for the pedal setup.
//!
//! An [`AxisProbe`] opens a device that has no definition yet, finds its
//! pedal-capable axes in the report descriptor
//! ([`openpedal_devices::learn::candidate_axes`]) and publishes their latest
//! raw values from a background thread. It never writes to the device and
//! stops when dropped.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use openpedal_devices::descriptor::{Field, parse};
use openpedal_devices::learn::{candidate_axes, normalize};
use openpedal_devices::{HidDeviceInfo, bits};
use openpedal_hid::{HidBackend, HidError};

use crate::telemetry::LatestSlot;

const READ_TIMEOUT_MS: u32 = 50;
const MAX_REPORT: usize = 4096;

/// Why a probe could not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProbeError {
    /// The device could not be opened.
    #[error("cannot open the device: {0}")]
    Open(HidError),
    /// Windows did not provide the HID report descriptor.
    #[error("the device does not describe its reports: {0}")]
    NoDescriptor(String),
    /// The descriptor has no axis that could be a pedal.
    #[error("no pedal axes found on this device")]
    NoAxes,
}

/// Latest values seen by a probe.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProbeSnapshot {
    /// Raw value of each candidate axis (`None` until the first report).
    pub values: Vec<Option<i32>>,
    /// Number of reports read.
    pub reports: u64,
    /// Set when reading failed (the device was unplugged, for example).
    pub error: Option<String>,
}

/// Reads the candidate axes of one device in the background.
pub struct AxisProbe {
    axes: Vec<Field>,
    slot: Arc<LatestSlot<ProbeSnapshot>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for AxisProbe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AxisProbe")
            .field("axes", &self.axes.len())
            .finish_non_exhaustive()
    }
}

/// Decodes the candidate axes present in one raw report into `values`.
pub fn decode_into(
    axes: &[Field],
    uses_report_ids: bool,
    report: &[u8],
    values: &mut [Option<i32>],
) {
    let (id, payload) = match (uses_report_ids, report.split_first()) {
        (true, Some((&id, rest))) => (id, rest),
        (true, None) => return,
        (false, _) => (0, report),
    };
    for (f, v) in axes.iter().zip(values.iter_mut()) {
        if f.report_id != id {
            continue;
        }
        if let Some(x) = bits::extract(payload, f.bit_offset, f.bit_size, f.is_signed()) {
            *v = Some(x);
        }
    }
}

impl AxisProbe {
    /// Opens `info` and starts reading.
    pub fn start(hid: &dyn HidBackend, info: &HidDeviceInfo) -> Result<Self, ProbeError> {
        let mut reader = hid.open(info).map_err(ProbeError::Open)?;
        let desc = reader
            .report_descriptor()
            .map_err(|e| ProbeError::NoDescriptor(e.to_string()))?;
        let layout = parse(&desc).map_err(|e| ProbeError::NoDescriptor(e.to_string()))?;
        let axes = candidate_axes(&layout);
        if axes.is_empty() {
            return Err(ProbeError::NoAxes);
        }
        let slot = Arc::new(LatestSlot::new());
        slot.publish(ProbeSnapshot {
            values: vec![None; axes.len()],
            ..ProbeSnapshot::default()
        });
        let stop = Arc::new(AtomicBool::new(false));
        let handle = {
            let (axes, slot, stop) = (axes.clone(), slot.clone(), stop.clone());
            let ids = layout.uses_report_ids;
            std::thread::Builder::new()
                .name("openpedal-axis-probe".into())
                .spawn(move || {
                    let mut snap = ProbeSnapshot {
                        values: vec![None; axes.len()],
                        ..ProbeSnapshot::default()
                    };
                    let mut buf = vec![0u8; MAX_REPORT];
                    while !stop.load(Ordering::Relaxed) {
                        match reader.read_timeout(&mut buf, READ_TIMEOUT_MS) {
                            Ok(0) => {}
                            Ok(len) => {
                                decode_into(&axes, ids, &buf[..len], &mut snap.values);
                                snap.reports += 1;
                                slot.publish(snap.clone());
                            }
                            Err(e) => {
                                snap.error = Some(e.to_string());
                                slot.publish(snap);
                                return;
                            }
                        }
                    }
                })
                .expect("spawn probe thread")
        };
        Ok(Self {
            axes,
            slot,
            stop,
            handle: Some(handle),
        })
    }

    /// The candidate axes, in descriptor order.
    pub fn axes(&self) -> &[Field] {
        &self.axes
    }

    /// Latest raw values.
    pub fn snapshot(&self) -> ProbeSnapshot {
        self.slot.get().unwrap_or_default()
    }

    /// Latest values mapped to `0..=1` (see [`normalize`]).
    pub fn normalized(&self) -> Vec<Option<f32>> {
        let snap = self.snapshot();
        self.axes
            .iter()
            .zip(snap.values)
            .map(|(f, v)| v.map(|v| normalize(f, v)))
            .collect()
    }
}

impl Drop for AxisProbe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use openpedal_devices::descriptor::build_simple_axes_descriptor;
    use openpedal_hid::{MockHidBackend, ReadStep};

    use super::*;

    fn info() -> HidDeviceInfo {
        HidDeviceInfo {
            path: "pedals".into(),
            vendor_id: 0x0EB7,
            product_id: 0x6205,
            usage_page: 1,
            usage: 4,
            ..Default::default()
        }
    }

    fn wait_for(cond: impl Fn() -> bool) {
        let t = Instant::now();
        while !cond() {
            assert!(t.elapsed() < Duration::from_secs(5), "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn reads_every_candidate_axis() {
        let m = MockHidBackend::new();
        m.add_device(info(), build_simple_axes_descriptor(&[0x32, 0x35]));
        let p = AxisProbe::start(&m, &info()).unwrap();
        assert_eq!(p.axes().len(), 2);
        assert_eq!(p.normalized(), vec![None, None]);
        m.push_reads(
            "pedals",
            [
                ReadStep::Timeout,
                ReadStep::Report(vec![0xFF, 0xFF, 0x00, 0x80]),
            ],
        );
        wait_for(|| p.snapshot().reports == 1);
        assert_eq!(p.snapshot().values, vec![Some(65535), Some(32768)]);
        let n = p.normalized();
        assert_eq!(n[0], Some(1.0));
        assert!((n[1].unwrap() - 0.5).abs() < 0.01);
    }

    #[test]
    fn read_errors_are_reported() {
        let m = MockHidBackend::new();
        m.add_device(info(), build_simple_axes_descriptor(&[0x30]));
        let p = AxisProbe::start(&m, &info()).unwrap();
        m.push_reads("pedals", [ReadStep::Error(HidError::Disconnected)]);
        wait_for(|| p.snapshot().error.is_some());
    }

    #[test]
    fn start_errors() {
        let m = MockHidBackend::new();
        assert!(matches!(
            AxisProbe::start(&m, &info()),
            Err(ProbeError::Open(_))
        ));
        m.add_device(info(), vec![]);
        assert!(AxisProbe::start(&m, &info()).is_err(), "empty descriptor");
        // Only a button: nothing that can be a pedal.
        let buttons = vec![
            0x05, 0x01, 0x09, 0x04, 0xA1, 0x01, 0x05, 0x09, 0x09, 0x01, 0x15, 0x00, 0x25, 0x01,
            0x75, 0x01, 0x95, 0x01, 0x81, 0x02, 0x75, 0x07, 0x95, 0x01, 0x81, 0x01, 0xC0,
        ];
        m.remove_device("pedals");
        m.add_device(info(), buttons);
        assert_eq!(
            AxisProbe::start(&m, &info()).unwrap_err(),
            ProbeError::NoAxes
        );
    }

    #[test]
    fn decode_handles_report_ids() {
        let mut a = build_axes_field(1, 0);
        a.report_id = 2;
        let mut v = vec![None];
        decode_into(&[a], true, &[1, 0x10, 0x00], &mut v);
        assert_eq!(v, vec![None], "other report id");
        decode_into(&[a], true, &[2, 0x10, 0x00], &mut v);
        assert_eq!(v, vec![Some(16)]);
        decode_into(&[a], true, &[], &mut v);
        assert_eq!(v, vec![Some(16)], "empty report keeps the last value");
    }

    fn build_axes_field(report_id: u8, bit_offset: usize) -> Field {
        let layout = parse(&build_simple_axes_descriptor(&[0x30])).unwrap();
        let mut f = candidate_axes(&layout)[0];
        f.report_id = report_id;
        f.bit_offset = bit_offset;
        f
    }
}
