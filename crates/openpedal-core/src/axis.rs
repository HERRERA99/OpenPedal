use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Stable logical identifier of a pedal axis.
///
/// Serialized as a lowercase string: `"throttle"`, `"brake"`, `"clutch"`, or
/// `"custom-<n>"` for additional axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AxisId {
    /// Accelerator pedal.
    Throttle,
    /// Brake pedal.
    Brake,
    /// Clutch pedal.
    Clutch,
    /// Any additional axis (handbrake, rudder, …).
    Custom(u8),
}

impl AxisId {
    /// The three standard pedals, in display order.
    pub const STANDARD: [AxisId; 3] = [AxisId::Throttle, AxisId::Brake, AxisId::Clutch];

    /// The canonical string form (also used in profile files).
    pub fn as_key(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for AxisId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AxisId::Throttle => f.write_str("throttle"),
            AxisId::Brake => f.write_str("brake"),
            AxisId::Clutch => f.write_str("clutch"),
            AxisId::Custom(n) => write!(f, "custom-{n}"),
        }
    }
}

/// Error returned when parsing an [`AxisId`] from text fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown axis id `{0}` (expected throttle, brake, clutch or custom-<n>)")]
pub struct ParseAxisIdError(pub String);

impl FromStr for AxisId {
    type Err = ParseAxisIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "throttle" => Ok(AxisId::Throttle),
            "brake" => Ok(AxisId::Brake),
            "clutch" => Ok(AxisId::Clutch),
            other => other
                .strip_prefix("custom-")
                .and_then(|n| n.parse::<u8>().ok())
                .map(AxisId::Custom)
                .ok_or_else(|| ParseAxisIdError(other.to_owned())),
        }
    }
}

impl Serialize for AxisId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for AxisId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// Native (logical) integer range a device reports for an axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawRange {
    /// Smallest value the device can report.
    pub min: i32,
    /// Largest value the device can report.
    pub max: i32,
}

impl RawRange {
    /// Creates a range; `min` and `max` are swapped if given reversed.
    pub fn new(min: i32, max: i32) -> Self {
        if min <= max {
            Self { min, max }
        } else {
            Self { min: max, max: min }
        }
    }

    /// Range for an unsigned field of `bits` bits (`0..=2^bits-1`).
    ///
    /// `bits` is clamped to `1..=31`.
    pub fn unsigned_bits(bits: u32) -> Self {
        let bits = bits.clamp(1, 31);
        Self {
            min: 0,
            max: ((1i64 << bits) - 1) as i32,
        }
    }

    /// Width of the range (`max - min`) as `i64` to avoid overflow.
    pub fn span(&self) -> i64 {
        i64::from(self.max) - i64::from(self.min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_parse_round_trip() {
        for id in [
            AxisId::Throttle,
            AxisId::Brake,
            AxisId::Clutch,
            AxisId::Custom(0),
            AxisId::Custom(255),
        ] {
            assert_eq!(id.to_string().parse::<AxisId>().unwrap(), id);
        }
    }

    #[test]
    fn as_key_matches_display() {
        assert_eq!(AxisId::Brake.as_key(), "brake");
        assert_eq!(AxisId::Custom(3).as_key(), "custom-3");
    }

    #[test]
    fn parse_rejects_unknown() {
        assert!("gas".parse::<AxisId>().is_err());
        assert!("custom-".parse::<AxisId>().is_err());
        assert!("custom-256".parse::<AxisId>().is_err());
        assert!("Throttle".parse::<AxisId>().is_err());
    }

    #[test]
    fn serde_uses_lowercase_strings() {
        #[derive(Serialize, Deserialize)]
        struct W {
            a: AxisId,
        }
        let s = toml::to_string(&W {
            a: AxisId::Custom(7),
        })
        .unwrap();
        assert_eq!(s.trim(), "a = \"custom-7\"");
        let w: W = toml::from_str("a = \"clutch\"").unwrap();
        assert_eq!(w.a, AxisId::Clutch);
        assert!(toml::from_str::<W>("a = \"nope\"").is_err());
    }

    #[test]
    fn standard_order() {
        assert_eq!(
            AxisId::STANDARD,
            [AxisId::Throttle, AxisId::Brake, AxisId::Clutch]
        );
    }

    #[test]
    fn raw_range_new_swaps_reversed() {
        assert_eq!(RawRange::new(10, 2), RawRange { min: 2, max: 10 });
        assert_eq!(RawRange::new(-5, 5), RawRange { min: -5, max: 5 });
    }

    #[test]
    fn raw_range_unsigned_bits() {
        assert_eq!(RawRange::unsigned_bits(8).max, 255);
        assert_eq!(RawRange::unsigned_bits(16).max, 65535);
        assert_eq!(RawRange::unsigned_bits(0).max, 1);
        assert_eq!(RawRange::unsigned_bits(40).max, i32::MAX);
    }

    #[test]
    fn raw_range_span_no_overflow() {
        assert_eq!(
            RawRange::new(i32::MIN, i32::MAX).span(),
            i64::from(u32::MAX)
        );
        assert_eq!(RawRange::new(3, 3).span(), 0);
    }
}
