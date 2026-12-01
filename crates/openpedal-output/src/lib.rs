//! # openpedal-output
//!
//! Where processed pedal values go (architecture §5, ADR-0004/0005):
//!
//! * [`OutputBackend`] – the common interface.
//! * [`NullBackend`] – monitor-only mode: values are discarded.
//! * [`RecordingBackend`] – keeps every frame (tests and diagnostics).
//! * [`VJoyBackend`] – feeds a vJoy virtual joystick.

mod backend;
pub mod vjoy;

pub use backend::{
    BackendKind, NullBackend, OutputBackend, OutputError, OutputLayout, RecordingBackend,
    RecordingHandle,
};
pub use vjoy::{AxisMapping, AxisMix, VJoyBackend, combined_value, rudder_value, scale_to_vjoy};
