//! Profile share codes (`docs/profile-sharing.md`): a profile as one line of
//! text that can be pasted in a chat or forum and imported with one click.
//!
//! Format: `OPENPEDAL1:` + base64url (no padding) of the profile's TOML
//! compressed with raw DEFLATE. Browsers make the same code with
//! `CompressionStream("deflate-raw")`, so the website gallery can offer it.
//!
//! Calibrations are left out: they describe one physical unit and would be
//! wrong on anyone else's pedals.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::error::StorageError;
use crate::profile::Profile;

/// Prefix (and format version) of every share code.
pub const SHARE_PREFIX: &str = "OPENPEDAL1:";
/// Largest profile text a code may expand to.
pub const MAX_SHARED_TOML: usize = 64 * 1024;
/// Largest code accepted (a profile compresses far below this).
const MAX_CODE_LEN: usize = 128 * 1024;

/// The share code of a profile, without its calibrations.
pub fn encode(profile: &Profile) -> Result<String, StorageError> {
    let mut p = profile.clone();
    for axis in p.axes.values_mut() {
        axis.calibration = None;
    }
    let text = p.to_toml()?;
    let packed = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 9);
    Ok(format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(packed)))
}

/// The profile TOML inside a share code. Whitespace and line breaks inside
/// the code (from chat apps wrapping it) are ignored, as is text before the
/// prefix.
pub fn decode(code: &str) -> Result<String, StorageError> {
    let bad = |why: &str| StorageError::InvalidShareCode(why.to_owned());
    if code.len() > MAX_CODE_LEN {
        return Err(bad("too long"));
    }
    let start = code
        .find(SHARE_PREFIX)
        .ok_or_else(|| bad("it does not start with OPENPEDAL1:"))?;
    let body: String = code[start + SHARE_PREFIX.len()..]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let packed = URL_SAFE_NO_PAD
        .decode(body.trim_end_matches('='))
        .map_err(|_| bad("it is incomplete or damaged"))?;
    let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, MAX_SHARED_TOML)
        .map_err(|_| bad("it is incomplete, damaged or too large"))?;
    String::from_utf8(bytes).map_err(|_| bad("it does not contain a profile"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpedal_core::{AxisId, AxisOverride, Calibration, Deadzone, ResponseCurve};

    fn profile() -> Profile {
        let mut p = Profile::new("Race", "thrustmaster-t3pm");
        p.notes = "Trail braking, GT3".into();
        p.axes.insert(
            AxisId::Brake,
            AxisOverride {
                calibration: Some(Calibration { min: 10, max: 990 }),
                deadzone: Some(Deadzone {
                    lower: 0.03,
                    upper: 0.02,
                }),
                curve: Some(ResponseCurve::Gamma { gamma: 1.6 }),
                ..AxisOverride::default()
            },
        );
        p
    }

    #[test]
    fn round_trip_without_calibration() {
        let code = encode(&profile()).unwrap();
        assert!(code.starts_with(SHARE_PREFIX));
        assert!(code.len() < 600, "{} chars", code.len());
        let text = decode(&code).unwrap();
        let back: Profile = toml::from_str(&text).unwrap();
        assert_eq!(back.name, "Race");
        assert_eq!(back.notes, "Trail braking, GT3");
        let brake = &back.axes[&AxisId::Brake];
        assert_eq!(brake.calibration, None, "calibration is not shared");
        assert_eq!(brake.curve, Some(ResponseCurve::Gamma { gamma: 1.6 }));
    }

    #[test]
    fn tolerates_wrapping_and_surrounding_text() {
        let code = encode(&profile()).unwrap();
        let (a, b) = code.split_at(30);
        let pasted = format!("My setup: {a}\n  {b}  \n");
        assert_eq!(decode(&pasted).unwrap(), decode(&code).unwrap());
    }

    #[test]
    fn rejects_bad_codes() {
        for bad in [
            "",
            "hello",
            "OPENPEDAL1:",
            "OPENPEDAL1:@@@",
            "OPENPEDAL1:aGVsbG8",
        ] {
            assert!(
                matches!(decode(bad), Err(StorageError::InvalidShareCode(_))),
                "{bad:?}"
            );
        }
        // A "zip bomb": 1 MB of zeros must not be expanded.
        let bomb = miniz_oxide::deflate::compress_to_vec(&vec![b'a'; 1 << 20], 9);
        let code = format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(bomb));
        assert!(matches!(
            decode(&code),
            Err(StorageError::InvalidShareCode(_))
        ));
        assert!(decode(&"x".repeat(MAX_CODE_LEN + 1)).is_err());
    }
}
