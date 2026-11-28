//! Pedal setup: learn which HID axis is which pedal, then describe the
//! result as a regular device definition.
//!
//! The app asks the user to press one pedal at a time. [`PedalLearner`]
//! watches every candidate axis of the device and picks the one that moved
//! most; [`build_definition`] turns the answers into TOML that
//! [`DeviceDefinition::from_toml`] accepts. Everything here is pure, so it is
//! unit-tested without hardware.

use std::fmt::Write as _;

use openpedal_core::AxisId;

use crate::definition::{DefinitionError, DeviceDefinition};
use crate::descriptor::{Field, ReportLayout};
use crate::info::HidDeviceInfo;

/// Minimum movement, as a fraction of the axis range, that counts as a
/// pedal press.
pub const MIN_TRAVEL: f32 = 0.5;
/// How close to its rest value the pressed axis must come back for the step
/// to be complete.
pub const RETURN_TOLERANCE: f32 = 0.15;
/// Prefix of the ids of definitions created by the pedal setup.
pub const LEARNED_ID_PREFIX: &str = "custom-";

/// Input fields that can be a pedal: Generic Desktop X..Wheel or a
/// Simulation Controls axis, at least 6 bits and 64 logical steps wide.
pub fn candidate_axes(layout: &ReportLayout) -> Vec<Field> {
    layout
        .inputs()
        .filter(|f| {
            let axis_usage = match f.usage_page {
                0x01 => (0x30..=0x38).contains(&f.usage),
                0x02 => matches!(f.usage, 0xBA | 0xBB | 0xC4 | 0xC5 | 0xC6),
                _ => false,
            };
            axis_usage
                && f.bit_size >= 6
                && i64::from(f.logical_max) - i64::from(f.logical_min) >= 63
        })
        .copied()
        .collect()
}

/// Short name of an axis usage, for the UI ("Z", "Rz", "Slider"…).
pub fn axis_label(usage_page: u16, usage: u16) -> String {
    let known = match (usage_page, usage) {
        (0x01, 0x30) => "X",
        (0x01, 0x31) => "Y",
        (0x01, 0x32) => "Z",
        (0x01, 0x33) => "Rx",
        (0x01, 0x34) => "Ry",
        (0x01, 0x35) => "Rz",
        (0x01, 0x36) => "Slider",
        (0x01, 0x37) => "Dial",
        (0x01, 0x38) => "Wheel",
        (0x02, 0xBA) => "Rudder",
        (0x02, 0xBB) => "Throttle",
        (0x02, 0xC4) => "Accelerator",
        (0x02, 0xC5) => "Brake",
        (0x02, 0xC6) => "Clutch",
        _ => "",
    };
    if known.is_empty() {
        format!("{usage_page:02X}:{usage:02X}")
    } else {
        known.to_owned()
    }
}

/// `value` mapped to `0..=1` within the field's logical range.
pub fn normalize(field: &Field, value: i32) -> f32 {
    let lo = f64::from(field.logical_min);
    let hi = f64::from(field.logical_max);
    if hi <= lo {
        return 0.0;
    }
    (((f64::from(value) - lo) / (hi - lo)).clamp(0.0, 1.0)) as f32
}

/// Progress of one "press this pedal" step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StepStatus {
    /// Nothing has moved enough yet. `level` is the largest movement so
    /// far (0..1), for a live bar.
    Waiting {
        /// Largest movement seen, as a fraction of the range.
        level: f32,
    },
    /// An axis moved enough; waiting for the pedal to be released.
    Pressed {
        /// Index of the axis in the candidate list.
        axis: usize,
        /// Its current distance from rest (0..1).
        level: f32,
    },
    /// Pressed and released: the pedal is `axis`.
    Done {
        /// Index of the axis in the candidate list.
        axis: usize,
        /// Whether the axis reads high at rest (so it must be inverted).
        invert: bool,
    },
}

/// Watches every candidate axis during one step.
///
/// Values are `Option`s because many pedal sets only send a report while
/// something moves: an axis without a value yet takes its first reading as
/// its rest position.
#[derive(Debug, Clone)]
pub struct PedalLearner {
    baseline: Vec<Option<f32>>,
    current: Vec<Option<f32>>,
    max_dev: Vec<f32>,
    excluded: Vec<usize>,
}

impl PedalLearner {
    /// Starts a step. `baseline` holds the normalised value of every
    /// candidate with all pedals at rest (`None` if not known yet);
    /// `excluded` lists axes already assigned to another pedal.
    pub fn new(baseline: Vec<Option<f32>>, excluded: &[usize]) -> Self {
        let n = baseline.len();
        Self {
            current: baseline.clone(),
            baseline,
            max_dev: vec![0.0; n],
            excluded: excluded.to_vec(),
        }
    }

    /// Records one sample (normalised values, same order as the baseline).
    pub fn observe(&mut self, values: &[Option<f32>]) {
        for (i, v) in values.iter().enumerate().take(self.baseline.len()) {
            let Some(v) = *v else { continue };
            let base = *self.baseline[i].get_or_insert(v);
            self.current[i] = Some(v);
            let d = (v - base).abs();
            if d > self.max_dev[i] {
                self.max_dev[i] = d;
            }
        }
    }

    fn distance(&self, i: usize) -> f32 {
        match (self.current[i], self.baseline[i]) {
            (Some(c), Some(b)) => (c - b).abs(),
            _ => 0.0,
        }
    }

    fn winner(&self) -> Option<usize> {
        (0..self.baseline.len())
            .filter(|i| !self.excluded.contains(i))
            .filter(|&i| self.max_dev[i] >= MIN_TRAVEL)
            .max_by(|&a, &b| self.max_dev[a].total_cmp(&self.max_dev[b]))
    }

    /// Where the step stands.
    pub fn status(&self) -> StepStatus {
        match self.winner() {
            Some(axis) => {
                let level = self.distance(axis);
                if level <= RETURN_TOLERANCE {
                    StepStatus::Done {
                        axis,
                        invert: self.baseline[axis].is_some_and(|b| b > 0.5),
                    }
                } else {
                    StepStatus::Pressed { axis, level }
                }
            }
            None => StepStatus::Waiting {
                level: (0..self.baseline.len())
                    .filter(|i| !self.excluded.contains(i))
                    .map(|i| self.distance(i))
                    .fold(0.0, f32::max),
            },
        }
    }
}

/// One learned pedal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LearnedAxis {
    /// Which pedal.
    pub id: AxisId,
    /// Index in the candidate list.
    pub axis: usize,
    /// Whether the axis must be inverted.
    pub invert: bool,
}

/// Id of the definition the pedal setup writes for a device.
pub fn learned_id(info: &HidDeviceInfo) -> String {
    format!(
        "{LEARNED_ID_PREFIX}{:04x}-{:04x}",
        info.vendor_id, info.product_id
    )
}

/// Whether a definition id was created by the pedal setup.
pub fn is_learned_id(id: &str) -> bool {
    id.starts_with(LEARNED_ID_PREFIX)
}

fn quote(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

/// Builds the TOML of an unverified definition for `info` from the learned
/// pedals, and checks that it parses. Returns `(id, toml)`.
pub fn build_definition(
    info: &HidDeviceInfo,
    vendor: &str,
    name: &str,
    candidates: &[Field],
    learned: &[LearnedAxis],
) -> Result<(String, String), DefinitionError> {
    let id = learned_id(info);
    let mut t = String::new();
    t.push_str("# Created by OpenPedal's pedal setup (axes learned by pressing each pedal).\n");
    t.push_str("# Not verified by the OpenPedal project: see docs/device-support.md to\n");
    t.push_str("# contribute it as a supported device. Run the setup again to replace it.\n\n");
    t.push_str("schema_version = 1\n\n[device]\n");
    let _ = writeln!(t, "id = {}", quote(&id));
    let _ = writeln!(t, "name = {}", quote(name.trim()));
    let _ = writeln!(t, "vendor = {}", quote(vendor.trim()));
    t.push_str("driver = \"generic-hid\"\nplaceholder = true\n\n[[device.match]]\n");
    t.push_str("via = \"pedal-setup\"\n");
    let _ = writeln!(t, "vid = 0x{:04X}", info.vendor_id);
    let _ = writeln!(t, "pid = 0x{:04X}", info.product_id);
    let _ = writeln!(t, "usage_page = 0x{:02X}", info.usage_page);
    let _ = writeln!(t, "usage = 0x{:02X}", info.usage);
    for l in learned {
        let Some(f) = candidates.get(l.axis) else {
            return Err(DefinitionError::Invalid {
                id,
                reason: format!("axis index {} out of range", l.axis),
            });
        };
        let _ = writeln!(t, "\n[[axes]]\nid = \"{}\"", l.id);
        let unique = candidates
            .iter()
            .filter(|c| c.usage_page == f.usage_page && c.usage == f.usage)
            .count()
            == 1;
        if f.usage_page != 0x01 {
            let _ = writeln!(t, "hid_usage_page = 0x{:02X}", f.usage_page);
        }
        if unique {
            let _ = writeln!(
                t,
                "hid_usage = 0x{:02X}    # {}",
                f.usage,
                axis_label(f.usage_page, f.usage)
            );
        } else {
            // Several fields share this usage: locate this one explicitly.
            let _ = writeln!(t, "report_id = {}", f.report_id);
            let _ = writeln!(t, "offset_bits = {}", f.bit_offset);
            let _ = writeln!(t, "bits = {}", f.bit_size);
            let _ = writeln!(t, "signed = {}", f.is_signed());
            let _ = writeln!(t, "logical_min = {}", f.logical_min);
            let _ = writeln!(t, "logical_max = {}", f.logical_max);
        }
    }
    t.push_str("\n[capabilities]\non_device_calibration = \"unknown\"\n");
    for l in learned {
        let _ = writeln!(
            t,
            "\n[defaults.{}]\ninvert = {}\ndeadzone = {{ lower = 0.02, upper = 0.02 }}",
            l.id, l.invert
        );
    }
    DeviceDefinition::from_toml(&t)?;
    Ok((id, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptor::{ReportKind, build_simple_axes_descriptor, parse};

    fn field(page: u16, usage: u16, bits: usize, lo: i32, hi: i32) -> Field {
        Field {
            kind: ReportKind::Input,
            report_id: 0,
            usage_page: page,
            usage,
            bit_offset: 0,
            bit_size: bits,
            logical_min: lo,
            logical_max: hi,
        }
    }

    fn pedals_info() -> HidDeviceInfo {
        HidDeviceInfo {
            vendor_id: 0x0EB7,
            product_id: 0x6205,
            usage_page: 0x01,
            usage: 0x04,
            ..Default::default()
        }
    }

    #[test]
    fn candidates_keep_only_wide_pedal_axes() {
        let layout = ReportLayout {
            fields: vec![
                field(0x01, 0x32, 16, 0, 65535),
                field(0x09, 0x01, 1, 0, 1),     // button
                field(0x01, 0x39, 4, 0, 7),     // hat switch
                field(0x01, 0x30, 4, 0, 15),    // too narrow
                field(0x02, 0xC5, 10, 0, 1023), // simulation brake
                field(0xFF00, 0x01, 8, 0, 255), // vendor
                Field {
                    kind: ReportKind::Feature,
                    ..field(0x01, 0x31, 16, 0, 65535)
                },
            ],
            uses_report_ids: false,
        };
        let c = candidate_axes(&layout);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].usage_page, c[0].usage), (0x01, 0x32));
        assert_eq!((c[1].usage_page, c[1].usage), (0x02, 0xC5));
    }

    #[test]
    fn labels() {
        assert_eq!(axis_label(0x01, 0x35), "Rz");
        assert_eq!(axis_label(0x01, 0x36), "Slider");
        assert_eq!(axis_label(0x02, 0xC5), "Brake");
        assert_eq!(axis_label(0x01, 0x99), "01:99");
    }

    #[test]
    fn normalize_maps_the_logical_range() {
        let f = field(0x01, 0x30, 10, 0, 1023);
        assert_eq!(normalize(&f, 0), 0.0);
        assert_eq!(normalize(&f, 1023), 1.0);
        assert!((normalize(&f, 512) - 0.5).abs() < 0.01);
        assert_eq!(normalize(&f, 5000), 1.0);
        let signed = field(0x01, 0x30, 16, -32768, 32767);
        assert!((normalize(&signed, 0) - 0.5).abs() < 0.01);
        assert_eq!(normalize(&field(0x01, 0x30, 8, 5, 5), 5), 0.0);
    }

    fn s(v: &[f32]) -> Vec<Option<f32>> {
        v.iter().copied().map(Some).collect()
    }

    #[test]
    fn learner_detects_press_and_release() {
        let mut l = PedalLearner::new(s(&[0.0, 0.0, 1.0]), &[]);
        assert!(matches!(l.status(), StepStatus::Waiting { level } if level == 0.0));
        l.observe(&s(&[0.02, 0.3, 1.0]));
        assert!(matches!(l.status(), StepStatus::Waiting { level } if (level - 0.3).abs() < 1e-6));
        l.observe(&s(&[0.03, 0.95, 1.0]));
        assert!(matches!(l.status(), StepStatus::Pressed { axis: 1, .. }));
        l.observe(&s(&[0.0, 0.05, 1.0]));
        assert_eq!(
            l.status(),
            StepStatus::Done {
                axis: 1,
                invert: false
            }
        );
    }

    #[test]
    fn learner_marks_axes_that_rest_high_as_inverted() {
        let mut l = PedalLearner::new(s(&[0.0, 1.0]), &[]);
        l.observe(&s(&[0.0, 0.1]));
        l.observe(&s(&[0.0, 0.97]));
        assert_eq!(
            l.status(),
            StepStatus::Done {
                axis: 1,
                invert: true
            }
        );
    }

    #[test]
    fn learner_takes_the_first_reading_as_rest_when_unknown() {
        // Devices that report only on change: nothing is known at the start.
        let mut l = PedalLearner::new(vec![None, None], &[]);
        assert!(matches!(l.status(), StepStatus::Waiting { level } if level == 0.0));
        l.observe(&[Some(0.98), None]);
        l.observe(&[Some(0.2), Some(0.0)]);
        assert!(matches!(l.status(), StepStatus::Pressed { axis: 0, .. }));
        l.observe(&[Some(0.95), Some(0.0)]);
        assert_eq!(
            l.status(),
            StepStatus::Done {
                axis: 0,
                invert: true
            }
        );
    }

    #[test]
    fn learner_skips_axes_already_assigned_and_prefers_the_biggest_move() {
        let mut l = PedalLearner::new(s(&[0.0, 0.0, 0.0]), &[0]);
        l.observe(&s(&[1.0, 0.6, 0.9]));
        assert!(matches!(l.status(), StepStatus::Pressed { axis: 2, .. }));
        l.observe(&s(&[0.0, 0.0, 0.0]));
        assert_eq!(
            l.status(),
            StepStatus::Done {
                axis: 2,
                invert: false
            }
        );
    }

    #[test]
    fn small_movements_never_count() {
        let mut l = PedalLearner::new(s(&[0.5, 0.5]), &[]);
        for _ in 0..10 {
            l.observe(&s(&[0.6, 0.4]));
            l.observe(&s(&[0.45, 0.55]));
        }
        assert!(matches!(l.status(), StepStatus::Waiting { .. }));
    }

    #[test]
    fn built_definition_parses_and_drives_the_generic_driver() {
        let desc = build_simple_axes_descriptor(&[0x32, 0x35, 0x36]);
        let cands = candidate_axes(&parse(&desc).unwrap());
        let learned = [
            LearnedAxis {
                id: AxisId::Throttle,
                axis: 1,
                invert: true,
            },
            LearnedAxis {
                id: AxisId::Brake,
                axis: 0,
                invert: true,
            },
        ];
        let (id, text) = build_definition(
            &pedals_info(),
            "Fanatec",
            "Fanatec \"CSL\" Pedals",
            &cands,
            &learned,
        )
        .unwrap();
        assert_eq!(id, "custom-0eb7-6205");
        let def = DeviceDefinition::from_toml(&text).unwrap();
        assert!(def.placeholder);
        assert_eq!(def.name, "Fanatec \"CSL\" Pedals");
        assert!(def.matches(&pedals_info()));
        assert_eq!(def.axes.len(), 2);
        assert_eq!(def.axes[0].hid_usage, Some(0x35));
        assert!(def.default_config(AxisId::Throttle).invert);
        assert!(crate::registry::DeviceRegistry::create_driver(&def, Some(&desc)).is_ok());
    }

    #[test]
    fn duplicated_usages_use_an_explicit_layout() {
        let mut a = field(0x01, 0x36, 16, 0, 65535);
        let mut b = a;
        a.bit_offset = 0;
        b.bit_offset = 16;
        let learned = [LearnedAxis {
            id: AxisId::Clutch,
            axis: 1,
            invert: false,
        }];
        let (_, text) = build_definition(&pedals_info(), "V", "N", &[a, b], &learned).unwrap();
        let def = DeviceDefinition::from_toml(&text).unwrap();
        assert_eq!(def.axes[0].offset_bits, Some(16));
        assert_eq!(def.axes[0].bits, Some(16));
        assert_eq!(def.axes[0].hid_usage, None);
    }

    #[test]
    fn simulation_page_axes_keep_their_page() {
        let f = field(0x02, 0xC5, 10, 0, 1023);
        let learned = [LearnedAxis {
            id: AxisId::Brake,
            axis: 0,
            invert: false,
        }];
        let (_, text) = build_definition(&pedals_info(), "V", "N", &[f], &learned).unwrap();
        let def = DeviceDefinition::from_toml(&text).unwrap();
        assert_eq!(def.axes[0].hid_usage_page, 0x02);
        assert_eq!(def.axes[0].hid_usage, Some(0xC5));
    }

    #[test]
    fn bad_input_is_rejected() {
        let f = field(0x01, 0x30, 16, 0, 65535);
        let out_of_range = [LearnedAxis {
            id: AxisId::Brake,
            axis: 3,
            invert: false,
        }];
        assert!(build_definition(&pedals_info(), "V", "N", &[f], &out_of_range).is_err());
        assert!(
            build_definition(&pedals_info(), "V", "N", &[f], &[]).is_err(),
            "no axes"
        );
        assert!(
            build_definition(
                &pedals_info(),
                "V",
                " ",
                &[f],
                &[LearnedAxis {
                    id: AxisId::Brake,
                    axis: 0,
                    invert: false
                }]
            )
            .is_err(),
            "empty name"
        );
    }

    #[test]
    fn learned_ids() {
        assert_eq!(learned_id(&pedals_info()), "custom-0eb7-6205");
        assert!(is_learned_id("custom-0eb7-6205"));
        assert!(!is_learned_id("thrustmaster-t3pm"));
    }
}
