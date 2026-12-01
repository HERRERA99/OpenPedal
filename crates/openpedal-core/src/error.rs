use thiserror::Error;

/// A validation error in a user-supplied axis configuration.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ConfigError {
    /// A value that must lie in `0.0..=1.0` did not.
    #[error("{field} must be between 0 and 1 (got {value})")]
    OutOfUnitRange {
        /// Name of the offending field.
        field: &'static str,
        /// The rejected value.
        value: f32,
    },
    /// `lower + upper` dead zone is too large to leave usable travel.
    #[error("dead zones leave no usable travel (lower {lower} + upper {upper} must be < 0.9)")]
    DeadzoneTooLarge {
        /// Lower dead zone.
        lower: f32,
        /// Upper dead zone.
        upper: f32,
    },
    /// Gamma exponent outside the supported range.
    #[error("gamma must be in (0.05, 20] (got {0})")]
    InvalidGamma(f32),
    /// Wrong number of curve control points.
    #[error("a point curve needs between 2 and 10 points (got {0})")]
    PointCount(usize),
    /// Curve points are not strictly increasing in x.
    #[error("curve points must have strictly increasing x (index {0})")]
    PointsNotIncreasing(usize),
    /// Point curves must start at (0,0) and end at (1,1); use the output
    /// range for floors and ceilings.
    #[error("curve must start at (0,0) and end at (1,1); use the output range for offsets")]
    PointsNotAnchored,
    /// Curve points decrease in y, which would make the response non-monotone.
    #[error("curve points must have non-decreasing y (index {0})")]
    PointsNotMonotone(usize),
    /// Smoothing factor outside `(0, 1]`.
    #[error("smoothing alpha must be in (0, 1] (got {0})")]
    InvalidAlpha(f32),
    /// One Euro parameters outside their ranges.
    #[error(
        "One Euro filter needs min_cutoff_hz in 0.05..=100 and beta in 0..=100 (got {min_cutoff_hz}, {beta})"
    )]
    InvalidOneEuro {
        /// Cut-off at rest.
        min_cutoff_hz: f32,
        /// Speed coefficient.
        beta: f32,
    },
    /// Output range is empty or reversed.
    #[error("output range min ({min}) must be < max ({max})")]
    InvalidOutputRange {
        /// Minimum.
        min: f32,
        /// Maximum.
        max: f32,
    },
    /// Calibration range is empty or reversed.
    #[error("calibration min ({min}) must be < max ({max})")]
    InvalidCalibration {
        /// Minimum raw value.
        min: i32,
        /// Maximum raw value.
        max: i32,
    },
    /// A value was NaN or infinite.
    #[error("{0} must be a finite number")]
    NotFinite(&'static str),
}
