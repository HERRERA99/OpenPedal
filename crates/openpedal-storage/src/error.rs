use std::path::PathBuf;

use openpedal_core::{AxisId, ConfigError};
use thiserror::Error;

/// Errors from the storage layer.
#[derive(Debug, Error)]
pub enum StorageError {
    /// A profile share code could not be read.
    #[error("this is not a valid OpenPedal profile code: {0}")]
    InvalidShareCode(String),
    /// File-system error.
    #[error("{path}: {source}")]
    Io {
        /// Path involved.
        path: PathBuf,
        /// Cause.
        source: std::io::Error,
    },
    /// TOML parse error.
    #[error("{path}: invalid file: {source}")]
    Parse {
        /// File.
        path: PathBuf,
        /// Cause.
        source: toml::de::Error,
    },
    /// TOML serialization error.
    #[error("could not serialize: {0}")]
    Serialize(#[from] toml::ser::Error),
    /// A profile failed validation.
    #[error("invalid profile: {0}")]
    InvalidProfile(String),
    /// An axis configuration in a profile failed validation.
    #[error("invalid configuration for axis `{axis}`: {source}")]
    InvalidAxis {
        /// Axis.
        axis: AxisId,
        /// Cause.
        source: ConfigError,
    },
    /// The file was written by a newer OpenPedal and is read-only.
    #[error(
        "{path} was written by a newer version (schema {found} > {supported}) and is read-only"
    )]
    ReadOnly {
        /// File.
        path: PathBuf,
        /// Version in the file.
        found: u32,
        /// Highest supported version.
        supported: u32,
    },
    /// A migration is missing or failed.
    #[error("cannot migrate from schema version {from}: {reason}")]
    Migration {
        /// Starting version.
        from: u32,
        /// Reason.
        reason: String,
    },
    /// The requested profile does not exist.
    #[error("profile `{0}` not found")]
    NotFound(String),
    /// A profile targets a different device than expected.
    #[error("profile is for device `{found}`, expected `{expected}`")]
    DeviceMismatch {
        /// Expected device id.
        expected: String,
        /// Device id in the profile.
        found: String,
    },
    /// A profile configures an axis the device does not have.
    #[error("device `{device}` has no axis `{axis}`")]
    UnknownAxis {
        /// Device id.
        device: String,
        /// Axis.
        axis: AxisId,
    },
    /// No definition is known for the device a profile names.
    #[error("unknown device `{0}`")]
    UnknownDevice(String),
    /// The per-user directories could not be determined.
    #[error("could not determine the user data directory")]
    NoHomeDir,
}

impl StorageError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        StorageError::Io {
            path: path.into(),
            source,
        }
    }
}
