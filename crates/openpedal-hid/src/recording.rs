//! The `.oprec` capture format.
//!
//! JSON Lines: the first line is a [`RecordingHeader`], then one
//! [`RecordedReport`] per line. Text-based so captures can be inspected,
//! diffed and attached to bug reports.
//!
//! ```text
//! {"format":"oprec","version":1,"device":{...},"descriptor":"05010904..."}
//! {"t_us":0,"data":"b004c0129a01"}
//! {"t_us":2000,"data":"b404c0129a01"}
//! ```

use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

use openpedal_devices::HidDeviceInfo;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::backend::{HidError, HidReader};
use crate::hex::{decode_hex, encode_hex};

/// Format identifier written in every header.
pub const FORMAT: &str = "oprec";
/// Current format version.
pub const VERSION: u32 = 1;
/// Largest input report accepted (report-id byte + 64 KiB payload, the
/// descriptor parser's limit). Buffers are sized to this so reports are
/// never silently truncated (review R31).
pub const MAX_INPUT_REPORT: usize = 64 * 1024 + 1;

/// Recording errors.
#[derive(Debug, Error)]
pub enum RecordingError {
    /// I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON syntax error on a given line (1-based).
    #[error("line {line}: {source}")]
    Json {
        /// Line number.
        line: usize,
        /// Cause.
        source: serde_json::Error,
    },
    /// Wrong format or version, or invalid hex.
    #[error("line {line}: {reason}")]
    Invalid {
        /// Line number.
        line: usize,
        /// Reason.
        reason: String,
    },
    /// The file is empty.
    #[error("empty recording")]
    Empty,
}

/// First line of a recording.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingHeader {
    /// Always [`FORMAT`].
    pub format: String,
    /// Format version.
    pub version: u32,
    /// Device that was recorded.
    pub device: HidDeviceInfo,
    /// Report descriptor as hex (empty if unavailable).
    pub descriptor: String,
}

/// One captured input report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedReport {
    /// Microseconds since the start of the recording.
    pub t_us: u64,
    /// Report bytes as hex.
    pub data: String,
}

/// A fully loaded recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recording {
    /// Recorded device.
    pub device: HidDeviceInfo,
    /// Report descriptor bytes (empty if unavailable).
    pub descriptor: Vec<u8>,
    /// `(timestamp µs, report bytes)` in capture order.
    pub reports: Vec<(u64, Vec<u8>)>,
}

impl Recording {
    /// Writes the recording in `.oprec` format.
    pub fn write_to(&self, mut w: impl Write) -> Result<(), RecordingError> {
        let header = RecordingHeader {
            format: FORMAT.into(),
            version: VERSION,
            device: self.device.clone(),
            descriptor: encode_hex(&self.descriptor),
        };
        serde_json::to_writer(&mut w, &header).map_err(|e| std::io::Error::other(e.to_string()))?;
        writeln!(w)?;
        for (t, data) in &self.reports {
            let line = RecordedReport {
                t_us: *t,
                data: encode_hex(data),
            };
            serde_json::to_writer(&mut w, &line)
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            writeln!(w)?;
        }
        w.flush()?;
        Ok(())
    }

    /// Reads a recording. Blank lines are ignored.
    pub fn read_from(r: impl BufRead) -> Result<Self, RecordingError> {
        let mut header: Option<RecordingHeader> = None;
        let mut reports = Vec::new();
        for (i, line) in r.lines().enumerate() {
            let n = i + 1;
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if header.is_none() {
                let h: RecordingHeader = serde_json::from_str(&line)
                    .map_err(|source| RecordingError::Json { line: n, source })?;
                if h.format != FORMAT || h.version != VERSION {
                    return Err(RecordingError::Invalid {
                        line: n,
                        reason: format!("unsupported format {} v{}", h.format, h.version),
                    });
                }
                header = Some(h);
                continue;
            }
            let rep: RecordedReport = serde_json::from_str(&line)
                .map_err(|source| RecordingError::Json { line: n, source })?;
            let data = decode_hex(&rep.data).ok_or_else(|| RecordingError::Invalid {
                line: n,
                reason: "invalid hex data".into(),
            })?;
            reports.push((rep.t_us, data));
        }
        let header = header.ok_or(RecordingError::Empty)?;
        let descriptor = decode_hex(&header.descriptor).ok_or(RecordingError::Invalid {
            line: 1,
            reason: "invalid descriptor hex".into(),
        })?;
        Ok(Self {
            device: header.device,
            descriptor,
            reports,
        })
    }

    /// Records from an open reader for `duration`.
    pub fn capture(
        device: HidDeviceInfo,
        reader: &mut dyn HidReader,
        duration: Duration,
    ) -> Result<Self, HidError> {
        let descriptor = reader.report_descriptor().unwrap_or_default();
        let start = Instant::now();
        let mut reports = Vec::new();
        let mut buf = vec![0u8; MAX_INPUT_REPORT];
        while start.elapsed() < duration {
            let n = reader.read_timeout(&mut buf, 50)?;
            if n > 0 {
                let t = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
                reports.push((t, buf[..n].to_vec()));
            }
        }
        Ok(Self {
            device,
            descriptor,
            reports,
        })
    }

    /// A reader that replays the reports as fast as they are read (no
    /// timing), then reports [`HidError::Disconnected`].
    pub fn into_reader(self) -> ReplayReader {
        ReplayReader {
            descriptor: self.descriptor,
            reports: self.reports.into_iter().map(|(_, d)| d).collect(),
        }
    }
}

/// Replays a [`Recording`] through the [`HidReader`] interface.
#[derive(Debug, Clone)]
pub struct ReplayReader {
    descriptor: Vec<u8>,
    reports: std::collections::VecDeque<Vec<u8>>,
}

impl HidReader for ReplayReader {
    fn read_timeout(&mut self, buf: &mut [u8], _timeout_ms: u32) -> Result<usize, HidError> {
        let r = self.reports.pop_front().ok_or(HidError::Disconnected)?;
        let n = r.len().min(buf.len());
        buf[..n].copy_from_slice(&r[..n]);
        Ok(n)
    }

    fn report_descriptor(&self) -> Result<Vec<u8>, HidError> {
        if self.descriptor.is_empty() {
            Err(HidError::Unsupported("recording has no descriptor"))
        } else {
            Ok(self.descriptor.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::{MockHidBackend, ReadStep};
    use crate::{HidBackend, simulated_descriptor};

    fn sample() -> Recording {
        Recording {
            device: HidDeviceInfo {
                path: "p".into(),
                vendor_id: 0x044F,
                product_id: 0x1234,
                product: Some("T".into()),
                ..Default::default()
            },
            descriptor: vec![0x05, 0x01],
            reports: vec![(0, vec![1, 2]), (2000, vec![3, 4, 5])],
        }
    }

    #[test]
    fn write_read_round_trip() {
        let mut buf = Vec::new();
        sample().write_to(&mut buf).unwrap();
        let text = String::from_utf8(buf.clone()).unwrap();
        assert_eq!(text.lines().count(), 3);
        assert!(text.starts_with("{\"format\":\"oprec\""));
        let back = Recording::read_from(&buf[..]).unwrap();
        assert_eq!(back, sample());
    }

    #[test]
    fn read_errors() {
        assert!(matches!(
            Recording::read_from(&b""[..]),
            Err(RecordingError::Empty)
        ));
        assert!(matches!(
            Recording::read_from(&b"{nope"[..]),
            Err(RecordingError::Json { line: 1, .. })
        ));
        let wrong = br#"{"format":"other","version":1,"device":{"path":"","vendor_id":0,"product_id":0,"usage_page":0,"usage":0,"interface_number":null,"manufacturer":null,"product":null,"serial_number":null},"descriptor":""}"#;
        assert!(matches!(
            Recording::read_from(&wrong[..]),
            Err(RecordingError::Invalid { line: 1, .. })
        ));
        let mut good = Vec::new();
        sample().write_to(&mut good).unwrap();
        good.extend_from_slice(b"{\"t_us\":1,\"data\":\"xyz\"}\n");
        assert!(matches!(
            Recording::read_from(&good[..]),
            Err(RecordingError::Invalid { line: 4, .. })
        ));
    }

    #[test]
    fn blank_lines_ignored() {
        let mut buf = Vec::new();
        sample().write_to(&mut buf).unwrap();
        let text = String::from_utf8(buf).unwrap().replace('\n', "\n\n");
        assert_eq!(Recording::read_from(text.as_bytes()).unwrap(), sample());
    }

    #[test]
    fn replay_reader() {
        let mut r = sample().into_reader();
        assert_eq!(r.report_descriptor().unwrap(), vec![0x05, 0x01]);
        let mut buf = [0u8; 8];
        assert_eq!(r.read_timeout(&mut buf, 0).unwrap(), 2);
        assert_eq!(r.read_timeout(&mut buf, 0).unwrap(), 3);
        assert_eq!(&buf[..3], &[3, 4, 5]);
        assert_eq!(r.read_timeout(&mut buf, 0), Err(HidError::Disconnected));
        let mut empty = sample();
        empty.descriptor.clear();
        assert!(empty.into_reader().report_descriptor().is_err());
    }

    #[test]
    fn capture_from_mock() {
        let m = MockHidBackend::new();
        let info = sample().device;
        m.add_device(info.clone(), simulated_descriptor());
        m.push_reads(
            "p",
            [
                ReadStep::Report(vec![1]),
                ReadStep::Timeout,
                ReadStep::Report(vec![2]),
            ],
        );
        let mut reader = m.open(&info).unwrap();
        let rec = Recording::capture(info, reader.as_mut(), Duration::from_millis(30)).unwrap();
        assert_eq!(rec.descriptor, simulated_descriptor());
        let data: Vec<_> = rec.reports.iter().map(|(_, d)| d.clone()).collect();
        assert_eq!(data, vec![vec![1], vec![2]]);
        assert!(rec.reports[0].0 <= rec.reports[1].0);
    }

    #[test]
    fn capture_keeps_reports_larger_than_256_bytes() {
        let m = MockHidBackend::new();
        let info = sample().device;
        m.add_device(info.clone(), vec![]);
        let big: Vec<u8> = (0..300u16).map(|i| i as u8).collect();
        m.push_reads("p", [ReadStep::Report(big.clone())]);
        let mut reader = m.open(&info).unwrap();
        let rec = Recording::capture(info, reader.as_mut(), Duration::from_millis(20)).unwrap();
        assert_eq!(rec.reports[0].1, big);
    }

    #[test]
    fn capture_propagates_errors() {
        let m = MockHidBackend::new();
        let info = sample().device;
        m.add_device(info.clone(), vec![]);
        m.push_reads("p", [ReadStep::Error(HidError::Disconnected)]);
        let mut reader = m.open(&info).unwrap();
        assert_eq!(
            Recording::capture(info, reader.as_mut(), Duration::from_secs(1)),
            Err(HidError::Disconnected)
        );
    }
}
