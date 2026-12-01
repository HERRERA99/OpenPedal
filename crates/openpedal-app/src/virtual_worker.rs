//! Turning the virtual output on and off off the UI thread.
//!
//! Hiding a pedal runs `HidHideCLI.exe` six or seven times and opens vJoy:
//! about half a second during which the window could not repaint, so the
//! app looked frozen. [`VirtualWorker`] owns the coordinator on a thread of
//! its own and runs the operations **in order** (a release queued before an
//! activation finishes first), while the UI shows what is happening and
//! reads the results on its timer.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use openpedal_output::{OutputBackend, OutputLayout};

/// What the worker needs from the virtual output coordinator.
pub trait VirtualOps: Send + 'static {
    /// Opens `backend`, hides the device and turns cloaking on.
    fn activate(
        &mut self,
        instance: &str,
        backend: &mut dyn OutputBackend,
        layout: &OutputLayout,
    ) -> Result<(), String>;
    /// Gives a device back to games.
    fn release(&mut self, instance: &str) -> Result<(), String>;
    /// Unhides every device OpenPedal may have hidden; returns problems.
    fn unhide_all(
        &mut self,
        candidates: &[String],
        supported: &dyn Fn(&str) -> bool,
    ) -> Vec<String>;
}

/// Why an activation did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivateError {
    /// HidHide is not set up (no coordinator).
    NeedsSetup,
    /// The device path has no Windows instance id.
    NotHideable,
    /// The coordinator or the driver failed.
    Failed(String),
}

/// An operation for the worker.
pub enum Op<C> {
    /// Turn the virtual output on for a device.
    Activate {
        /// HID path (session key).
        path: String,
        /// Device definition id.
        device_id: String,
        /// Windows instance id, if the path has one.
        instance: Option<String>,
        /// Axes the backend publishes.
        layout: OutputLayout,
        /// The backend to open (vJoy).
        backend: Box<dyn OutputBackend>,
        /// Opaque data handed back with the result.
        tag: u32,
    },
    /// Give a device back to games (after its session dropped the backend).
    Release {
        /// HID path.
        path: String,
        /// Windows instance id.
        instance: Option<String>,
    },
    /// Unhide everything.
    UnhideAll {
        /// Instance ids to consider.
        candidates: Vec<String>,
        /// Whether an instance id belongs to a supported pedal set.
        supported: Box<dyn Fn(&str) -> bool + Send>,
    },
    /// Provide the coordinator once HidHide is installed.
    SetCoordinator(C),
}

/// A finished operation.
pub enum Done {
    /// Result of [`Op::Activate`]; on success, the opened backend to hand to
    /// the session.
    Activated {
        /// HID path.
        path: String,
        /// Device definition id.
        device_id: String,
        /// Opened backend, or why not.
        result: Result<Box<dyn OutputBackend>, ActivateError>,
        /// The `tag` of the operation.
        tag: u32,
    },
    /// Result of [`Op::Release`].
    Released {
        /// HID path.
        path: String,
        /// Error, if any.
        error: Option<String>,
    },
    /// Result of [`Op::UnhideAll`].
    UnhiddenAll {
        /// Problems, empty on success.
        problems: Vec<String>,
    },
}

/// Time the session gets to drop its vJoy backend before the device is
/// unhidden (it was a `sleep` on the UI thread before).
pub const RELEASE_GRACE: Duration = Duration::from_millis(40);

fn run<C: VirtualOps>(mut coordinator: Option<C>, ops: &Receiver<Op<C>>, done: &Sender<Done>) {
    for op in ops {
        let result = match op {
            Op::Activate {
                path,
                device_id,
                instance,
                layout,
                mut backend,
                tag,
            } => {
                let result = match (instance, coordinator.as_mut()) {
                    (None, _) => Err(ActivateError::NotHideable),
                    (Some(_), None) => Err(ActivateError::NeedsSetup),
                    (Some(id), Some(c)) => c
                        .activate(&id, backend.as_mut(), &layout)
                        .map(|()| backend)
                        .map_err(ActivateError::Failed),
                };
                Done::Activated {
                    path,
                    device_id,
                    result,
                    tag,
                }
            }
            Op::Release { path, instance } => {
                std::thread::sleep(RELEASE_GRACE);
                let error = match (instance, coordinator.as_mut()) {
                    (Some(id), Some(c)) => c.release(&id).err(),
                    _ => None,
                };
                Done::Released { path, error }
            }
            Op::UnhideAll {
                candidates,
                supported,
            } => Done::UnhiddenAll {
                problems: match coordinator.as_mut() {
                    Some(c) => c.unhide_all(&candidates, supported.as_ref()),
                    None => vec!["HidHide".into()],
                },
            },
            Op::SetCoordinator(c) => {
                if coordinator.is_none() {
                    coordinator = Some(c);
                }
                continue;
            }
        };
        if done.send(result).is_err() {
            break;
        }
    }
}

/// The worker thread and its queues.
pub struct VirtualWorker<C: VirtualOps> {
    ops: Option<Sender<Op<C>>>,
    done: Receiver<Done>,
    thread: Option<JoinHandle<()>>,
    pending: usize,
    has_coordinator: bool,
}

impl<C: VirtualOps> VirtualWorker<C> {
    /// Starts the worker; `coordinator` is `None` until HidHide is set up.
    pub fn start(coordinator: Option<C>) -> Self {
        let has_coordinator = coordinator.is_some();
        let (ops_tx, ops_rx) = channel();
        let (done_tx, done) = channel();
        let thread = std::thread::Builder::new()
            .name("virtual-output".into())
            .spawn(move || run(coordinator, &ops_rx, &done_tx))
            .ok();
        Self {
            ops: Some(ops_tx),
            done,
            thread,
            pending: 0,
            has_coordinator,
        }
    }

    /// Whether a coordinator was given (HidHide is usable).
    pub fn has_coordinator(&self) -> bool {
        self.has_coordinator
    }

    /// Queues an operation.
    pub fn send(&mut self, op: Op<C>) {
        if matches!(op, Op::SetCoordinator(_)) {
            self.has_coordinator = true;
        } else {
            self.pending += 1;
        }
        if let Some(tx) = &self.ops {
            let _ = tx.send(op);
        }
    }

    /// Operations queued and not finished yet.
    pub fn pending(&self) -> usize {
        self.pending
    }

    /// Finished operations since the last call.
    pub fn poll(&mut self) -> Vec<Done> {
        let out: Vec<Done> = self.done.try_iter().collect();
        self.pending = self.pending.saturating_sub(out.len());
        out
    }

    /// Runs the remaining operations and stops the thread (shutdown).
    pub fn finish(mut self) -> Vec<Done> {
        self.ops = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.done.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpedal_core::AxisId;
    use openpedal_output::RecordingBackend;
    use std::sync::{Arc, Mutex};

    /// Records calls; fails the activation of instance `BAD`.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Vec<String>>>);

    impl VirtualOps for Fake {
        fn activate(
            &mut self,
            instance: &str,
            backend: &mut dyn OutputBackend,
            layout: &OutputLayout,
        ) -> Result<(), String> {
            // Slow, like the real HidHide CLI.
            std::thread::sleep(Duration::from_millis(30));
            self.0.lock().unwrap().push(format!("activate {instance}"));
            if instance == "BAD" {
                return Err("HidHide failed".into());
            }
            backend.open(layout).map_err(|e| e.to_string())
        }
        fn release(&mut self, instance: &str) -> Result<(), String> {
            self.0.lock().unwrap().push(format!("release {instance}"));
            Ok(())
        }
        fn unhide_all(
            &mut self,
            candidates: &[String],
            supported: &dyn Fn(&str) -> bool,
        ) -> Vec<String> {
            let n = candidates.iter().filter(|c| supported(c)).count();
            self.0.lock().unwrap().push(format!("unhide {n}"));
            Vec::new()
        }
    }

    fn activate(path: &str, instance: Option<&str>) -> Op<Fake> {
        Op::Activate {
            path: path.into(),
            device_id: "t3pm".into(),
            instance: instance.map(Into::into),
            layout: OutputLayout {
                axes: vec![AxisId::Brake],
            },
            backend: Box::new(RecordingBackend::new()),
            tag: 7,
        }
    }

    fn wait_for(w: &mut VirtualWorker<Fake>, n: usize) -> Vec<Done> {
        let mut out = Vec::new();
        for _ in 0..500 {
            out.extend(w.poll());
            if out.len() >= n {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        out
    }

    #[test]
    fn operations_run_in_order_off_the_caller_thread() {
        let fake = Fake::default();
        let mut w = VirtualWorker::start(Some(fake.clone()));
        let t = std::time::Instant::now();
        w.send(Op::Release {
            path: "p".into(),
            instance: Some("A".into()),
        });
        w.send(activate("p", Some("A")));
        assert!(t.elapsed() < Duration::from_millis(20), "send never blocks");
        assert_eq!(w.pending(), 2);
        let done = wait_for(&mut w, 2);
        assert_eq!(w.pending(), 0);
        assert!(matches!(&done[0], Done::Released { error: None, .. }));
        match &done[1] {
            Done::Activated {
                path,
                result: Ok(_),
                tag: 7,
                ..
            } => assert_eq!(path, "p"),
            _ => panic!("activation failed"),
        }
        assert_eq!(*fake.0.lock().unwrap(), ["release A", "activate A"]);
    }

    #[test]
    fn errors_come_back_as_results() {
        let mut none: VirtualWorker<Fake> = VirtualWorker::start(None);
        assert!(!none.has_coordinator());
        none.send(activate("p", Some("A")));
        none.send(activate("q", None));
        let done = wait_for(&mut none, 2);
        let errors: Vec<ActivateError> = done
            .into_iter()
            .filter_map(|d| match d {
                Done::Activated { result: Err(e), .. } => Some(e),
                _ => None,
            })
            .collect();
        assert_eq!(
            errors,
            [ActivateError::NeedsSetup, ActivateError::NotHideable]
        );

        // HidHide installed later.
        none.send(Op::SetCoordinator(Fake::default()));
        assert!(none.has_coordinator());
        none.send(activate("p", Some("BAD")));
        let done = wait_for(&mut none, 1);
        assert!(matches!(
            &done[0],
            Done::Activated {
                result: Err(ActivateError::Failed(_)),
                ..
            }
        ));
    }

    #[test]
    fn finish_runs_what_is_queued() {
        let fake = Fake::default();
        let mut w = VirtualWorker::start(Some(fake.clone()));
        w.send(Op::UnhideAll {
            candidates: vec!["A".into(), "B".into()],
            supported: Box::new(|id| id == "A"),
        });
        w.send(Op::Release {
            path: "p".into(),
            instance: Some("A".into()),
        });
        let done = w.finish();
        assert_eq!(done.len(), 2);
        assert_eq!(*fake.0.lock().unwrap(), ["unhide 1", "release A"]);
    }
}
