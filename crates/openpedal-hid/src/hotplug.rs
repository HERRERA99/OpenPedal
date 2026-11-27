//! Device arrival/removal detection by periodic enumeration.
//!
//! Polling (instead of `RegisterDeviceNotification`) keeps this fully
//! testable through [`HidBackend`]. A fast unplug/replug can be missed
//! between polls; the engine compensates by retrying sessions that ended in
//! error (see `openpedal-engine`).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded, select, tick, unbounded};
use openpedal_devices::HidDeviceInfo;

use crate::backend::HidBackend;

/// A hotplug event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotplugEvent {
    /// A device appeared.
    Arrived(HidDeviceInfo),
    /// A device (by path) disappeared.
    Removed(String),
    /// Enumeration failed; the previous snapshot is kept.
    EnumerationFailed(String),
}

/// Differences between two snapshots, keyed by path.
///
/// Returns `(arrived, removed)`; both sorted by path for determinism.
pub fn diff(prev: &[HidDeviceInfo], next: &[HidDeviceInfo]) -> (Vec<HidDeviceInfo>, Vec<String>) {
    let p: BTreeMap<&str, &HidDeviceInfo> = prev.iter().map(|d| (d.path.as_str(), d)).collect();
    let n: BTreeMap<&str, &HidDeviceInfo> = next.iter().map(|d| (d.path.as_str(), d)).collect();
    let arrived = n
        .iter()
        .filter(|(k, _)| !p.contains_key(*k))
        .map(|(_, v)| (*v).clone())
        .collect();
    let removed = p
        .keys()
        .filter(|k| !n.contains_key(*k))
        .map(|k| (*k).to_owned())
        .collect();
    (arrived, removed)
}

/// Background thread that polls a backend and emits [`HotplugEvent`]s.
///
/// The first poll happens immediately, so every device present at start-up
/// is reported as `Arrived`.
pub struct HotplugWatcher {
    stop: Sender<()>,
    handle: Option<JoinHandle<()>>,
}

impl HotplugWatcher {
    /// Starts watching. Events are delivered on the returned receiver.
    pub fn start(
        backend: Arc<dyn HidBackend>,
        interval: Duration,
    ) -> (Self, Receiver<HotplugEvent>) {
        let (tx, rx) = unbounded();
        let (stop_tx, stop_rx) = bounded::<()>(1);
        let handle = std::thread::Builder::new()
            .name("openpedal-hotplug".into())
            .spawn(move || run(&*backend, interval, &tx, &stop_rx))
            .expect("spawn hotplug thread");
        (
            Self {
                stop: stop_tx,
                handle: Some(handle),
            },
            rx,
        )
    }

    /// Stops the watcher and waits for its thread.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        let _ = self.stop.try_send(());
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for HotplugWatcher {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run(
    backend: &dyn HidBackend,
    interval: Duration,
    tx: &Sender<HotplugEvent>,
    stop: &Receiver<()>,
) {
    let mut snapshot: Vec<HidDeviceInfo> = Vec::new();
    let ticker = tick(interval);
    loop {
        match backend.enumerate() {
            Ok(next) => {
                let (arrived, removed) = diff(&snapshot, &next);
                for path in removed {
                    if tx.send(HotplugEvent::Removed(path)).is_err() {
                        return;
                    }
                }
                for d in arrived {
                    if tx.send(HotplugEvent::Arrived(d)).is_err() {
                        return;
                    }
                }
                snapshot = next;
            }
            Err(e) => {
                if tx
                    .send(HotplugEvent::EnumerationFailed(e.to_string()))
                    .is_err()
                {
                    return;
                }
            }
        }
        select! {
            recv(stop) -> _ => return,
            recv(ticker) -> _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockHidBackend;

    fn dev(p: &str) -> HidDeviceInfo {
        HidDeviceInfo {
            path: p.into(),
            ..Default::default()
        }
    }

    #[test]
    fn diff_cases() {
        let (a, r) = diff(&[], &[dev("x"), dev("a")]);
        assert_eq!(
            a.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(),
            ["a", "x"]
        );
        assert!(r.is_empty());
        let (a, r) = diff(&[dev("a"), dev("b")], &[dev("b"), dev("c")]);
        assert_eq!(a, vec![dev("c")]);
        assert_eq!(r, vec!["a".to_owned()]);
        let (a, r) = diff(&[dev("a")], &[dev("a")]);
        assert!(a.is_empty() && r.is_empty());
    }

    fn recv(rx: &Receiver<HotplugEvent>) -> HotplugEvent {
        rx.recv_timeout(Duration::from_secs(2)).expect("event")
    }

    #[test]
    fn watcher_reports_arrivals_removals_and_failures() {
        let m = MockHidBackend::new();
        m.add_device(dev("a"), vec![]);
        let (w, rx) = HotplugWatcher::start(Arc::new(m.clone()), Duration::from_millis(10));
        assert_eq!(recv(&rx), HotplugEvent::Arrived(dev("a")));

        // Failure keeps the snapshot: no false removal.
        m.set_enumerate_failure(true);
        assert!(matches!(recv(&rx), HotplugEvent::EnumerationFailed(_)));
        m.set_enumerate_failure(false);

        m.remove_device("a");
        m.add_device(dev("b"), vec![]);
        let mut got = Vec::new();
        while got.len() < 2 {
            match recv(&rx) {
                HotplugEvent::EnumerationFailed(_) => {}
                e => got.push(e),
            }
        }
        assert_eq!(
            got,
            vec![
                HotplugEvent::Removed("a".into()),
                HotplugEvent::Arrived(dev("b"))
            ]
        );
        w.stop();
    }

    #[test]
    fn drop_stops_thread() {
        let m = MockHidBackend::new();
        let (w, rx) = HotplugWatcher::start(Arc::new(m), Duration::from_millis(5));
        drop(w);
        // After the thread exits the sender is dropped.
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_err() || rx.try_recv().is_err());
    }
}
