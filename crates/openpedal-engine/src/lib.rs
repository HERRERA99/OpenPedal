//! # openpedal-engine
//!
//! Runs the real-time pipeline for every connected pedal set
//! (architecture §6):
//!
//! * [`Engine`] – supervisor: hotplug, session lifecycle, retries.
//! * [`session`] – one thread per device: read → decode → process → write.
//! * [`telemetry`] – lock-light "latest value" publication for the UI.
//! * [`latency`] – rolling processing-latency statistics.
//! * [`probe`] – [`AxisProbe`], raw axis reading for the pedal setup.
//! * [`coordinator`] – [`VirtualOutputCoordinator`], the single owner of
//!   HidHide hiding and global cloaking (reviews R05, R12, R13).

pub mod coordinator;
mod engine;
pub mod latency;
pub mod probe;
pub mod session;
pub mod telemetry;

pub use coordinator::{ActivationError, HidHideControl, LedgerStore, VirtualOutputCoordinator};
pub use engine::{ConfigProvider, Engine, EngineEvent, EngineOptions};
pub use probe::{AxisProbe, ProbeError, ProbeSnapshot};
pub use session::{SessionCommand, SessionState};
pub use telemetry::{AxisTelemetry, CalibrationProgress, DeviceTelemetry, LatestSlot};
