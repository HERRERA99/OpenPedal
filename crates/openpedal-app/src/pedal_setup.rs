//! Pedal setup controller: learns which axis is which pedal on a device
//! without a definition, then builds an unverified definition for it
//! (docs/device-support.md, "Pedal setup").
//!
//! Steps: 0 introduction, 1 throttle, 2 brake, 3 clutch, 4 summary. The UI
//! shows [`SetupView`]; `app.rs` calls [`PedalSetup::tick`] every frame.

use openpedal_core::AxisId;
use openpedal_devices::DefinitionError;
use openpedal_devices::HidDeviceInfo;
use openpedal_devices::catalog::PedalCatalog;
use openpedal_devices::learn::{
    LearnedAxis, PedalLearner, StepStatus, axis_label, build_definition,
};
use openpedal_engine::{AxisProbe, ProbeError};
use openpedal_hid::HidBackend;

/// The pedals asked for, in step order (steps 1..=3).
pub const STEP_AXES: [AxisId; 3] = [AxisId::Throttle, AxisId::Brake, AxisId::Clutch];
/// Index of the summary step.
pub const SUMMARY: usize = 4;

/// One line of the summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryRow {
    /// Pedal.
    pub id: AxisId,
    /// Axis name ("Rz", "Slider"…).
    pub axis: String,
    /// Whether it will be inverted.
    pub inverted: bool,
}

/// What the dialog shows.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupView {
    /// Current step (0..=4).
    pub step: usize,
    /// Live movement of the current step's pedal (0..1).
    pub level: f32,
    /// Axis detected in this step, if any.
    pub detected: Option<String>,
    /// Whether "Next" (or "Save" on the summary) is enabled.
    pub can_next: bool,
    /// Whether "Skip" is offered.
    pub can_skip: bool,
    /// Learned pedals so far.
    pub summary: Vec<SummaryRow>,
    /// Reading failed (unplugged, for example).
    pub error: Option<String>,
}

/// An open pedal setup.
pub struct PedalSetup {
    /// The device being set up.
    pub info: HidDeviceInfo,
    /// Name shown and saved.
    pub name: String,
    /// Vendor saved in the definition.
    pub vendor: String,
    /// Whether the catalogue knows this device.
    pub known: bool,
    probe: AxisProbe,
    step: usize,
    learner: Option<PedalLearner>,
    learned: [Option<LearnedAxis>; 3],
}

impl std::fmt::Debug for PedalSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PedalSetup")
            .field("path", &self.info.path)
            .field("step", &self.step)
            .finish_non_exhaustive()
    }
}

impl PedalSetup {
    /// Opens the device and starts at the introduction.
    pub fn start(
        hid: &dyn HidBackend,
        info: &HidDeviceInfo,
        catalog: &PedalCatalog,
    ) -> Result<Self, ProbeError> {
        let probe = AxisProbe::start(hid, info)?;
        let (vendor, name, known) = match catalog.find(info) {
            Some(k) => (k.vendor.clone(), k.name.clone(), true),
            None => (
                info.manufacturer
                    .clone()
                    .filter(|m| !m.trim().is_empty())
                    .unwrap_or_else(|| "Unknown".to_owned()),
                info.display_name(),
                false,
            ),
        };
        Ok(Self {
            info: info.clone(),
            name,
            vendor,
            known,
            probe,
            step: 0,
            learner: None,
            learned: [None; 3],
        })
    }

    /// Current step.
    #[cfg(test)]
    pub fn step(&self) -> usize {
        self.step
    }

    fn assigned_except(&self, slot: usize) -> Vec<usize> {
        self.learned
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != slot)
            .filter_map(|(_, l)| l.map(|l| l.axis))
            .collect()
    }

    fn begin_step(&mut self, step: usize) {
        self.step = step;
        self.learner = (1..=3).contains(&step).then(|| {
            let slot = step - 1;
            self.learned[slot] = None;
            PedalLearner::new(self.probe.normalized(), &self.assigned_except(slot))
        });
    }

    /// Reads the latest values and returns what to show.
    pub fn tick(&mut self) -> SetupView {
        let values = self.probe.normalized();
        let mut level = 0.0;
        let mut detected = None;
        if let Some(l) = self.learner.as_mut() {
            l.observe(&values);
            let slot = self.step - 1;
            match l.status() {
                StepStatus::Waiting { level: v } => level = v,
                StepStatus::Pressed { axis, level: v } => {
                    level = v;
                    detected = Some(axis);
                }
                StepStatus::Done { axis, invert } => {
                    level = 0.0;
                    detected = Some(axis);
                    self.learned[slot] = Some(LearnedAxis {
                        id: STEP_AXES[slot],
                        axis,
                        invert,
                    });
                }
            }
        }
        let axes = self.probe.axes();
        let label = |i: usize| axis_label(axes[i].usage_page, axes[i].usage);
        let done_here = (1..=3)
            .contains(&self.step)
            .then(|| self.learned[self.step - 1])
            .flatten();
        SetupView {
            step: self.step,
            level,
            detected: detected.map(label),
            can_next: match self.step {
                0 => true,
                SUMMARY => self.learned.iter().any(Option::is_some),
                _ => done_here.is_some(),
            },
            can_skip: (1..=3).contains(&self.step),
            summary: self
                .learned
                .iter()
                .flatten()
                .map(|l| SummaryRow {
                    id: l.id,
                    axis: label(l.axis),
                    inverted: l.invert,
                })
                .collect(),
            error: self.probe.snapshot().error,
        }
    }

    /// Goes to the next step (keeps what this step learned).
    pub fn next(&mut self) {
        if self.step < SUMMARY {
            self.begin_step(self.step + 1);
        }
    }

    /// This pedal is missing: forget it and go on.
    pub fn skip(&mut self) {
        if (1..=3).contains(&self.step) {
            self.learned[self.step - 1] = None;
            let next = self.step + 1;
            self.begin_step(next);
        }
    }

    /// Goes back one step and asks for that pedal again.
    pub fn back(&mut self) {
        if self.step > 0 {
            let prev = self.step - 1;
            self.begin_step(prev);
        }
    }

    /// Forgets this step's answer and listens again.
    pub fn redo(&mut self) {
        let step = self.step;
        self.begin_step(step);
    }

    /// Learned pedals, in step order.
    pub fn learned(&self) -> Vec<LearnedAxis> {
        self.learned.iter().flatten().copied().collect()
    }

    /// The definition to save: `(id, toml)`.
    pub fn build(&self) -> Result<(String, String), DefinitionError> {
        build_definition(
            &self.info,
            &self.vendor,
            &self.name,
            self.probe.axes(),
            &self.learned(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use openpedal_devices::DeviceDefinition;
    use openpedal_devices::descriptor::build_simple_axes_descriptor;
    use openpedal_hid::{MockHidBackend, ReadStep};

    use super::*;

    const PATH: &str = "pedals";

    fn info(vid: u16, pid: u16) -> HidDeviceInfo {
        HidDeviceInfo {
            path: PATH.into(),
            vendor_id: vid,
            product_id: pid,
            usage_page: 1,
            usage: 4,
            manufacturer: Some("Maker".into()),
            product: Some("DIY Pedals".into()),
            ..Default::default()
        }
    }

    /// One report of three 16-bit axes (Z, Rz, Slider).
    fn report(z: u16, rz: u16, slider: u16) -> ReadStep {
        let mut r = Vec::new();
        for v in [z, rz, slider] {
            r.extend_from_slice(&v.to_le_bytes());
        }
        ReadStep::Report(r)
    }

    fn setup(vid: u16, pid: u16) -> (MockHidBackend, PedalSetup) {
        let m = MockHidBackend::new();
        let i = info(vid, pid);
        m.add_device(i.clone(), build_simple_axes_descriptor(&[0x32, 0x35, 0x36]));
        let s = PedalSetup::start(&m, &i, &PedalCatalog::builtin()).unwrap();
        (m, s)
    }

    /// Feeds reports one at a time, ticking after each has been read (the
    /// UI samples the latest value, like a real pedal moving at human
    /// speed), then ticks until `cond` holds for the view.
    fn feed(
        m: &MockHidBackend,
        s: &mut PedalSetup,
        steps: Vec<ReadStep>,
        cond: impl Fn(&SetupView) -> bool,
    ) -> SetupView {
        let t = Instant::now();
        for step in steps {
            let before = s.probe.snapshot().reports;
            m.push_reads(PATH, [step]);
            while s.probe.snapshot().reports == before && s.probe.snapshot().error.is_none() {
                assert!(t.elapsed() < Duration::from_secs(5), "report not read");
                std::thread::sleep(Duration::from_millis(1));
            }
            s.tick();
        }
        loop {
            let v = s.tick();
            if cond(&v) {
                return v;
            }
            assert!(t.elapsed() < Duration::from_secs(5), "timed out: {v:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn names_come_from_the_catalogue_or_the_device() {
        let (_, known) = setup(0x0EB7, 0x6205);
        assert!(known.known);
        assert_eq!(known.name, "Fanatec CSL Pedals");
        assert_eq!(known.vendor, "Fanatec");
        let (_, unknown) = setup(0x2341, 0x8036);
        assert!(!unknown.known);
        assert_eq!(unknown.name, "DIY Pedals");
        assert_eq!(unknown.vendor, "Maker");
    }

    #[test]
    fn full_setup_learns_three_pedals() {
        let (m, mut s) = setup(0x2341, 0x8036);
        let v = s.tick();
        assert_eq!((v.step, v.can_next, v.can_skip), (0, true, false));
        // Rest: throttle (Rz) and brake (Z) read high, the clutch low.
        feed(&m, &mut s, vec![report(65535, 65535, 0)], |_| true);
        s.next();
        let v = feed(&m, &mut s, vec![report(65535, 65535, 0)], |v| v.step == 1);
        assert!(!v.can_next && v.can_skip && v.detected.is_none());
        // Throttle = Rz, pressed then released.
        let v = feed(&m, &mut s, vec![report(65535, 1000, 0)], |v| {
            v.detected.is_some()
        });
        assert_eq!(v.detected.as_deref(), Some("Rz"));
        assert!(!v.can_next, "not released yet");
        let v = feed(&m, &mut s, vec![report(65535, 65000, 0)], |v| v.can_next);
        assert_eq!(
            v.summary,
            vec![SummaryRow {
                id: AxisId::Throttle,
                axis: "Rz".into(),
                inverted: true
            }]
        );
        s.next();
        // Brake = Z.
        feed(
            &m,
            &mut s,
            vec![report(2000, 65535, 0), report(65535, 65535, 0)],
            |v| v.can_next,
        );
        s.next();
        // Clutch = Slider, resting low: not inverted.
        let v = feed(
            &m,
            &mut s,
            vec![report(65535, 65535, 60000), report(65535, 65535, 0)],
            |v| v.can_next,
        );
        assert_eq!(v.detected.as_deref(), Some("Slider"));
        s.next();
        let v = s.tick();
        assert_eq!(v.step, SUMMARY);
        assert!(v.can_next);
        assert_eq!(v.summary.len(), 3);
        assert_eq!(
            v.summary[2],
            SummaryRow {
                id: AxisId::Clutch,
                axis: "Slider".into(),
                inverted: false
            }
        );
        let (id, text) = s.build().unwrap();
        assert_eq!(id, "custom-2341-8036");
        let def = DeviceDefinition::from_toml(&text).unwrap();
        assert_eq!(def.name, "DIY Pedals");
        assert_eq!(def.axes.len(), 3);
        assert!(def.default_config(AxisId::Brake).invert);
        assert!(!def.default_config(AxisId::Clutch).invert);
    }

    #[test]
    fn skip_back_and_redo() {
        let (m, mut s) = setup(0x2341, 0x8036);
        s.next();
        // Throttle learned on Z.
        feed(
            &m,
            &mut s,
            vec![report(0, 0, 0), report(60000, 0, 0), report(0, 0, 0)],
            |v| v.can_next,
        );
        s.next();
        // The brake step ignores the axis already used by the throttle.
        let v = feed(
            &m,
            &mut s,
            vec![report(60000, 0, 0), report(0, 0, 0)],
            |_| true,
        );
        assert!(v.detected.is_none());
        s.skip(); // no brake
        assert_eq!(s.step(), 3);
        s.skip(); // no clutch
        let v = s.tick();
        assert_eq!(v.step, SUMMARY);
        assert_eq!(v.summary.len(), 1);
        // Back to the clutch, then back to the brake and learn it on Rz.
        s.back();
        s.back();
        assert_eq!(s.step(), 2);
        feed(
            &m,
            &mut s,
            vec![report(0, 50000, 0), report(0, 0, 0)],
            |v| v.can_next,
        );
        s.redo();
        let v = s.tick();
        assert!(!v.can_next, "redo forgets the answer");
        assert_eq!(s.learned().len(), 1);
    }

    #[test]
    fn nothing_learned_cannot_be_saved() {
        let (_, mut s) = setup(0x2341, 0x8036);
        s.next();
        s.skip();
        s.skip();
        s.skip();
        let v = s.tick();
        assert_eq!(v.step, SUMMARY);
        assert!(!v.can_next);
        assert!(s.build().is_err());
        s.next();
        assert_eq!(s.step(), SUMMARY, "no step after the summary");
    }

    #[test]
    fn unplugging_shows_an_error() {
        let (m, mut s) = setup(0x2341, 0x8036);
        let v = feed(
            &m,
            &mut s,
            vec![ReadStep::Error(openpedal_hid::HidError::Disconnected)],
            |v| v.error.is_some(),
        );
        assert!(v.error.unwrap().contains("disconnected"));
    }

    #[test]
    fn start_fails_for_devices_without_axes() {
        let m = MockHidBackend::new();
        assert!(PedalSetup::start(&m, &info(1, 2), &PedalCatalog::builtin()).is_err());
    }
}
