//! One real-time thread per connected device.
//!
//! Loop: read a report → decode → run every axis pipeline → write to the
//! output backend. Commands from the UI are drained between reports without
//! blocking; telemetry is published at UI rate via [`LatestSlot`].

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use openpedal_core::{
    AxisConfig, AxisId, AxisPipeline, Calibration, CalibrationError, CalibrationRecorder,
};
use openpedal_devices::{AxisFrame, DeviceDriver};
use openpedal_hid::{HidReader, MAX_INPUT_REPORT};
use openpedal_output::{BackendKind, NullBackend, OutputBackend, OutputLayout};

use crate::engine::EngineEvent;
use crate::latency::LatencyWindow;
use crate::telemetry::{AxisTelemetry, CalibrationProgress, DeviceTelemetry, LatestSlot};

/// Read timeout; bounds how long a command waits when the device is idle.
const READ_TIMEOUT_MS: u32 = 20;

/// Lifecycle state of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionState {
    /// Processing reports.
    Running,
    /// Processing reports and recording calibration data.
    Calibrating,
    /// Stopped after an error (the engine may retry).
    Error(String),
    /// Stopped on request.
    Stopped,
}

/// Commands accepted by a running session.
pub enum SessionCommand {
    /// Replace axis configurations (missing axes keep their current one).
    ApplyConfigs(BTreeMap<AxisId, AxisConfig>),
    /// Switch the output backend. If `already_open` is false the session
    /// opens it first; on failure the previous backend stays active.
    SetBackend {
        /// New backend.
        backend: Box<dyn OutputBackend>,
        /// Whether `open` was already called (e.g. by the coordinator).
        already_open: bool,
    },
    /// Start recording calibration data for these axes (empty = all).
    StartCalibration(Vec<AxisId>),
    /// Finish calibration; results arrive as [`EngineEvent::CalibrationFinished`].
    FinishCalibration,
    /// Abort calibration without results.
    CancelCalibration,
    /// Stop the session.
    Stop,
}

impl std::fmt::Debug for SessionCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionCommand::ApplyConfigs(c) => f.debug_tuple("ApplyConfigs").field(c).finish(),
            SessionCommand::SetBackend { already_open, .. } => f
                .debug_struct("SetBackend")
                .field("already_open", already_open)
                .finish_non_exhaustive(),
            SessionCommand::StartCalibration(a) => {
                f.debug_tuple("StartCalibration").field(a).finish()
            }
            SessionCommand::FinishCalibration => f.write_str("FinishCalibration"),
            SessionCommand::CancelCalibration => f.write_str("CancelCalibration"),
            SessionCommand::Stop => f.write_str("Stop"),
        }
    }
}

/// Everything a session thread needs.
pub struct SessionParams {
    /// HID path (key).
    pub path: String,
    /// Physical unit key.
    pub unit: String,
    /// Open reader.
    pub reader: Box<dyn HidReader>,
    /// Decoder.
    pub driver: Box<dyn DeviceDriver>,
    /// Initial axis configurations.
    pub configs: BTreeMap<AxisId, AxisConfig>,
    /// Command inbox.
    pub commands: Receiver<SessionCommand>,
    /// Engine event outbox.
    pub events: Sender<EngineEvent>,
    /// Telemetry mailbox.
    pub telemetry: Arc<LatestSlot<DeviceTelemetry>>,
    /// Telemetry publication interval.
    pub publish_interval: Duration,
}

struct Axis {
    id: AxisId,
    native: openpedal_core::RawRange,
    pipeline: AxisPipeline,
    last: AxisTelemetry,
}

struct Session {
    path: String,
    unit: String,
    reader: Box<dyn HidReader>,
    driver: Box<dyn DeviceDriver>,
    axes: Vec<Axis>,
    frame: AxisFrame,
    out: Vec<(AxisId, f32)>,
    backend: Box<dyn OutputBackend>,
    events: Sender<EngineEvent>,
    telemetry: Arc<LatestSlot<DeviceTelemetry>>,
    latency: LatencyWindow,
    recorders: Vec<(usize, CalibrationRecorder)>,
    state: SessionState,
    reports: u64,
    error: Option<String>,
    /// When the previous report was processed (time step of the filters).
    last_report: Option<Instant>,
}

/// Longest time step given to the filters: after a pause (the device only
/// reports while moving) the next sample is treated as 100 ms later.
const MAX_FILTER_DT: f32 = 0.1;

/// Runs a session until stopped or until the device fails. Returns the
/// final state.
pub fn run(params: SessionParams) -> SessionState {
    let SessionParams {
        path,
        unit,
        reader,
        driver,
        configs,
        commands,
        events,
        telemetry,
        publish_interval,
    } = params;
    let axes = driver
        .descriptor()
        .axes
        .iter()
        .map(|a| Axis {
            id: a.id,
            native: a.native,
            pipeline: AxisPipeline::identity(a.native),
            last: AxisTelemetry {
                id: Some(a.id),
                ..Default::default()
            },
        })
        .collect::<Vec<_>>();
    let n = axes.len();
    let mut s = Session {
        path,
        unit,
        reader,
        driver,
        axes,
        frame: AxisFrame::new(n),
        out: Vec::with_capacity(n),
        backend: Box::new(NullBackend),
        events,
        telemetry,
        latency: LatencyWindow::new(),
        recorders: Vec::new(),
        state: SessionState::Running,
        reports: 0,
        error: None,
        last_report: None,
    };
    s.apply_configs(&configs);
    let mut buf = vec![0u8; MAX_INPUT_REPORT];
    let mut last_publish = Instant::now()
        .checked_sub(publish_interval)
        .unwrap_or_else(Instant::now);
    loop {
        loop {
            match commands.try_recv() {
                Ok(SessionCommand::Stop) | Err(TryRecvError::Disconnected) => {
                    s.backend.close();
                    s.state = SessionState::Stopped;
                    s.publish();
                    return s.state;
                }
                Ok(cmd) => s.handle(cmd),
                Err(TryRecvError::Empty) => break,
            }
        }
        match s.reader.read_timeout(&mut buf, READ_TIMEOUT_MS) {
            Ok(0) => {}
            Ok(len) => s.process(&buf[..len]),
            Err(e) => {
                let msg = e.to_string();
                tracing::warn!(path = %s.path, error = %msg, "device read failed");
                s.backend.close();
                s.state = SessionState::Error(msg.clone());
                s.error = Some(msg.clone());
                s.publish();
                let _ = s.events.send(EngineEvent::SessionFailed {
                    path: s.path.clone(),
                    error: msg,
                });
                return s.state;
            }
        }
        if last_publish.elapsed() >= publish_interval {
            s.publish();
            last_publish = Instant::now();
        }
    }
}

impl Session {
    fn apply_configs(&mut self, configs: &BTreeMap<AxisId, AxisConfig>) {
        for axis in &mut self.axes {
            let Some(cfg) = configs.get(&axis.id) else {
                continue;
            };
            match AxisPipeline::new(cfg, axis.native) {
                Ok(p) => axis.pipeline = p,
                Err(e) => {
                    let _ = self.events.send(EngineEvent::ConfigRejected {
                        path: self.path.clone(),
                        axis: axis.id,
                        error: e.to_string(),
                    });
                }
            }
        }
    }

    fn handle(&mut self, cmd: SessionCommand) {
        match cmd {
            SessionCommand::ApplyConfigs(c) => self.apply_configs(&c),
            SessionCommand::SetBackend {
                mut backend,
                already_open,
            } => {
                let layout = OutputLayout {
                    axes: self.axes.iter().map(|a| a.id).collect(),
                };
                let opened = if already_open {
                    Ok(())
                } else {
                    backend.open(&layout)
                };
                match opened {
                    Ok(()) => {
                        self.backend.close();
                        let kind = backend.kind();
                        self.backend = backend;
                        self.error = None;
                        let _ = self.events.send(EngineEvent::BackendChanged {
                            path: self.path.clone(),
                            kind,
                        });
                    }
                    Err(e) => {
                        let _ = self.events.send(EngineEvent::BackendFailed {
                            path: self.path.clone(),
                            error: e.to_string(),
                        });
                    }
                }
            }
            SessionCommand::StartCalibration(which) => {
                self.recorders = self
                    .axes
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| which.is_empty() || which.contains(&a.id))
                    .map(|(i, a)| (i, CalibrationRecorder::new(a.native)))
                    .collect();
                self.state = SessionState::Calibrating;
            }
            SessionCommand::FinishCalibration => {
                let mut results: Vec<(AxisId, Result<Calibration, CalibrationError>)> = Vec::new();
                let mut noise = Vec::new();
                for (i, r) in self.recorders.drain(..) {
                    let id = self.axes[i].id;
                    results.push((id, r.finish()));
                    noise.push((id, r.noise()));
                }
                self.state = SessionState::Running;
                let _ = self.events.send(EngineEvent::CalibrationFinished {
                    path: self.path.clone(),
                    results,
                    noise,
                });
            }
            SessionCommand::CancelCalibration => {
                self.recorders.clear();
                self.state = SessionState::Running;
            }
            SessionCommand::Stop => unreachable!("handled by the loop"),
        }
    }

    fn process(&mut self, report: &[u8]) {
        let start = Instant::now();
        match self.driver.decode(report, &mut self.frame) {
            Ok(0) => return,
            Ok(_) => {}
            Err(e) => {
                tracing::debug!(path = %self.path, error = %e, "undecodable report");
                return;
            }
        }
        self.reports += 1;
        let dt = self
            .last_report
            .map(|t| start.duration_since(t).as_secs_f32().min(MAX_FILTER_DT));
        self.last_report = Some(start);
        self.out.clear();
        for (i, axis) in self.axes.iter_mut().enumerate() {
            let Some(raw) = self.frame.values[i] else {
                continue;
            };
            let sample = axis.pipeline.process_detailed_dt(raw, dt);
            axis.last = AxisTelemetry {
                id: Some(axis.id),
                raw: Some(raw),
                calibrated: sample.calibrated,
                curve_input: sample.curve_input,
                output: sample.output,
            };
            self.out.push((axis.id, sample.output));
        }
        for (i, rec) in &mut self.recorders {
            if let Some(raw) = self.frame.values[*i] {
                rec.push(raw);
            }
        }
        if let Err(e) = self.backend.write(&self.out) {
            // Fall back to monitor-only so the device keeps working.
            let msg = e.to_string();
            tracing::warn!(path = %self.path, error = %msg, "output failed; switching to monitor-only");
            self.backend.close();
            self.backend = Box::new(NullBackend);
            self.error = Some(msg.clone());
            let _ = self.events.send(EngineEvent::BackendFailed {
                path: self.path.clone(),
                error: msg,
            });
        }
        self.latency.record(start.elapsed());
    }

    fn publish(&self) {
        let desc = self.driver.descriptor();
        let t = DeviceTelemetry {
            path: self.path.clone(),
            device_id: desc.id.clone(),
            unit: self.unit.clone(),
            name: desc.name.clone(),
            state: self.state.clone(),
            axes: self.axes.iter().map(|a| a.last).collect(),
            latency: self.latency.stats(),
            backend: self.backend.kind(),
            calibration: self
                .recorders
                .iter()
                .map(|(i, r)| CalibrationProgress {
                    axis: self.axes[*i].id,
                    extremes: r.extremes(),
                    progress: r.progress(),
                })
                .collect(),
            reports: self.reports,
            error: self.error.clone(),
            placeholder: desc.placeholder,
        };
        if !self.telemetry.try_publish(t.clone()) {
            // Final states must not be lost.
            if !matches!(
                self.state,
                SessionState::Running | SessionState::Calibrating
            ) {
                self.telemetry.publish(t);
            }
        }
    }
}

/// Whether a backend kind publishes values to games.
pub fn is_publishing(kind: BackendKind) -> bool {
    !matches!(kind, BackendKind::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossbeam_channel::{bounded, unbounded};
    use openpedal_core::{Deadzone, ResponseCurve};
    use openpedal_devices::{DeviceDefinition, DeviceRegistry, HidDeviceInfo};
    use openpedal_hid::{HidBackend, HidError, MockHidBackend, ReadStep, simulated_descriptor};
    use openpedal_output::{OutputError, RecordingBackend};

    fn report(t: u16, b: u16, c: u16) -> Vec<u8> {
        let mut r = Vec::new();
        for v in [t, b, c] {
            r.extend_from_slice(&v.to_le_bytes());
        }
        r
    }

    struct Harness {
        cmd: Sender<SessionCommand>,
        events: Receiver<EngineEvent>,
        telemetry: Arc<LatestSlot<DeviceTelemetry>>,
        mock: MockHidBackend,
        handle: std::thread::JoinHandle<SessionState>,
    }

    fn start(configs: BTreeMap<AxisId, AxisConfig>, reads: Vec<ReadStep>) -> Harness {
        let mock = MockHidBackend::new();
        let info = HidDeviceInfo {
            path: "dev".into(),
            vendor_id: 0x1209,
            product_id: 0x0001,
            ..Default::default()
        };
        mock.add_device(info.clone(), simulated_descriptor());
        mock.push_reads("dev", reads);
        let reader = mock.open(&info).unwrap();
        let reg = DeviceRegistry::with_builtins();
        let def: &DeviceDefinition = reg.get("openpedal-simulator").unwrap();
        let driver = DeviceRegistry::create_driver(def, Some(&simulated_descriptor())).unwrap();
        let (cmd, commands) = bounded(16);
        let (etx, events) = unbounded();
        let telemetry = Arc::new(LatestSlot::new());
        let params = SessionParams {
            path: "dev".into(),
            unit: "openpedal-simulator".into(),
            reader,
            driver,
            configs,
            commands,
            events: etx,
            telemetry: telemetry.clone(),
            publish_interval: Duration::from_millis(1),
        };
        let handle = std::thread::spawn(move || run(params));
        Harness {
            cmd,
            events,
            telemetry,
            mock,
            handle,
        }
    }

    fn wait_for(cond: impl Fn() -> bool) {
        let t = Instant::now();
        while !cond() {
            assert!(t.elapsed() < Duration::from_secs(5), "timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn linear() -> AxisConfig {
        AxisConfig {
            deadzone: Deadzone::NONE,
            ..Default::default()
        }
    }

    #[test]
    fn processes_reports_into_backend() {
        let mut configs = BTreeMap::new();
        configs.insert(AxisId::Throttle, linear());
        configs.insert(
            AxisId::Brake,
            AxisConfig {
                curve: ResponseCurve::Gamma { gamma: 2.0 },
                ..linear()
            },
        );
        configs.insert(AxisId::Clutch, linear());
        let h = start(configs, vec![]);
        let rec = RecordingBackend::new();
        let rh = rec.handle();
        h.cmd
            .send(SessionCommand::SetBackend {
                backend: Box::new(rec),
                already_open: false,
            })
            .unwrap();
        wait_for(|| rh.is_open());
        h.mock
            .push_reads("dev", [ReadStep::Report(report(65535, 32768, 0))]);
        wait_for(|| !rh.frames().is_empty());
        let f = &rh.frames()[0];
        assert_eq!(f[0], (AxisId::Throttle, 1.0));
        assert!((f[1].1 - 0.25).abs() < 1e-3, "gamma 2 at 0.5: {f:?}");
        assert_eq!(f[2], (AxisId::Clutch, 0.0));
        wait_for(|| h.telemetry.get().is_some_and(|t| t.reports == 1));
        let t = h.telemetry.get().unwrap();
        assert_eq!(t.axes[0].raw, Some(65535));
        assert_eq!(t.backend, BackendKind::VirtualDevice);
        assert!(t.latency.samples >= 1);
        assert!(matches!(
            h.events.recv_timeout(Duration::from_secs(1)).unwrap(),
            EngineEvent::BackendChanged { .. }
        ));
        h.cmd.send(SessionCommand::Stop).unwrap();
        assert_eq!(h.handle.join().unwrap(), SessionState::Stopped);
        assert!(!rh.is_open(), "backend closed on stop");
    }

    #[test]
    fn invalid_config_is_rejected_with_event() {
        let mut configs = BTreeMap::new();
        configs.insert(
            AxisId::Brake,
            AxisConfig {
                deadzone: Deadzone {
                    lower: 0.6,
                    upper: 0.6,
                },
                ..Default::default()
            },
        );
        let h = start(configs, vec![]);
        match h.events.recv_timeout(Duration::from_secs(2)).unwrap() {
            EngineEvent::ConfigRejected { axis, .. } => assert_eq!(axis, AxisId::Brake),
            e => panic!("unexpected {e:?}"),
        }
        drop(h.cmd);
        assert_eq!(
            h.handle.join().unwrap(),
            SessionState::Stopped,
            "disconnect stops"
        );
    }

    #[test]
    fn read_error_ends_session_with_event() {
        let h = start(
            BTreeMap::new(),
            vec![ReadStep::Error(HidError::Disconnected)],
        );
        let state = h.handle.join().unwrap();
        assert!(matches!(state, SessionState::Error(_)));
        assert!(matches!(
            h.events.recv_timeout(Duration::from_secs(1)).unwrap(),
            EngineEvent::SessionFailed { .. }
        ));
        assert!(matches!(
            h.telemetry.get().unwrap().state,
            SessionState::Error(_)
        ));
    }

    #[test]
    fn failing_backend_open_keeps_previous_and_write_failure_falls_back() {
        let h = start(BTreeMap::new(), vec![]);
        let bad = RecordingBackend::new();
        bad.handle()
            .fail_open(Some(OutputError::DriverMissing("vJoy")));
        h.cmd
            .send(SessionCommand::SetBackend {
                backend: Box::new(bad),
                already_open: false,
            })
            .unwrap();
        assert!(matches!(
            h.events.recv_timeout(Duration::from_secs(2)).unwrap(),
            EngineEvent::BackendFailed { .. }
        ));
        let rec = RecordingBackend::new();
        let rh = rec.handle();
        h.cmd
            .send(SessionCommand::SetBackend {
                backend: Box::new(rec),
                already_open: false,
            })
            .unwrap();
        wait_for(|| rh.is_open());
        rh.fail_write(Some(OutputError::Driver("gone".into())));
        h.mock
            .push_reads("dev", [ReadStep::Report(report(1, 2, 3))]);
        loop {
            if let EngineEvent::BackendFailed { error, .. } =
                h.events.recv_timeout(Duration::from_secs(2)).unwrap()
            {
                assert!(error.contains("gone"));
                break;
            }
        }
        wait_for(|| {
            h.telemetry
                .get()
                .is_some_and(|t| t.backend == BackendKind::Null)
        });
        assert!(!rh.is_open());
        h.cmd.send(SessionCommand::Stop).unwrap();
        h.handle.join().unwrap();
    }

    #[test]
    fn calibration_flow() {
        let h = start(BTreeMap::new(), vec![]);
        h.cmd
            .send(SessionCommand::StartCalibration(vec![AxisId::Brake]))
            .unwrap();
        wait_for(|| {
            h.telemetry
                .get()
                .is_some_and(|t| t.state == SessionState::Calibrating)
        });
        let mut reads = Vec::new();
        for i in 0..200u16 {
            let v = 2000 + i * 300; // 2000..61700
            reads.push(ReadStep::Report(report(0, v, 0)));
        }
        h.mock.push_reads("dev", reads);
        wait_for(|| h.mock.pending_reads("dev") == 0);
        wait_for(|| {
            h.telemetry
                .get()
                .is_some_and(|t| t.calibration.first().is_some_and(|c| c.progress >= 1.0))
        });
        h.cmd.send(SessionCommand::FinishCalibration).unwrap();
        let results = loop {
            if let EngineEvent::CalibrationFinished { results, .. } =
                h.events.recv_timeout(Duration::from_secs(2)).unwrap()
            {
                break results;
            }
        };
        assert_eq!(results.len(), 1);
        let (axis, cal) = &results[0];
        assert_eq!(*axis, AxisId::Brake);
        let cal = cal.clone().unwrap();
        assert!(cal.min <= 2300 && cal.max >= 61400, "{cal:?}");
        // Cancel path.
        h.cmd
            .send(SessionCommand::StartCalibration(vec![]))
            .unwrap();
        h.cmd.send(SessionCommand::CancelCalibration).unwrap();
        wait_for(|| {
            h.telemetry
                .get()
                .is_some_and(|t| t.state == SessionState::Running && t.calibration.is_empty())
        });
        h.cmd.send(SessionCommand::Stop).unwrap();
        h.handle.join().unwrap();
    }

    #[test]
    fn apply_configs_at_runtime() {
        let h = start(BTreeMap::new(), vec![]);
        let rec = RecordingBackend::new();
        let rh = rec.handle();
        h.cmd
            .send(SessionCommand::SetBackend {
                backend: Box::new(rec),
                already_open: false,
            })
            .unwrap();
        let mut c = BTreeMap::new();
        c.insert(
            AxisId::Throttle,
            AxisConfig {
                invert: true,
                ..linear()
            },
        );
        h.cmd.send(SessionCommand::ApplyConfigs(c)).unwrap();
        wait_for(|| rh.is_open());
        h.mock
            .push_reads("dev", [ReadStep::Report(report(65535, 0, 0))]);
        wait_for(|| !rh.frames().is_empty());
        assert_eq!(rh.frames()[0][0], (AxisId::Throttle, 0.0), "inverted");
        h.cmd.send(SessionCommand::Stop).unwrap();
        h.handle.join().unwrap();
    }

    #[test]
    fn short_reports_are_ignored() {
        let h = start(BTreeMap::new(), vec![ReadStep::Report(vec![1, 2])]);
        wait_for(|| h.mock.pending_reads("dev") == 0);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(h.telemetry.get().map_or(0, |t| t.reports), 0);
        h.cmd.send(SessionCommand::Stop).unwrap();
        assert_eq!(h.handle.join().unwrap(), SessionState::Stopped);
    }

    #[test]
    fn command_debug_does_not_panic() {
        let cmds = [
            SessionCommand::ApplyConfigs(BTreeMap::new()),
            SessionCommand::SetBackend {
                backend: Box::new(NullBackend),
                already_open: true,
            },
            SessionCommand::StartCalibration(vec![]),
            SessionCommand::FinishCalibration,
            SessionCommand::CancelCalibration,
            SessionCommand::Stop,
        ];
        for c in &cmds {
            assert!(!format!("{c:?}").is_empty());
        }
        assert!(is_publishing(BackendKind::VirtualDevice));
        assert!(!is_publishing(BackendKind::Null));
    }
}
