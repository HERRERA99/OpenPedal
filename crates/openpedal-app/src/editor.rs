//! Editing state of one device's profile (pure, UI-independent).
//!
//! Keeps three things apart (review R26):
//! * the **stored overrides** (`Profile`) as last loaded or saved,
//! * the **base** configuration of each axis (definition default plus
//!   inherited device calibration),
//! * the **edited** configuration shown in the editor.
//!
//! Saving turns the edits back into overrides with
//! [`AxisOverride::from_edit`], so untouched fields keep inheriting.

use std::collections::BTreeMap;

use openpedal_core::{AxisConfig, AxisId, AxisOverride, Calibration, ConfigError};
use openpedal_devices::DeviceDefinition;
use openpedal_storage::{DeviceCalibrations, Profile, StorageError, resolve};

use crate::undo::UndoStack;

/// Maximum undo steps per device.
const UNDO_DEPTH: usize = 100;

/// Editor state for one device.
#[derive(Debug, Clone)]
pub struct DeviceEditor {
    def: DeviceDefinition,
    device_calibs: DeviceCalibrations,
    slug: Option<String>,
    profile: Profile,
    read_only: bool,
    current: BTreeMap<AxisId, AxisConfig>,
    saved: BTreeMap<AxisId, AxisConfig>,
    undo: UndoStack<BTreeMap<AxisId, AxisConfig>>,
}

impl DeviceEditor {
    /// Creates an editor for `profile` (or a new unsaved profile when
    /// `slug` is `None`).
    pub fn new(
        def: DeviceDefinition,
        device_calibs: DeviceCalibrations,
        slug: Option<String>,
        profile: Profile,
        read_only: bool,
    ) -> Result<Self, StorageError> {
        let current = resolve(&def, Some(&profile), &device_calibs)?;
        Ok(Self {
            def,
            device_calibs,
            slug,
            profile,
            read_only,
            saved: current.clone(),
            current,
            undo: UndoStack::new(UNDO_DEPTH),
        })
    }

    /// The device definition.
    pub fn definition(&self) -> &DeviceDefinition {
        &self.def
    }
    /// Slug of the loaded profile, if saved.
    pub fn slug(&self) -> Option<&str> {
        self.slug.as_deref()
    }
    /// Stored profile (overrides).
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    /// Whether the profile was written by a newer version.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }
    /// Axes in definition order.
    pub fn axes(&self) -> Vec<AxisId> {
        self.def.axes.iter().map(|a| a.id).collect()
    }
    /// Edited configuration of every axis.
    pub fn configs(&self) -> &BTreeMap<AxisId, AxisConfig> {
        &self.current
    }
    /// Edited configuration of one axis.
    pub fn config(&self, axis: AxisId) -> Option<&AxisConfig> {
        self.current.get(&axis)
    }
    /// Device-default calibrations.
    pub fn device_calibrations(&self) -> &DeviceCalibrations {
        &self.device_calibs
    }

    /// What `axis` resolves to without this profile's override.
    pub fn base(&self, axis: AxisId) -> AxisConfig {
        let mut b = self.def.default_config(axis);
        if b.calibration.is_none() {
            b.calibration = self.device_calibs.axes.get(&axis).copied();
        }
        b
    }

    /// Applies an edit to one axis. The result is validated first; invalid
    /// edits are rejected and leave the state untouched.
    ///
    /// Returns `Ok(true)` if something changed.
    pub fn edit(
        &mut self,
        axis: AxisId,
        f: impl FnOnce(&mut AxisConfig),
    ) -> Result<bool, ConfigError> {
        let Some(old) = self.current.get(&axis).cloned() else {
            return Ok(false);
        };
        let mut new = old.clone();
        f(&mut new);
        new.validate()?;
        if new == old {
            return Ok(false);
        }
        self.undo.record(self.current.clone());
        self.current.insert(axis, new);
        Ok(true)
    }

    /// Undo the last edit.
    pub fn undo(&mut self) -> bool {
        match self.undo.undo(self.current.clone()) {
            Some(prev) => {
                self.current = prev;
                true
            }
            None => false,
        }
    }
    /// Redo.
    pub fn redo(&mut self) -> bool {
        match self.undo.redo(self.current.clone()) {
            Some(next) => {
                self.current = next;
                true
            }
            None => false,
        }
    }
    /// Whether undo/redo are available.
    pub fn can_undo(&self) -> bool {
        self.undo.can_undo()
    }
    /// Whether redo is available.
    pub fn can_redo(&self) -> bool {
        self.undo.can_redo()
    }

    /// Whether there are unsaved edits.
    pub fn is_dirty(&self) -> bool {
        self.current != self.saved
    }

    /// Discards edits since the last load or save.
    pub fn revert(&mut self) {
        if self.is_dirty() {
            self.undo.record(self.current.clone());
            self.current = self.saved.clone();
        }
    }

    /// Builds the profile to save: edits become overrides, untouched
    /// fields keep inheriting.
    pub fn build_profile(&self) -> Profile {
        let mut p = self.profile.clone();
        for axis in self.axes() {
            let Some(edited) = self.current.get(&axis) else {
                continue;
            };
            let previous = self.profile.axes.get(&axis).cloned().unwrap_or_default();
            let o = AxisOverride::from_edit(&self.base(axis), edited, &previous);
            if o.is_empty() {
                p.axes.remove(&axis);
            } else {
                p.axes.insert(axis, o);
            }
        }
        p
    }

    /// Records a successful save.
    pub fn mark_saved(&mut self, slug: String, profile: Profile) {
        self.slug = Some(slug);
        self.profile = profile;
        self.read_only = false;
        self.saved = self.current.clone();
    }

    /// Replaces the device-default calibration of `axis`. Wherever the axis
    /// inherits its calibration (no profile override) the new default is
    /// used immediately, including in the undo/redo history, so undoing an
    /// unrelated edit cannot resurrect the old default as an override
    /// (review R41).
    pub fn set_device_calibration(&mut self, axis: AxisId, cal: Calibration) {
        let old_base = self.base(axis).calibration;
        let pinned = self
            .profile
            .axes
            .get(&axis)
            .and_then(|o| o.calibration)
            .is_some();
        self.device_calibs.axes.insert(axis, cal);
        if pinned {
            return;
        }
        let rebase = |m: &mut BTreeMap<AxisId, AxisConfig>| {
            if let Some(c) = m.get_mut(&axis)
                && c.calibration == old_base
            {
                c.calibration = Some(cal);
            }
        };
        rebase(&mut self.current);
        rebase(&mut self.saved);
        self.undo.for_each_snapshot(rebase);
    }

    /// Sets a profile-only calibration for `axis` that stays an explicit
    /// override when saved, even if it equals the device default (the user
    /// chose "only this profile", review R39). Returns whether the axis exists.
    pub fn pin_calibration(&mut self, axis: AxisId, cal: Calibration) -> bool {
        let Some(cfg) = self.current.get(&axis) else {
            return false;
        };
        let mut new = cfg.clone();
        new.calibration = Some(cal);
        if new != *cfg {
            self.undo.record(self.current.clone());
            self.current.insert(axis, new);
        }
        self.profile.axes.entry(axis).or_default().calibration = Some(cal);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpedal_core::{Deadzone, ResponseCurve};

    fn def() -> DeviceDefinition {
        DeviceDefinition::from_toml(
            r#"
schema_version = 1
[device]
id = "acme"
name = "ACME"
vendor = "ACME"
[[device.match]]
vid = 1
pid = 2
[[axes]]
id = "throttle"
hid_usage = 0x30
[[axes]]
id = "brake"
hid_usage = 0x31
[defaults.brake]
deadzone = { lower = 0.03, upper = 0.03 }
"#,
        )
        .unwrap()
    }

    fn editor() -> DeviceEditor {
        let mut calibs = DeviceCalibrations::default();
        calibs
            .axes
            .insert(AxisId::Brake, Calibration { min: 10, max: 900 });
        DeviceEditor::new(def(), calibs, None, Profile::new("p", "acme"), false).unwrap()
    }

    #[test]
    fn starts_from_resolved_defaults() {
        let e = editor();
        assert_eq!(e.axes(), vec![AxisId::Throttle, AxisId::Brake]);
        let b = e.config(AxisId::Brake).unwrap();
        assert_eq!(b.deadzone.lower, 0.03);
        assert_eq!(b.calibration, Some(Calibration { min: 10, max: 900 }));
        assert!(!e.is_dirty());
        assert!(e.config(AxisId::Clutch).is_none());
    }

    #[test]
    fn edits_are_validated() {
        let mut e = editor();
        assert!(
            e.edit(AxisId::Brake, |c| c.deadzone = Deadzone {
                lower: 0.6,
                upper: 0.6
            })
            .is_err()
        );
        assert!(!e.is_dirty());
        assert_eq!(e.edit(AxisId::Brake, |c| c.invert = true), Ok(true));
        assert_eq!(
            e.edit(AxisId::Brake, |c| c.invert = true),
            Ok(false),
            "no-op"
        );
        assert_eq!(
            e.edit(AxisId::Clutch, |c| c.invert = true),
            Ok(false),
            "unknown axis"
        );
        assert!(e.is_dirty());
    }

    #[test]
    fn undo_redo_revert() {
        let mut e = editor();
        e.edit(AxisId::Throttle, |c| c.invert = true).unwrap();
        e.edit(AxisId::Throttle, |c| {
            c.curve = ResponseCurve::Gamma { gamma: 2.0 }
        })
        .unwrap();
        assert!(e.undo());
        assert_eq!(
            e.config(AxisId::Throttle).unwrap().curve,
            ResponseCurve::Linear
        );
        assert!(e.redo());
        assert!(matches!(
            e.config(AxisId::Throttle).unwrap().curve,
            ResponseCurve::Gamma { .. }
        ));
        e.revert();
        assert!(!e.is_dirty());
        assert!(e.can_undo(), "revert is undoable");
        assert!(e.undo());
        assert!(e.is_dirty());
        assert!(!e.can_redo() || e.redo());
    }

    #[test]
    fn build_profile_keeps_inheritance() {
        let mut e = editor();
        e.edit(AxisId::Brake, |c| {
            c.curve = ResponseCurve::Gamma { gamma: 1.5 }
        })
        .unwrap();
        let p = e.build_profile();
        let o = &p.axes[&AxisId::Brake];
        assert_eq!(o.curve, Some(ResponseCurve::Gamma { gamma: 1.5 }));
        assert_eq!(o.calibration, None, "device calibration stays inherited");
        assert_eq!(o.deadzone, None, "definition default stays inherited");
        assert!(
            !p.axes.contains_key(&AxisId::Throttle),
            "untouched axis absent"
        );
        e.mark_saved("p".into(), p);
        assert!(!e.is_dirty());
        assert_eq!(e.slug(), Some("p"));
        // Editing back to the base removes the override again.
        e.edit(AxisId::Brake, |c| c.curve = ResponseCurve::Linear)
            .unwrap();
        let p2 = e.build_profile();
        assert_eq!(
            p2.axes[&AxisId::Brake].curve,
            Some(ResponseCurve::Linear),
            "explicit stays explicit"
        );
    }

    #[test]
    fn device_calibration_flows_into_inherited_axes() {
        let mut e = editor();
        e.set_device_calibration(AxisId::Brake, Calibration { min: 50, max: 800 });
        assert_eq!(
            e.config(AxisId::Brake).unwrap().calibration,
            Some(Calibration { min: 50, max: 800 })
        );
        assert!(!e.is_dirty(), "inherited change is not a profile edit");
        assert_eq!(e.device_calibrations().axes[&AxisId::Brake].min, 50);
        // An explicit profile calibration is not overwritten.
        e.edit(AxisId::Throttle, |c| {
            c.calibration = Some(Calibration { min: 1, max: 2 });
        })
        .unwrap();
        e.set_device_calibration(AxisId::Throttle, Calibration { min: 7, max: 9 });
        assert_eq!(
            e.config(AxisId::Throttle).unwrap().calibration,
            Some(Calibration { min: 1, max: 2 })
        );
        let p = e.build_profile();
        assert_eq!(
            p.axes[&AxisId::Throttle].calibration,
            Some(Calibration { min: 1, max: 2 })
        );
    }

    #[test]
    fn rejects_profile_for_other_device() {
        let r = DeviceEditor::new(
            def(),
            DeviceCalibrations::default(),
            None,
            Profile::new("x", "other"),
            false,
        );
        assert!(r.is_err());
    }

    #[test]
    fn accessors() {
        let e = editor();
        assert_eq!(e.definition().id, "acme");
        assert_eq!(e.profile().name, "p");
        assert!(!e.is_read_only());
        assert_eq!(e.configs().len(), 2);
        assert_eq!(e.base(AxisId::Brake).deadzone.lower, 0.03);
    }

    #[test]
    fn undo_after_device_calibration_change_keeps_inheritance() {
        // Review R41: edit while inheriting C1, change the device default to
        // C2, undo the edit: calibration must be C2 and still inherited.
        let c1 = Calibration { min: 100, max: 900 };
        let c2 = Calibration { min: 50, max: 1000 };
        let mut dc = DeviceCalibrations::default();
        dc.axes.insert(AxisId::Brake, c1);
        let mut ed = DeviceEditor::new(def(), dc, None, Profile::new("p", "acme"), false).unwrap();
        ed.edit(AxisId::Brake, |c| c.invert = true).unwrap();
        ed.set_device_calibration(AxisId::Brake, c2);
        assert!(ed.undo());
        assert_eq!(ed.config(AxisId::Brake).unwrap().calibration, Some(c2));
        let p = ed.build_profile();
        assert!(
            p.axes
                .get(&AxisId::Brake)
                .and_then(|o| o.calibration)
                .is_none(),
            "still inherited"
        );
        assert!(ed.redo());
        assert_eq!(ed.config(AxisId::Brake).unwrap().calibration, Some(c2));
    }

    #[test]
    fn pinned_calibration_is_saved_even_when_equal_to_default() {
        let c1 = Calibration { min: 100, max: 900 };
        let mut dc = DeviceCalibrations::default();
        dc.axes.insert(AxisId::Brake, c1);
        let mut ed = DeviceEditor::new(def(), dc, None, Profile::new("p", "acme"), false).unwrap();
        assert!(ed.pin_calibration(AxisId::Brake, c1));
        let p = ed.build_profile();
        assert_eq!(
            p.axes.get(&AxisId::Brake).and_then(|o| o.calibration),
            Some(c1)
        );
        // A later device default no longer applies to the pinned axis.
        ed.set_device_calibration(AxisId::Brake, Calibration { min: 0, max: 1023 });
        assert_eq!(ed.config(AxisId::Brake).unwrap().calibration, Some(c1));
        assert!(!ed.pin_calibration(AxisId::Clutch, c1) || ed.config(AxisId::Clutch).is_some());
    }
}
