//! # openpedal-core
//!
//! Pure domain model and signal processing for OpenPedal.
//!
//! This crate performs **no I/O** and has no OS dependencies. It contains:
//!
//! * [`AxisId`] – logical identifiers for pedal axes.
//! * [`AxisConfig`] and its parts ([`Calibration`], [`Deadzone`],
//!   [`ResponseCurve`], [`OutputRange`], [`Smoothing`]) – user settings.
//! * [`AxisPipeline`] – the real-time processing chain described in
//!   `docs/signal-pipeline.md`.
//! * [`CalibrationRecorder`] – the logic behind the calibration wizard, and
//!   [`noise`] – the sensor noise check it runs.
//!
//! The hot path ([`AxisPipeline::process`]) never allocates.

mod axis;
mod calibration;
mod config;
mod curve;
mod error;
pub mod noise;
mod pipeline;

pub use axis::{AxisId, ParseAxisIdError, RawRange};
pub use calibration::{CalibrationError, CalibrationRecorder, MIN_TRAVEL_FRACTION};
pub use config::{
    AxisConfig, AxisOverride, BackendPreference, Calibration, Deadzone, OutputRange, Smoothing,
};
pub use curve::{
    CompiledCurve, GAMMA_RANGE, MAX_POINTS, MIN_POINT_SPACING, MIN_POINTS, Preset, ResponseCurve,
    Spline,
};
pub use error::ConfigError;
pub use pipeline::{AxisPipeline, AxisSample};
