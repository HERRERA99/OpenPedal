//! # openpedal-hid
//!
//! Access to HID devices behind small traits, so everything above this crate
//! can be tested without hardware:
//!
//! * [`HidBackend`] / [`HidReader`] – enumeration and reading.
//! * [`HidApiBackend`] – the real backend (hidapi, Windows native).
//! * [`MockHidBackend`] – scripted devices for tests.
//! * [`SimulatedBackend`] – a virtual pedal set that moves by itself, for
//!   demos and UI work without hardware (`openpedal-app --simulate`).
//! * [`recording`] – the `.oprec` capture format.
//! * [`hotplug`] – arrival/removal detection by polling.

mod backend;
mod hex;
mod hidapi_backend;
pub mod hotplug;
mod mock;
pub mod recording;
pub use recording::MAX_INPUT_REPORT;
mod simulated;

pub use backend::{HidBackend, HidError, HidReader};
pub use hex::{decode_hex, encode_hex};
pub use hidapi_backend::HidApiBackend;
pub use mock::{MockHidBackend, ReadStep};
pub use simulated::{SIMULATED_PID, SIMULATED_VID, SimulatedBackend, simulated_descriptor};
