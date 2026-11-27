//! First-run setup wizard (docs/ui-ux.md, "First-run flow").
//!
//! The wizard walks a new user through the four things OpenPedal needs:
//! pedals detected → drivers installed → calibration → output mode. This
//! module holds the pure step logic, while `app.rs` shows it and runs the
//! actions (install, calibrate, choose the backend) with the existing code.

/// Wizard steps, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// What OpenPedal does and what the wizard will set up.
    Welcome,
    /// Waiting for a supported pedal set.
    Pedals,
    /// vJoy and HidHide, with one-click install.
    Drivers,
    /// Optional calibration with the existing calibration dialog.
    Calibrate,
    /// Virtual output or monitor only.
    Output,
}

impl Step {
    /// All steps in order.
    pub const ALL: [Step; 5] = [
        Step::Welcome,
        Step::Pedals,
        Step::Drivers,
        Step::Calibrate,
        Step::Output,
    ];

    /// Index shown by the UI (`0..=4`).
    pub fn index(self) -> i32 {
        Self::ALL
            .iter()
            .position(|s| *s == self)
            .map_or(0, |i| i as i32)
    }

    /// Step for a UI index (clamped).
    pub fn from_index(i: i32) -> Step {
        let i = usize::try_from(i).unwrap_or(0).min(Self::ALL.len() - 1);
        Self::ALL[i]
    }
}

/// What the wizard needs to know about the app's current state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    /// A supported pedal set is connected.
    pub device_found: bool,
    /// vJoy and HidHide are installed and usable.
    pub drivers_ready: bool,
    /// A driver installation is running.
    pub installing: bool,
    /// The calibration dialog is open.
    pub calibrating: bool,
}

/// Whether "Next" is enabled on `step`. The user can always leave with
/// "Skip setup", so these only block steps that cannot make sense yet.
pub fn can_advance(step: Step, f: Facts) -> bool {
    match step {
        Step::Welcome | Step::Output => true,
        Step::Pedals => f.device_found,
        Step::Drivers => !f.installing,
        Step::Calibrate => !f.calibrating,
    }
}

/// The step after `step`, or `None` when the wizard is finished.
pub fn next(step: Step, f: Facts) -> Option<Step> {
    if !can_advance(step, f) {
        return Some(step);
    }
    let i = usize::try_from(step.index()).unwrap_or(0) + 1;
    Step::ALL.get(i).copied()
}

/// The step before `step` (the first step stays put). Not while an
/// installation or calibration is running.
pub fn back(step: Step, f: Facts) -> Step {
    if f.installing || f.calibrating {
        return step;
    }
    Step::from_index(step.index() - 1)
}

/// Default choice on the output step: virtual output when it can work.
pub fn default_virtual(f: Facts) -> bool {
    f.drivers_ready
}

/// Whether to open the wizard at start-up.
pub fn show_on_start(first_run_done: bool, screenshot_mode: bool) -> bool {
    !first_run_done && !screenshot_mode
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            device_found: true,
            drivers_ready: true,
            ..Facts::default()
        }
    }

    #[test]
    fn index_round_trip_and_clamping() {
        for s in Step::ALL {
            assert_eq!(Step::from_index(s.index()), s);
        }
        assert_eq!(Step::from_index(-3), Step::Welcome);
        assert_eq!(Step::from_index(99), Step::Output);
    }

    #[test]
    fn walks_every_step_then_finishes() {
        let f = facts();
        let mut s = Step::Welcome;
        let mut seen = vec![s];
        while let Some(n) = next(s, f) {
            s = n;
            seen.push(s);
        }
        assert_eq!(seen, Step::ALL);
    }

    #[test]
    fn pedals_step_waits_for_a_device() {
        let f = Facts::default();
        assert!(!can_advance(Step::Pedals, f));
        assert_eq!(next(Step::Pedals, f), Some(Step::Pedals));
        let f = Facts {
            device_found: true,
            ..f
        };
        assert_eq!(next(Step::Pedals, f), Some(Step::Drivers));
    }

    #[test]
    fn drivers_are_optional_but_not_mid_install() {
        let f = Facts {
            device_found: true,
            ..Facts::default()
        };
        assert_eq!(
            next(Step::Drivers, f),
            Some(Step::Calibrate),
            "monitor only is fine"
        );
        let busy = Facts {
            installing: true,
            ..f
        };
        assert_eq!(next(Step::Drivers, busy), Some(Step::Drivers));
        assert_eq!(back(Step::Drivers, busy), Step::Drivers);
    }

    #[test]
    fn calibration_blocks_navigation_while_open() {
        let f = Facts {
            calibrating: true,
            ..facts()
        };
        assert_eq!(next(Step::Calibrate, f), Some(Step::Calibrate));
        assert_eq!(back(Step::Calibrate, f), Step::Calibrate);
    }

    #[test]
    fn back_and_defaults() {
        let f = facts();
        assert_eq!(back(Step::Welcome, f), Step::Welcome);
        assert_eq!(back(Step::Output, f), Step::Calibrate);
        assert!(default_virtual(f));
        assert!(!default_virtual(Facts::default()));
        assert!(show_on_start(false, false));
        assert!(!show_on_start(true, false));
        assert!(!show_on_start(false, true));
    }
}
