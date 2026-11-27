//! The engine supervisor: hotplug, session lifecycle and retries.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded, select, tick, unbounded};
use openpedal_core::{AxisConfig, AxisId, Calibration, CalibrationError};
use openpedal_devices::{DeviceDefinition, DeviceRegistry, HidDeviceInfo};
use openpedal_hid::HidBackend;
use openpedal_hid::hotplug::{HotplugEvent, HotplugWatcher};
use openpedal_output::BackendKind;

use crate::session::{self, SessionCommand, SessionParams, SessionState};
use crate::telemetry::{DeviceTelemetry, LatestSlot};

/// Events for the UI.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    /// A supported device was connected and its session started.
    DeviceArrived {
        /// HID path.
        path: String,
        /// Definition id.
        device_id: String,
    },
    /// A device was disconnected.
    DeviceRemoved {
        /// HID path.
        path: String,
    },
    /// A session ended with an error (it will be retried while present).
    SessionFailed {
        /// HID path.
        path: String,
        /// Reason.
        error: String,
    },
    /// An axis configuration was invalid and not applied.
    ConfigRejected {
        /// HID path.
        path: String,
        /// Axis.
        axis: AxisId,
        /// Reason.
        error: String,
    },
    /// The output backend changed.
    BackendChanged {
        /// HID path.
        path: String,
        /// New kind.
        kind: BackendKind,
    },
    /// The output backend could not be opened or failed while writing.
    BackendFailed {
        /// HID path.
        path: String,
        /// Reason.
        error: String,
    },
    /// Calibration results.
    CalibrationFinished {
        /// HID path.
        path: String,
        /// Per-axis result.
        results: Vec<(AxisId, Result<Calibration, CalibrationError>)>,
    },
    /// Enumeration failed (the previous device list is kept).
    EnumerationFailed(String),
}

/// Supplies the initial axis configuration of a device when its session
/// starts (normally: the default profile resolved by `openpedal-storage`).
pub trait ConfigProvider: Send + Sync {
    /// Configurations for every axis of `def`, for the physical device
    /// `info` (whose serial selects per-unit calibration, review R42).
    fn configs_for(
        &self,
        def: &DeviceDefinition,
        info: &HidDeviceInfo,
    ) -> BTreeMap<AxisId, AxisConfig>;
}

impl<F> ConfigProvider for F
where
    F: Fn(&DeviceDefinition, &HidDeviceInfo) -> BTreeMap<AxisId, AxisConfig> + Send + Sync,
{
    fn configs_for(
        &self,
        def: &DeviceDefinition,
        info: &HidDeviceInfo,
    ) -> BTreeMap<AxisId, AxisConfig> {
        self(def, info)
    }
}

/// Engine timing options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineOptions {
    /// Hotplug polling interval.
    pub poll_interval: Duration,
    /// Telemetry publication interval (UI rate).
    pub publish_interval: Duration,
    /// First retry delay after a session failure.
    pub retry_initial: Duration,
    /// Maximum retry delay.
    pub retry_max: Duration,
    /// A session that ran at least this long counts as healthy: if it then
    /// fails, retries start again from `retry_initial`. Shorter runs keep
    /// the growing backoff (review R45).
    pub healthy_after: Duration,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_millis(1000),
            publish_interval: Duration::from_millis(16),
            retry_initial: Duration::from_secs(1),
            retry_max: Duration::from_secs(10),
            healthy_after: Duration::from_secs(30),
        }
    }
}

/// Errors from engine calls.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    /// No running session for this path.
    #[error("no running session for {0}")]
    NoSession(String),
}

struct PublicSession {
    telemetry: Arc<LatestSlot<DeviceTelemetry>>,
    commands: Option<Sender<SessionCommand>>,
    info: HidDeviceInfo,
}

#[derive(Default)]
struct Shared {
    sessions: BTreeMap<String, PublicSession>,
    unsupported: Vec<HidDeviceInfo>,
}

/// Handle to the running engine.
pub struct Engine {
    shared: Arc<Mutex<Shared>>,
    events: Receiver<EngineEvent>,
    stop: Sender<()>,
    handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine").finish_non_exhaustive()
    }
}

fn lock(m: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Engine {
    /// Starts the supervisor thread.
    pub fn start(
        hid: Arc<dyn HidBackend>,
        registry: DeviceRegistry,
        configs: Arc<dyn ConfigProvider>,
        options: EngineOptions,
    ) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (etx, erx) = unbounded();
        let (stop_tx, stop_rx) = bounded(1);
        let sup = Supervisor {
            hid,
            registry,
            configs,
            options,
            shared: shared.clone(),
            events: etx,
            running: BTreeMap::new(),
            failed: BTreeMap::new(),
            present: BTreeSet::new(),
        };
        let handle = std::thread::Builder::new()
            .name("openpedal-engine".into())
            .spawn(move || sup.run(&stop_rx))
            .expect("spawn engine thread");
        Self {
            shared,
            events: erx,
            stop: stop_tx,
            handle: Some(handle),
        }
    }

    /// Latest telemetry of every known session, sorted by path.
    pub fn telemetry(&self) -> Vec<DeviceTelemetry> {
        lock(&self.shared)
            .sessions
            .values()
            .filter_map(|s| s.telemetry.get())
            .collect()
    }

    /// Enumeration info of a session's device.
    pub fn device_info(&self, path: &str) -> Option<HidDeviceInfo> {
        lock(&self.shared)
            .sessions
            .get(path)
            .map(|s| s.info.clone())
    }

    /// Game controllers that no definition matches (for "Other devices").
    pub fn unsupported_devices(&self) -> Vec<HidDeviceInfo> {
        lock(&self.shared).unsupported.clone()
    }

    /// Sends a command to the session of `path`.
    pub fn send(&self, path: &str, cmd: SessionCommand) -> Result<(), EngineError> {
        let g = lock(&self.shared);
        let tx = g
            .sessions
            .get(path)
            .and_then(|s| s.commands.as_ref())
            .ok_or_else(|| EngineError::NoSession(path.to_owned()))?;
        tx.send(cmd)
            .map_err(|_| EngineError::NoSession(path.to_owned()))
    }

    /// Engine events.
    pub fn events(&self) -> &Receiver<EngineEvent> {
        &self.events
    }

    /// Stops every session and the supervisor, waiting for them.
    pub fn shutdown(mut self) {
        self.stop_threads();
    }

    fn stop_threads(&mut self) {
        let _ = self.stop.try_send(());
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop_threads();
    }
}

struct Running {
    handle: JoinHandle<SessionState>,
    commands: Sender<SessionCommand>,
    started: Instant,
    next_backoff: Duration,
}

/// Delay before restarting a session that ended after running `ran_for`.
fn backoff_after_exit(ran_for: Duration, next_backoff: Duration, opts: &EngineOptions) -> Duration {
    if ran_for >= opts.healthy_after {
        opts.retry_initial
    } else {
        next_backoff
    }
}

struct Failed {
    info: HidDeviceInfo,
    retry_at: Instant,
    backoff: Duration,
}

struct Supervisor {
    hid: Arc<dyn HidBackend>,
    registry: DeviceRegistry,
    configs: Arc<dyn ConfigProvider>,
    options: EngineOptions,
    shared: Arc<Mutex<Shared>>,
    events: Sender<EngineEvent>,
    running: BTreeMap<String, Running>,
    failed: BTreeMap<String, Failed>,
    present: BTreeSet<String>,
}

impl Supervisor {
    fn run(mut self, stop: &Receiver<()>) {
        let (watcher, hotplug) =
            HotplugWatcher::start(self.hid.clone(), self.options.poll_interval);
        let maintenance = tick(Duration::from_millis(50));
        loop {
            select! {
                recv(stop) -> _ => break,
                recv(hotplug) -> ev => match ev {
                    Ok(ev) => self.on_hotplug(ev),
                    Err(_) => break,
                },
                recv(maintenance) -> _ => self.maintain(),
            }
        }
        watcher.stop();
        let paths: Vec<String> = self.running.keys().cloned().collect();
        for p in paths {
            self.stop_session(&p);
        }
    }

    fn on_hotplug(&mut self, ev: HotplugEvent) {
        match ev {
            HotplugEvent::Arrived(info) => {
                self.present.insert(info.path.clone());
                if let Some(def) = self.registry.find(&info).cloned() {
                    self.start_session(&info, &def, self.options.retry_initial);
                } else if info.is_game_controller() && !info.is_vjoy() {
                    // vJoy is our own output, not an unsupported pedal.
                    lock(&self.shared).unsupported.push(info);
                }
            }
            HotplugEvent::Removed(path) => {
                self.present.remove(&path);
                self.failed.remove(&path);
                lock(&self.shared).unsupported.retain(|d| d.path != path);
                let was_known = self.running.contains_key(&path)
                    || lock(&self.shared).sessions.contains_key(&path);
                self.stop_session(&path);
                lock(&self.shared).sessions.remove(&path);
                if was_known {
                    let _ = self.events.send(EngineEvent::DeviceRemoved { path });
                }
            }
            HotplugEvent::EnumerationFailed(e) => {
                let _ = self.events.send(EngineEvent::EnumerationFailed(e));
            }
        }
    }

    /// Reaps finished sessions and retries failed ones that are still
    /// present (covers unplug/replug missed between polls, review R07).
    fn maintain(&mut self) {
        let finished: Vec<String> = self
            .running
            .iter()
            .filter(|(_, r)| r.handle.is_finished())
            .map(|(p, _)| p.clone())
            .collect();
        for path in finished {
            let r = self.running.remove(&path).expect("present");
            let _ = r.handle.join();
            if let Some(s) = lock(&self.shared).sessions.get_mut(&path) {
                s.commands = None;
            }
            if self.present.contains(&path)
                && let Some(info) = self.device_info(&path)
            {
                let delay = backoff_after_exit(r.started.elapsed(), r.next_backoff, &self.options);
                self.schedule_retry(info, delay);
            }
        }
        let now = Instant::now();
        let due: Vec<String> = self
            .failed
            .iter()
            .filter(|(_, f)| f.retry_at <= now)
            .map(|(p, _)| p.clone())
            .collect();
        for path in due {
            let f = self.failed.remove(&path).expect("present");
            if !self.present.contains(&path) {
                continue;
            }
            if let Some(def) = self.registry.find(&f.info).cloned() {
                let next = (f.backoff * 2).min(self.options.retry_max);
                tracing::info!(%path, "retrying device session");
                self.start_session(&f.info, &def, next);
            }
        }
    }

    fn device_info(&self, path: &str) -> Option<HidDeviceInfo> {
        lock(&self.shared)
            .sessions
            .get(path)
            .map(|s| s.info.clone())
    }

    fn schedule_retry(&mut self, info: HidDeviceInfo, backoff: Duration) {
        self.failed.insert(
            info.path.clone(),
            Failed {
                info,
                retry_at: Instant::now() + backoff,
                backoff,
            },
        );
    }

    fn start_session(
        &mut self,
        info: &HidDeviceInfo,
        def: &DeviceDefinition,
        next_backoff: Duration,
    ) {
        // Never run two sessions for one path: the old one is fully stopped
        // (thread joined, backend closed) before a new one starts.
        self.stop_session(&info.path);
        let telemetry = lock(&self.shared)
            .sessions
            .get(&info.path)
            .map_or_else(|| Arc::new(LatestSlot::new()), |s| s.telemetry.clone());
        let opened = self
            .hid
            .open(info)
            .map_err(|e| e.to_string())
            .and_then(|reader| {
                let desc = reader.report_descriptor().ok();
                DeviceRegistry::create_driver(def, desc.as_deref())
                    .map(|driver| (reader, driver))
                    .map_err(|e| e.to_string())
            });
        let (reader, driver) = match opened {
            Ok(x) => x,
            Err(error) => {
                tracing::warn!(path = %info.path, %error, "cannot start device session");
                lock(&self.shared).sessions.insert(
                    info.path.clone(),
                    PublicSession {
                        telemetry: telemetry.clone(),
                        commands: None,
                        info: info.clone(),
                    },
                );
                telemetry.publish(failed_telemetry(info, def, &error));
                let _ = self.events.send(EngineEvent::SessionFailed {
                    path: info.path.clone(),
                    error,
                });
                self.schedule_retry(info.clone(), next_backoff);
                return;
            }
        };
        let (ctx, crx) = bounded(64);
        let params = SessionParams {
            path: info.path.clone(),
            unit: info.unit_key(&def.id),
            reader,
            driver,
            configs: self.configs.configs_for(def, info),
            commands: crx,
            events: self.events.clone(),
            telemetry: telemetry.clone(),
            publish_interval: self.options.publish_interval,
        };
        let handle = std::thread::Builder::new()
            .name(format!("openpedal-session-{}", def.id))
            .spawn(move || session::run(params))
            .expect("spawn session thread");
        lock(&self.shared).sessions.insert(
            info.path.clone(),
            PublicSession {
                telemetry,
                commands: Some(ctx.clone()),
                info: info.clone(),
            },
        );
        self.running.insert(
            info.path.clone(),
            Running {
                handle,
                commands: ctx,
                started: Instant::now(),
                next_backoff,
            },
        );
        let _ = self.events.send(EngineEvent::DeviceArrived {
            path: info.path.clone(),
            device_id: def.id.clone(),
        });
    }

    fn stop_session(&mut self, path: &str) {
        if let Some(r) = self.running.remove(path) {
            let _ = r.commands.send(SessionCommand::Stop);
            let _ = r.handle.join();
        }
        if let Some(s) = lock(&self.shared).sessions.get_mut(path) {
            s.commands = None;
        }
    }
}

fn failed_telemetry(info: &HidDeviceInfo, def: &DeviceDefinition, error: &str) -> DeviceTelemetry {
    DeviceTelemetry {
        path: info.path.clone(),
        device_id: def.id.clone(),
        unit: info.unit_key(&def.id),
        name: def.name.clone(),
        state: SessionState::Error(error.to_owned()),
        axes: Vec::new(),
        latency: crate::latency::LatencyStats::default(),
        backend: BackendKind::Null,
        calibration: Vec::new(),
        reports: 0,
        error: Some(error.to_owned()),
        placeholder: def.placeholder,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpedal_hid::{
        HidError, MockHidBackend, ReadStep, SimulatedBackend, simulated_descriptor,
    };

    fn options() -> EngineOptions {
        EngineOptions {
            poll_interval: Duration::from_millis(10),
            publish_interval: Duration::from_millis(1),
            retry_initial: Duration::from_millis(20),
            retry_max: Duration::from_millis(80),
            healthy_after: Duration::from_secs(30),
        }
    }

    #[test]
    fn backoff_resets_only_after_a_healthy_run() {
        let o = options();
        let grown = Duration::from_millis(80);
        assert_eq!(
            backoff_after_exit(Duration::from_millis(5), grown, &o),
            grown
        );
        assert_eq!(
            backoff_after_exit(Duration::from_secs(31), grown, &o),
            o.retry_initial
        );
    }

    fn sim_info(path: &str) -> HidDeviceInfo {
        HidDeviceInfo {
            path: path.into(),
            vendor_id: openpedal_hid::SIMULATED_VID,
            product_id: openpedal_hid::SIMULATED_PID,
            usage_page: 1,
            usage: 4,
            ..Default::default()
        }
    }

    fn no_configs() -> Arc<dyn ConfigProvider> {
        Arc::new(|_: &DeviceDefinition, _: &HidDeviceInfo| BTreeMap::new())
    }

    fn next_event(e: &Engine, pred: impl Fn(&EngineEvent) -> bool) -> EngineEvent {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let ev = e.events().recv_timeout(left).expect("event before timeout");
            if pred(&ev) {
                return ev;
            }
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
    fn arrival_starts_session_and_removal_stops_it() {
        let m = MockHidBackend::new();
        m.add_device(sim_info("a"), simulated_descriptor());
        let e = Engine::start(
            Arc::new(m.clone()),
            DeviceRegistry::with_builtins(),
            no_configs(),
            options(),
        );
        next_event(&e, |ev| matches!(ev, EngineEvent::DeviceArrived { .. }));
        m.push_reads("a", [ReadStep::Report(vec![1, 0, 2, 0, 3, 0])]);
        wait_for(|| e.telemetry().first().is_some_and(|t| t.reports == 1));
        assert_eq!(e.telemetry()[0].device_id, "openpedal-simulator");
        assert!(e.device_info("a").is_some());
        e.send("a", SessionCommand::CancelCalibration).unwrap();
        m.remove_device("a");
        next_event(&e, |ev| matches!(ev, EngineEvent::DeviceRemoved { .. }));
        assert!(e.telemetry().is_empty());
        assert_eq!(
            e.send("a", SessionCommand::Stop),
            Err(EngineError::NoSession("a".into()))
        );
        e.shutdown();
    }

    #[test]
    fn telemetry_and_provider_see_the_physical_unit() {
        let m = MockHidBackend::new();
        let mut info = sim_info("a");
        info.serial_number = Some("SN-42".into());
        m.add_device(info, simulated_descriptor());
        m.add_device(sim_info("b"), simulated_descriptor());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        let provider: Arc<dyn ConfigProvider> =
            Arc::new(move |d: &DeviceDefinition, i: &HidDeviceInfo| {
                seen2.lock().unwrap().push(i.unit_key(&d.id));
                BTreeMap::new()
            });
        let e = Engine::start(
            Arc::new(m.clone()),
            DeviceRegistry::with_builtins(),
            provider,
            options(),
        );
        wait_for(|| e.telemetry().len() == 2);
        let mut units: Vec<String> = e.telemetry().into_iter().map(|t| t.unit).collect();
        units.sort();
        assert_eq!(units, ["openpedal-simulator", "openpedal-simulator--sn42"]);
        let mut provided = seen.lock().unwrap().clone();
        provided.sort();
        assert_eq!(provided, units);
        e.shutdown();
    }

    #[test]
    fn unsupported_game_controllers_are_listed() {
        let m = MockHidBackend::new();
        m.add_device(
            HidDeviceInfo {
                path: "pad".into(),
                vendor_id: 9,
                product_id: 9,
                usage_page: 1,
                usage: 5,
                ..Default::default()
            },
            vec![],
        );
        m.add_device(
            HidDeviceInfo {
                path: "kbd".into(),
                usage_page: 1,
                usage: 6,
                ..Default::default()
            },
            vec![],
        );
        let e = Engine::start(
            Arc::new(m.clone()),
            DeviceRegistry::with_builtins(),
            no_configs(),
            options(),
        );
        wait_for(|| e.unsupported_devices().len() == 1);
        assert_eq!(e.unsupported_devices()[0].path, "pad");
        m.remove_device("pad");
        wait_for(|| e.unsupported_devices().is_empty());
        e.shutdown();
    }

    #[test]
    fn failed_session_is_retried_while_device_stays_present() {
        // Review R07: the read fails but the path never disappears from
        // enumeration; the engine must recover on its own.
        let m = MockHidBackend::new();
        m.add_device(sim_info("a"), simulated_descriptor());
        m.push_reads("a", [ReadStep::Error(HidError::Backend("glitch".into()))]);
        let e = Engine::start(
            Arc::new(m.clone()),
            DeviceRegistry::with_builtins(),
            no_configs(),
            options(),
        );
        next_event(&e, |ev| matches!(ev, EngineEvent::SessionFailed { .. }));
        wait_for(|| m.open_count("a") >= 2);
        m.push_reads("a", [ReadStep::Report(vec![9, 0, 9, 0, 9, 0])]);
        wait_for(|| {
            e.telemetry()
                .first()
                .is_some_and(|t| t.reports >= 1 && t.state == SessionState::Running)
        });
        e.shutdown();
    }

    #[test]
    fn open_failure_is_reported_and_retried_with_backoff() {
        let m = MockHidBackend::new();
        m.add_device(sim_info("a"), simulated_descriptor());
        m.set_open_failure("a", Some(HidError::Backend("busy".into())));
        let e = Engine::start(
            Arc::new(m.clone()),
            DeviceRegistry::with_builtins(),
            no_configs(),
            options(),
        );
        next_event(&e, |ev| matches!(ev, EngineEvent::SessionFailed { .. }));
        wait_for(|| {
            e.telemetry()
                .first()
                .is_some_and(|t| matches!(t.state, SessionState::Error(_)))
        });
        m.set_open_failure("a", None);
        next_event(&e, |ev| matches!(ev, EngineEvent::DeviceArrived { .. }));
        assert_eq!(m.open_count("a"), 1);
        e.shutdown();
    }

    #[test]
    fn config_provider_is_used() {
        let m = MockHidBackend::new();
        m.add_device(sim_info("a"), simulated_descriptor());
        let provider: Arc<dyn ConfigProvider> =
            Arc::new(|_: &DeviceDefinition, _: &HidDeviceInfo| {
                let mut c = BTreeMap::new();
                c.insert(
                    AxisId::Throttle,
                    AxisConfig {
                        invert: true,
                        deadzone: openpedal_core::Deadzone::NONE,
                        ..Default::default()
                    },
                );
                c
            });
        let e = Engine::start(
            Arc::new(m.clone()),
            DeviceRegistry::with_builtins(),
            provider,
            options(),
        );
        next_event(&e, |ev| matches!(ev, EngineEvent::DeviceArrived { .. }));
        m.push_reads("a", [ReadStep::Report(vec![0xFF, 0xFF, 0, 0, 0, 0])]);
        wait_for(|| e.telemetry().first().is_some_and(|t| t.reports == 1));
        assert_eq!(
            e.telemetry()[0].axes[0].output,
            0.0,
            "inverted by provider config"
        );
        e.shutdown();
    }

    #[test]
    fn simulated_backend_end_to_end() {
        let e = Engine::start(
            Arc::new(SimulatedBackend::new()),
            DeviceRegistry::with_builtins(),
            no_configs(),
            options(),
        );
        next_event(&e, |ev| matches!(ev, EngineEvent::DeviceArrived { .. }));
        wait_for(|| e.telemetry().first().is_some_and(|t| t.reports > 20));
        let t = &e.telemetry()[0];
        assert_eq!(t.axes.len(), 3);
        assert!(
            t.latency.p99_us < 1000,
            "processing p99 under 1 ms: {:?}",
            t.latency
        );
        e.shutdown();
    }

    #[test]
    fn drop_shuts_down_cleanly() {
        let m = MockHidBackend::new();
        m.add_device(sim_info("a"), simulated_descriptor());
        let e = Engine::start(
            Arc::new(m),
            DeviceRegistry::with_builtins(),
            no_configs(),
            options(),
        );
        next_event(&e, |ev| matches!(ev, EngineEvent::DeviceArrived { .. }));
        drop(e);
    }
}
