//! # openpedal-devices
//!
//! Everything OpenPedal knows about specific hardware, independent of how
//! bytes are read from the OS:
//!
//! * [`HidDeviceInfo`] – what enumeration tells us about a HID device.
//! * [`descriptor`] – a pure-Rust HID **report descriptor** parser.
//! * [`bits`] – bit-field extraction from raw reports.
//! * [`DeviceDefinition`] – declarative device description loaded from TOML
//!   (see `devices/*.toml` and `docs/device-support.md`).
//! * [`DeviceDriver`] / [`GenericHidDriver`] – decode reports into raw axis
//!   values.
//! * [`DeviceRegistry`] – matches enumerated devices to definitions.

pub mod bits;
mod definition;
pub mod descriptor;
mod driver;
mod info;
mod registry;

pub use definition::{
    AxisDefinition, Capabilities, DefinitionError, DeviceDefinition, DeviceMatch, OnDeviceSupport,
    SCHEMA_VERSION, is_valid_device_id,
};
pub use driver::{
    AxisDescriptor, AxisFrame, DecodeError, DeviceDescriptor, DeviceDriver, DriverError,
    GenericHidDriver,
};
pub use info::HidDeviceInfo;
pub use registry::{BUILTIN_DEFINITIONS, DeviceRegistry, RegistryError};
