//! A simulated pedal set for demos and UI development without hardware.
//!
//! It exposes one HID device (VID `0x1209`, PID `0x0001`: the pid.codes test
//! id) with three 16-bit axes (Z, Rz, Y) that move smoothly on their own.
//! The matching definition is `devices/openpedal-simulator.toml`.

use std::time::{Duration, Instant};

use openpedal_devices::HidDeviceInfo;
use openpedal_devices::descriptor::build_simple_axes_descriptor;

use crate::backend::{HidBackend, HidError, HidReader};

/// Vendor id of the simulated device (pid.codes).
pub const SIMULATED_VID: u16 = 0x1209;
/// Product id of the simulated device (pid.codes test PID).
pub const SIMULATED_PID: u16 = 0x0001;
/// HID usages of the simulated axes, in report order: Z, Rz, Y.
const USAGES: [u16; 3] = [0x32, 0x35, 0x31];
/// Reports per second.
const RATE_HZ: u64 = 500;

/// The simulated device's report descriptor.
pub fn simulated_descriptor() -> Vec<u8> {
    build_simple_axes_descriptor(&USAGES)
}

/// Raw 16-bit values of the three axes at time `t` seconds.
///
/// Each axis follows a different smooth wave so the UI shows independent
/// movement: throttle a slow sine, brake a sharper pulse, clutch a slow
/// triangle. A small resting offset mimics real sensors.
pub fn sample_at(t: f64) -> [u16; 3] {
    use std::f64::consts::TAU;
    let throttle = 0.5 - 0.5 * (TAU * t / 4.0).cos();
    let brake = ((TAU * t / 3.0).sin().max(0.0)).powi(3);
    let phase = (t / 6.0).fract();
    let clutch = if phase < 0.5 {
        phase * 2.0
    } else {
        2.0 - phase * 2.0
    };
    let to_raw = |v: f64| (1200.0 + v.clamp(0.0, 1.0) * 62_000.0).round() as u16;
    [to_raw(throttle), to_raw(brake), to_raw(clutch)]
}

/// Encodes a sample as an input report (little-endian, no report id).
pub fn encode_report(values: [u16; 3]) -> [u8; 6] {
    let mut r = [0u8; 6];
    for (i, v) in values.iter().enumerate() {
        r[2 * i..2 * i + 2].copy_from_slice(&v.to_le_bytes());
    }
    r
}

/// Backend exposing one simulated pedal set.
#[derive(Debug, Clone, Default)]
pub struct SimulatedBackend;

impl SimulatedBackend {
    /// Creates the backend.
    pub fn new() -> Self {
        Self
    }

    /// Enumeration info of the simulated device.
    pub fn device_info() -> HidDeviceInfo {
        HidDeviceInfo {
            path: "simulated://openpedal/pedals".into(),
            vendor_id: SIMULATED_VID,
            product_id: SIMULATED_PID,
            usage_page: 0x01,
            usage: 0x04,
            interface_number: Some(0),
            manufacturer: Some("OpenPedal".into()),
            product: Some("Simulated pedals".into()),
            serial_number: Some("SIM-0001".into()),
        }
    }
}

impl HidBackend for SimulatedBackend {
    fn enumerate(&self) -> Result<Vec<HidDeviceInfo>, HidError> {
        Ok(vec![Self::device_info()])
    }

    fn open(&self, info: &HidDeviceInfo) -> Result<Box<dyn HidReader>, HidError> {
        if info.path != Self::device_info().path {
            return Err(HidError::NotFound(info.path.clone()));
        }
        Ok(Box::new(SimulatedReader {
            start: Instant::now(),
            next: Instant::now(),
        }))
    }
}

struct SimulatedReader {
    start: Instant,
    next: Instant,
}

impl HidReader for SimulatedReader {
    fn read_timeout(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, HidError> {
        let now = Instant::now();
        if self.next > now {
            let wait = self.next - now;
            if wait > Duration::from_millis(u64::from(timeout_ms)) {
                std::thread::sleep(Duration::from_millis(u64::from(timeout_ms)));
                return Ok(0);
            }
            std::thread::sleep(wait);
        }
        self.next += Duration::from_micros(1_000_000 / RATE_HZ);
        // Avoid a burst of catch-up reports after a long pause.
        if self.next + Duration::from_millis(50) < Instant::now() {
            self.next = Instant::now();
        }
        let report = encode_report(sample_at(self.start.elapsed().as_secs_f64()));
        let n = report.len().min(buf.len());
        buf[..n].copy_from_slice(&report[..n]);
        Ok(n)
    }

    fn report_descriptor(&self) -> Result<Vec<u8>, HidError> {
        Ok(simulated_descriptor())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpedal_devices::descriptor;

    #[test]
    fn descriptor_has_three_axes() {
        let l = descriptor::parse(&simulated_descriptor()).unwrap();
        assert_eq!(l.inputs().count(), 3);
        assert_eq!(l.find_input(0x01, 0x35).unwrap().bit_offset, 16);
    }

    #[test]
    fn samples_stay_in_range_and_move() {
        let mut seen_low = [false; 3];
        let mut seen_high = [false; 3];
        for i in 0..1200 {
            let s = sample_at(f64::from(i) * 0.01);
            for (k, v) in s.iter().enumerate() {
                assert!((1200..=63_200).contains(v), "{v}");
                seen_low[k] |= *v < 5000;
                seen_high[k] |= *v > 55_000;
            }
        }
        assert_eq!(seen_low, [true; 3]);
        assert_eq!(seen_high, [true; 3]);
    }

    #[test]
    fn encode_is_little_endian() {
        assert_eq!(encode_report([0x0102, 0x0304, 0x0506]), [2, 1, 4, 3, 6, 5]);
    }

    #[test]
    fn backend_enumerates_and_reads() {
        let b = SimulatedBackend::new();
        let list = b.enumerate().unwrap();
        assert_eq!(list.len(), 1);
        let mut r = b.open(&list[0]).unwrap();
        let mut buf = [0u8; 64];
        let n = r.read_timeout(&mut buf, 100).unwrap();
        assert_eq!(n, 6);
        assert_eq!(r.report_descriptor().unwrap(), simulated_descriptor());
        let other = HidDeviceInfo {
            path: "x".into(),
            ..Default::default()
        };
        assert!(b.open(&other).is_err());
    }

    #[test]
    fn short_timeout_returns_zero_between_reports() {
        let b = SimulatedBackend::new();
        let mut r = b.open(&SimulatedBackend::device_info()).unwrap();
        let mut buf = [0u8; 8];
        assert_eq!(r.read_timeout(&mut buf, 50).unwrap(), 6);
        // The next report is due in 2 ms; a 0 ms timeout must not block.
        let t = Instant::now();
        let n = r.read_timeout(&mut buf, 0).unwrap();
        assert!(n == 0 || n == 6);
        assert!(t.elapsed() < Duration::from_millis(50));
    }
}
