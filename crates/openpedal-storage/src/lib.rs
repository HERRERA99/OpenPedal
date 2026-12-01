//! # openpedal-storage
//!
//! Persistence for OpenPedal (see `docs/configuration.md`, ADR-0007):
//!
//! * [`Paths`] – where everything lives (per-user or portable).
//! * [`atomic::write_atomic`] – crash-safe file replacement.
//! * [`ProfileStore`] / [`Profile`] – named per-device profiles, with
//!   versioned migrations ([`migrate`]).
//! * [`DeviceCalibrations`] and [`resolve`] – device-default calibration and
//!   override precedence.
//! * [`Settings`] – application settings.
//! * [`share`] – profile share codes.
//! * [`zip`] – the minimal ZIP writer of the diagnostics archive.
//! * [`HiddenDevicesLedger`] – recovery record for devices hidden via
//!   HidHide.

pub mod atomic;
mod calibration;
mod error;
mod ledger;
pub mod migrate;
mod paths;
mod profile;
mod settings;
pub mod share;
pub mod zip;

pub use calibration::{DeviceCalibrations, resolve};
pub use error::StorageError;
pub use ledger::{CloakingRecord, HiddenDevicesLedger, LedgerEntry, LedgerState};
pub use paths::{PORTABLE_FLAG, Paths};
pub use profile::{
    CURRENT_PROFILE_VERSION, LoadedProfile, MAX_NAME_LEN, Profile, ProfileEntry, ProfileStatus,
    ProfileStore, slugify,
};
pub use settings::{GameRule, Hotkeys, Language, OutputMix, Settings, Theme, exe_key};
