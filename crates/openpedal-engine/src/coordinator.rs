//! Single owner of "virtual mode": hiding physical pedals with HidHide and
//! owning HidHide's **global** cloaking flag (reviews R05, R12, R13).
//!
//! Every step that changes system state is preceded by a durable ledger
//! write, so a crash at any point leaves enough information for
//! [`VirtualOutputCoordinator::reconcile`] to restore the system at the next
//! start.

use openpedal_output::{OutputBackend, OutputError, OutputLayout};
use openpedal_storage::{CloakingRecord, HiddenDevicesLedger, LedgerEntry, LedgerState};

/// HidHide operations (implemented over `HidHideCLI` by the app).
pub trait HidHideControl: Send {
    /// Puts OpenPedal on the allow-list.
    fn ensure_app_allowed(&self) -> Result<(), String>;
    /// Blacklisted device instance ids.
    fn hidden_devices(&self) -> Result<Vec<String>, String>;
    /// Adds a device to the blacklist.
    fn hide(&self, id: &str) -> Result<(), String>;
    /// Removes a device from the blacklist.
    fn unhide(&self, id: &str) -> Result<(), String>;
    /// Whether global cloaking is on.
    fn cloaking(&self) -> Result<bool, String>;
    /// Turns global cloaking on or off.
    fn set_cloaking(&self, on: bool) -> Result<(), String>;
}

/// Durable recovery state.
pub trait LedgerStore: Send {
    /// Entry for a device.
    fn get(&self, id: &str) -> Option<LedgerEntry>;
    /// All entries.
    fn entries(&self) -> Vec<LedgerEntry>;
    /// Inserts or replaces an entry (durably).
    fn upsert(&mut self, e: LedgerEntry) -> Result<(), String>;
    /// Removes an entry (durably).
    fn remove(&mut self, id: &str) -> Result<(), String>;
    /// Cloaking ownership record.
    fn cloaking(&self) -> Option<CloakingRecord>;
    /// Sets or clears the cloaking record (durably).
    fn set_cloaking(&mut self, r: Option<CloakingRecord>) -> Result<(), String>;
}

impl LedgerStore for HiddenDevicesLedger {
    fn get(&self, id: &str) -> Option<LedgerEntry> {
        HiddenDevicesLedger::get(self, id).cloned()
    }
    fn entries(&self) -> Vec<LedgerEntry> {
        self.entries.clone()
    }
    fn upsert(&mut self, e: LedgerEntry) -> Result<(), String> {
        HiddenDevicesLedger::upsert(self, e).map_err(|e| e.to_string())
    }
    fn remove(&mut self, id: &str) -> Result<(), String> {
        HiddenDevicesLedger::remove(self, id).map_err(|e| e.to_string())
    }
    fn cloaking(&self) -> Option<CloakingRecord> {
        self.cloaking
    }
    fn set_cloaking(&mut self, r: Option<CloakingRecord>) -> Result<(), String> {
        HiddenDevicesLedger::set_cloaking(self, r).map_err(|e| e.to_string())
    }
}

/// Why activation failed. The coordinator has already rolled back as far
/// as possible; `rollback` lists anything that could not be undone (and is
/// still recorded in the ledger for later recovery).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActivationError {
    /// OpenPedal could not be added to the HidHide allow-list.
    #[error("cannot add OpenPedal to the HidHide allow-list: {0}")]
    AllowList(String),
    /// The virtual device could not be opened.
    #[error("virtual device unavailable: {0}")]
    Backend(OutputError),
    /// Enabling cloaking would also hide these unrelated devices.
    #[error(
        "HidHide cloaking is off and would also hide {0:?}; remove them from HidHide's list first"
    )]
    CloakingWouldHideOthers(Vec<String>),
    /// A HidHide or ledger step failed.
    #[error("{step} failed: {error}{}", rollback_note(.rollback))]
    Step {
        /// Step that failed.
        step: &'static str,
        /// Error.
        error: String,
        /// Rollback problems (empty if fully rolled back).
        rollback: Vec<String>,
    },
}

fn rollback_note(r: &[String]) -> String {
    if r.is_empty() {
        String::new()
    } else {
        format!(" (could not fully roll back: {})", r.join("; "))
    }
}

/// Normalizes an instance id (HidHide ids are case-insensitive).
fn norm(id: &str) -> String {
    id.trim().to_ascii_uppercase()
}

/// Owns device hiding and global cloaking.
pub struct VirtualOutputCoordinator<H: HidHideControl, L: LedgerStore> {
    hidhide: H,
    ledger: L,
}

impl<H: HidHideControl, L: LedgerStore> VirtualOutputCoordinator<H, L> {
    /// Creates a coordinator.
    pub fn new(hidhide: H, ledger: L) -> Self {
        Self { hidhide, ledger }
    }

    /// The ledger (for inspection).
    pub fn ledger(&self) -> &L {
        &self.ledger
    }

    /// Activates virtual mode for a device: opens `backend` (which the
    /// caller then hands to the session with `already_open: true`), hides
    /// the physical device, and makes sure cloaking is on.
    pub fn activate(
        &mut self,
        instance_id: &str,
        backend: &mut dyn OutputBackend,
        layout: &OutputLayout,
    ) -> Result<(), ActivationError> {
        let id = norm(instance_id);
        // 1. Allow-list first, or OpenPedal would lose access to its own pedal.
        self.hidhide
            .ensure_app_allowed()
            .map_err(ActivationError::AllowList)?;
        // 2. Virtual device before touching HidHide: if it fails, nothing
        //    has been hidden.
        backend.open(layout).map_err(ActivationError::Backend)?;
        let fail = |this: &mut Self, backend: &mut dyn OutputBackend, step, error: String| {
            let rollback = this.rollback(&id);
            backend.close();
            ActivationError::Step {
                step,
                error,
                rollback,
            }
        };
        // 3. Ownership: an existing entry keeps its original flag (R13).
        let pre_existing = if let Some(e) = self.ledger.get(&id) {
            e.pre_existing
        } else {
            match self.hidhide.hidden_devices() {
                Ok(list) => list.iter().any(|d| norm(d) == id),
                Err(e) => {
                    backend.close();
                    return Err(ActivationError::Step {
                        step: "reading HidHide blacklist",
                        error: e,
                        rollback: Vec::new(),
                    });
                }
            }
        };
        // 4. Record intent durably before hiding.
        if let Err(e) = self.ledger.upsert(LedgerEntry {
            instance_path: id.clone(),
            state: LedgerState::Pending,
            pre_existing,
        }) {
            backend.close();
            return Err(ActivationError::Step {
                step: "writing recovery ledger",
                error: e,
                rollback: Vec::new(),
            });
        }
        // 5. Hide.
        if !pre_existing && let Err(e) = self.hidhide.hide(&id) {
            return Err(fail(self, backend, "hiding device", e));
        }
        if let Err(e) = self.ledger.upsert(LedgerEntry {
            instance_path: id.clone(),
            state: LedgerState::Hidden,
            pre_existing,
        }) {
            return Err(fail(self, backend, "writing recovery ledger", e));
        }
        // 6. Global cloaking (R12).
        match self.hidhide.cloaking() {
            Ok(true) => {}
            Ok(false) => {
                let ours: Vec<String> = self
                    .ledger
                    .entries()
                    .into_iter()
                    .map(|e| norm(&e.instance_path))
                    .collect();
                let others: Vec<String> = match self.hidhide.hidden_devices() {
                    Ok(list) => list
                        .iter()
                        .map(|d| norm(d))
                        .filter(|d| !ours.contains(d))
                        .collect(),
                    Err(e) => return Err(fail(self, backend, "reading HidHide blacklist", e)),
                };
                if !others.is_empty() {
                    let _ = self.rollback(&id);
                    backend.close();
                    return Err(ActivationError::CloakingWouldHideOthers(others));
                }
                if let Err(e) = self.ledger.set_cloaking(Some(CloakingRecord {
                    state: LedgerState::Pending,
                })) {
                    return Err(fail(self, backend, "writing recovery ledger", e));
                }
                if let Err(e) = self.hidhide.set_cloaking(true) {
                    return Err(fail(self, backend, "enabling cloaking", e));
                }
                if let Err(e) = self.ledger.set_cloaking(Some(CloakingRecord {
                    state: LedgerState::Hidden,
                })) {
                    return Err(fail(self, backend, "writing recovery ledger", e));
                }
            }
            Err(e) => return Err(fail(self, backend, "reading cloaking state", e)),
        }
        Ok(())
    }

    /// Undoes everything for `id` (best effort). Returns what could not be
    /// undone; those records stay in the ledger.
    fn rollback(&mut self, id: &str) -> Vec<String> {
        match self.release(id) {
            Ok(()) => Vec::new(),
            Err(e) => vec![e],
        }
    }

    /// Leaves virtual mode for a device: un-hides it (unless it was hidden
    /// before OpenPedal), removes its ledger entry, and turns cloaking off
    /// if OpenPedal turned it on and no OpenPedal-hidden device remains.
    ///
    /// On failure the ledger keeps the record so it can be retried.
    pub fn release(&mut self, instance_id: &str) -> Result<(), String> {
        let id = norm(instance_id);
        if let Some(entry) = self.ledger.get(&id) {
            if !entry.pre_existing {
                self.hidhide
                    .unhide(&id)
                    .map_err(|e| format!("un-hiding {id}: {e}"))?;
            }
            self.ledger.remove(&id)?;
        }
        self.release_cloaking_if_unused()
    }

    /// Turns OpenPedal-owned cloaking off once no virtual session needs it.
    /// Every ledger entry is an active session, including ones whose device
    /// was blacklisted before OpenPedal (`pre_existing`): those still rely on
    /// cloaking to stay invisible to games (review R35).
    fn release_cloaking_if_unused(&mut self) -> Result<(), String> {
        let still_needed = !self.ledger.entries().is_empty();
        if self.ledger.cloaking().is_some() && !still_needed {
            self.hidhide
                .set_cloaking(false)
                .map_err(|e| format!("disabling cloaking: {e}"))?;
            self.ledger.set_cloaking(None)?;
        }
        Ok(())
    }

    /// Startup recovery: releases every leftover entry and cloaking record.
    /// Returns the problems that remain (records are kept for next time).
    pub fn reconcile(&mut self) -> Vec<String> {
        let mut problems = Vec::new();
        for e in self.ledger.entries() {
            if let Err(err) = self.release(&e.instance_path) {
                problems.push(err);
            }
        }
        if let Err(err) = self.release_cloaking_if_unused() {
            problems.push(err);
        }
        problems
    }

    /// Emergency: un-hides every candidate that is currently blacklisted,
    /// whatever the ledger says, and clears their entries. Used by "Unhide
    /// all pedals" (covers recovery state that this user's ledger cannot see,
    /// review R22).
    ///
    /// Candidates are the given ids plus every blacklisted device for which
    /// `supported` returns true, so disconnected pedals and pedals hidden by
    /// another OpenPedal copy are found too (review R37).
    pub fn unhide_all(
        &mut self,
        candidates: &[String],
        supported: &dyn Fn(&str) -> bool,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        let hidden = match self.hidhide.hidden_devices() {
            Ok(h) => h.into_iter().map(|d| norm(&d)).collect::<Vec<_>>(),
            Err(e) => return vec![e],
        };
        let mut all: Vec<String> = candidates.iter().map(|c| norm(c)).collect();
        all.extend(hidden.iter().filter(|d| supported(d)).cloned());
        all.sort();
        all.dedup();
        for c in all {
            if hidden.contains(&c)
                && let Err(e) = self.hidhide.unhide(&c)
            {
                problems.push(e);
                continue;
            }
            if let Err(e) = self.ledger.remove(&c) {
                problems.push(e);
            }
        }
        if let Err(e) = self.release_cloaking_if_unused() {
            problems.push(e);
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpedal_output::RecordingBackend;
    use std::cell::RefCell;
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct HhState {
        hidden: BTreeSet<String>,
        cloaking: bool,
        allowed: bool,
        fail: BTreeSet<&'static str>,
    }

    #[derive(Clone, Default)]
    struct FakeHh(Arc<Mutex<HhState>>);

    impl FakeHh {
        fn s(&self) -> std::sync::MutexGuard<'_, HhState> {
            self.0.lock().unwrap()
        }
        fn fail(&self, op: &'static str, on: bool) {
            if on {
                self.s().fail.insert(op);
            } else {
                self.s().fail.remove(op);
            }
        }
        fn check(&self, op: &'static str) -> Result<(), String> {
            if self.s().fail.contains(op) {
                Err(format!("{op} failed"))
            } else {
                Ok(())
            }
        }
    }

    impl HidHideControl for FakeHh {
        fn ensure_app_allowed(&self) -> Result<(), String> {
            self.check("allow")?;
            self.s().allowed = true;
            Ok(())
        }
        fn hidden_devices(&self) -> Result<Vec<String>, String> {
            self.check("list")?;
            Ok(self.s().hidden.iter().cloned().collect())
        }
        fn hide(&self, id: &str) -> Result<(), String> {
            self.check("hide")?;
            self.s().hidden.insert(id.to_owned());
            Ok(())
        }
        fn unhide(&self, id: &str) -> Result<(), String> {
            self.check("unhide")?;
            self.s().hidden.remove(id);
            Ok(())
        }
        fn cloaking(&self) -> Result<bool, String> {
            self.check("cloak-state")?;
            Ok(self.s().cloaking)
        }
        fn set_cloaking(&self, on: bool) -> Result<(), String> {
            self.check("cloak-set")?;
            self.s().cloaking = on;
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeLedger {
        entries: Vec<LedgerEntry>,
        cloaking: Option<CloakingRecord>,
        fail_writes: RefCell<bool>,
    }

    impl LedgerStore for FakeLedger {
        fn get(&self, id: &str) -> Option<LedgerEntry> {
            self.entries.iter().find(|e| e.instance_path == id).cloned()
        }
        fn entries(&self) -> Vec<LedgerEntry> {
            self.entries.clone()
        }
        fn upsert(&mut self, e: LedgerEntry) -> Result<(), String> {
            if *self.fail_writes.borrow() {
                return Err("disk full".into());
            }
            self.entries.retain(|x| x.instance_path != e.instance_path);
            self.entries.push(e);
            Ok(())
        }
        fn remove(&mut self, id: &str) -> Result<(), String> {
            if *self.fail_writes.borrow() {
                return Err("disk full".into());
            }
            self.entries.retain(|x| x.instance_path != id);
            Ok(())
        }
        fn cloaking(&self) -> Option<CloakingRecord> {
            self.cloaking
        }
        fn set_cloaking(&mut self, r: Option<CloakingRecord>) -> Result<(), String> {
            if *self.fail_writes.borrow() {
                return Err("disk full".into());
            }
            self.cloaking = r;
            Ok(())
        }
    }

    const DEV: &str = r"HID\VID_044F&PID_0001\1";

    fn layout() -> OutputLayout {
        OutputLayout {
            axes: vec![openpedal_core::AxisId::Brake],
        }
    }

    fn coord() -> (FakeHh, VirtualOutputCoordinator<FakeHh, FakeLedger>) {
        let hh = FakeHh::default();
        (
            hh.clone(),
            VirtualOutputCoordinator::new(hh, FakeLedger::default()),
        )
    }

    #[test]
    fn happy_path_activate_and_release() {
        let (hh, mut c) = coord();
        let mut b = RecordingBackend::new();
        let bh = b.handle();
        c.activate(&DEV.to_lowercase(), &mut b, &layout()).unwrap();
        assert!(bh.is_open());
        assert!(hh.s().allowed);
        assert!(hh.s().hidden.contains(DEV), "ids are normalized");
        assert!(hh.s().cloaking);
        let e = c.ledger().get(DEV).unwrap();
        assert_eq!(e.state, LedgerState::Hidden);
        assert!(!e.pre_existing);
        assert_eq!(c.ledger().cloaking().unwrap().state, LedgerState::Hidden);

        c.release(DEV).unwrap();
        assert!(!hh.s().hidden.contains(DEV));
        assert!(!hh.s().cloaking, "we enabled it, we disable it");
        assert!(c.ledger().entries().is_empty());
        assert!(c.ledger().cloaking().is_none());
    }

    #[test]
    fn backend_failure_hides_nothing() {
        let (hh, mut c) = coord();
        let mut b = RecordingBackend::new();
        b.handle()
            .fail_open(Some(OutputError::DriverMissing("vJoy")));
        assert!(matches!(
            c.activate(DEV, &mut b, &layout()),
            Err(ActivationError::Backend(_))
        ));
        assert!(hh.s().hidden.is_empty());
        assert!(c.ledger().entries().is_empty());
    }

    #[test]
    fn allow_list_failure_aborts_first() {
        let (hh, mut c) = coord();
        hh.fail("allow", true);
        let mut b = RecordingBackend::new();
        let bh = b.handle();
        assert!(matches!(
            c.activate(DEV, &mut b, &layout()),
            Err(ActivationError::AllowList(_))
        ));
        assert!(!bh.is_open());
    }

    #[test]
    fn pre_existing_device_is_never_unhidden() {
        let (hh, mut c) = coord();
        hh.s().hidden.insert(DEV.into());
        hh.s().cloaking = true;
        let mut b = RecordingBackend::new();
        c.activate(DEV, &mut b, &layout()).unwrap();
        assert!(c.ledger().get(DEV).unwrap().pre_existing);
        assert!(
            c.ledger().cloaking().is_none(),
            "cloaking was already on: not ours"
        );
        c.release(DEV).unwrap();
        assert!(hh.s().hidden.contains(DEV), "left as the user had it");
        assert!(hh.s().cloaking);
    }

    #[test]
    fn cloaking_would_hide_unrelated_devices() {
        // Review R12.
        let (hh, mut c) = coord();
        hh.s().hidden.insert(r"HID\OTHER\1".into());
        let mut b = RecordingBackend::new();
        let bh = b.handle();
        match c.activate(DEV, &mut b, &layout()) {
            Err(ActivationError::CloakingWouldHideOthers(o)) => {
                assert_eq!(o, vec![r"HID\OTHER\1".to_owned()]);
            }
            other => panic!("{other:?}"),
        }
        assert!(!hh.s().cloaking);
        assert!(!hh.s().hidden.contains(DEV), "rolled back");
        assert!(c.ledger().entries().is_empty());
        assert!(!bh.is_open());
    }

    #[test]
    fn hide_failure_rolls_back() {
        let (hh, mut c) = coord();
        hh.fail("hide", true);
        let mut b = RecordingBackend::new();
        let bh = b.handle();
        let err = c.activate(DEV, &mut b, &layout()).unwrap_err();
        assert!(matches!(
            err,
            ActivationError::Step {
                step: "hiding device",
                ..
            }
        ));
        assert!(c.ledger().entries().is_empty());
        assert!(!bh.is_open());
    }

    #[test]
    fn cloak_enable_failure_rolls_back_hide() {
        let (hh, mut c) = coord();
        hh.fail("cloak-set", true);
        let mut b = RecordingBackend::new();
        let err = c.activate(DEV, &mut b, &layout()).unwrap_err();
        assert!(matches!(
            err,
            ActivationError::Step {
                step: "enabling cloaking",
                ..
            }
        ));
        assert!(!hh.s().hidden.contains(DEV));
    }

    #[test]
    fn ledger_failure_before_hide_touches_nothing() {
        let (hh, mut c) = coord();
        *c.ledger.fail_writes.borrow_mut() = true;
        let mut b = RecordingBackend::new();
        let bh = b.handle();
        assert!(c.activate(DEV, &mut b, &layout()).is_err());
        assert!(hh.s().hidden.is_empty());
        assert!(!bh.is_open());
    }

    #[test]
    fn failed_unhide_keeps_ownership_across_reactivation_and_restart() {
        // Review R13.
        let (hh, mut c) = coord();
        let mut b = RecordingBackend::new();
        c.activate(DEV, &mut b, &layout()).unwrap();
        hh.fail("unhide", true);
        assert!(c.release(DEV).is_err());
        assert!(!c.ledger().get(DEV).unwrap().pre_existing, "entry kept");
        // Reactivate while still hidden: must not re-observe as pre-existing.
        let mut b2 = RecordingBackend::new();
        c.activate(DEV, &mut b2, &layout()).unwrap();
        assert!(!c.ledger().get(DEV).unwrap().pre_existing);
        // "Restart": a new coordinator over the same ledger reconciles.
        hh.fail("unhide", false);
        let ledger = std::mem::take(&mut c.ledger);
        let mut restarted = VirtualOutputCoordinator::new(hh.clone(), ledger);
        assert!(restarted.reconcile().is_empty());
        assert!(!hh.s().hidden.contains(DEV));
        assert!(!hh.s().cloaking);
        assert!(restarted.ledger().entries().is_empty());
    }

    #[test]
    fn reconcile_after_crash_in_pending_state() {
        let hh = FakeHh::default();
        hh.s().hidden.insert(DEV.into());
        hh.s().cloaking = true;
        let ledger = FakeLedger {
            entries: vec![LedgerEntry {
                instance_path: DEV.into(),
                state: LedgerState::Pending,
                pre_existing: false,
            }],
            cloaking: Some(CloakingRecord {
                state: LedgerState::Pending,
            }),
            ..Default::default()
        };
        let mut c = VirtualOutputCoordinator::new(hh.clone(), ledger);
        assert!(c.reconcile().is_empty());
        assert!(hh.s().hidden.is_empty());
        assert!(!hh.s().cloaking);
    }

    #[test]
    fn reconcile_reports_problems_and_keeps_records() {
        let hh = FakeHh::default();
        hh.s().hidden.insert(DEV.into());
        hh.fail("unhide", true);
        let ledger = FakeLedger {
            entries: vec![LedgerEntry {
                instance_path: DEV.into(),
                state: LedgerState::Hidden,
                pre_existing: false,
            }],
            ..Default::default()
        };
        let mut c = VirtualOutputCoordinator::new(hh, ledger);
        assert_eq!(c.reconcile().len(), 1);
        assert_eq!(c.ledger().entries().len(), 1);
    }

    #[test]
    fn two_devices_share_cloaking_until_last_release() {
        let (hh, mut c) = coord();
        let other = r"HID\VID_044F&PID_0002\9";
        c.activate(DEV, &mut RecordingBackend::new(), &layout())
            .unwrap();
        c.activate(other, &mut RecordingBackend::new(), &layout())
            .unwrap();
        c.release(DEV).unwrap();
        assert!(hh.s().cloaking, "still needed by the other device");
        c.release(other).unwrap();
        assert!(!hh.s().cloaking);
    }

    #[test]
    fn unhide_all_ignores_ledger() {
        let (hh, mut c) = coord();
        hh.s().hidden.insert(DEV.into());
        hh.s().hidden.insert(r"HID\UNRELATED\1".into());
        assert!(c.unhide_all(&[DEV.to_lowercase()], &|_| false).is_empty());
        assert!(!hh.s().hidden.contains(DEV));
        assert!(
            hh.s().hidden.contains(r"HID\UNRELATED\1"),
            "only candidates"
        );
        hh.fail("list", true);
        assert_eq!(c.unhide_all(&[DEV.into()], &|_| false).len(), 1);
    }

    #[test]
    fn unhide_all_finds_supported_devices_in_the_blacklist() {
        let (hh, mut c) = coord();
        // Hidden by a crashed copy elsewhere: not connected, not in our ledger.
        hh.s().hidden.insert(r"HID\VID_044F&PID_B10A\7&1".into());
        hh.s().hidden.insert(r"HID\VID_1234&PID_0001\1".into());
        let problems = c.unhide_all(&[], &|id| id.contains("VID_044F&PID_B10A"));
        assert!(problems.is_empty());
        assert!(!hh.s().hidden.contains(r"HID\VID_044F&PID_B10A\7&1"));
        assert!(
            hh.s().hidden.contains(r"HID\VID_1234&PID_0001\1"),
            "unsupported devices are left alone"
        );
    }

    #[test]
    fn cloaking_stays_while_a_pre_existing_session_is_active() {
        let (hh, mut c) = coord();
        let q = r"HID\VID_0001&PID_0002\9";
        // P was blacklisted by the user; cloaking was off.
        hh.s().hidden.insert(DEV.into());
        let mut bp = RecordingBackend::new();
        c.activate(DEV, &mut bp, &layout()).unwrap();
        assert!(c.ledger().get(DEV).unwrap().pre_existing);
        assert!(hh.s().cloaking, "turned on for P");
        let mut bq = RecordingBackend::new();
        c.activate(q, &mut bq, &layout()).unwrap();
        c.release(q).unwrap();
        assert!(hh.s().cloaking, "P still needs cloaking (R35)");
        c.release(DEV).unwrap();
        assert!(!hh.s().cloaking, "off once no session needs it");
        assert!(hh.s().hidden.contains(DEV), "P stays as the user had it");
    }

    #[test]
    fn storage_ledger_adapter() {
        let d = tempfile::tempdir().unwrap();
        let paths = openpedal_storage::Paths::at(d.path());
        let ledger = HiddenDevicesLedger::load(&paths).unwrap();
        let hh = FakeHh::default();
        let mut c = VirtualOutputCoordinator::new(hh.clone(), ledger);
        c.activate(DEV, &mut RecordingBackend::new(), &layout())
            .unwrap();
        let on_disk = HiddenDevicesLedger::load(&paths).unwrap();
        assert_eq!(on_disk.entries.len(), 1);
        assert!(on_disk.cloaking.is_some());
        c.release(DEV).unwrap();
        let on_disk = HiddenDevicesLedger::load(&paths).unwrap();
        assert!(on_disk.entries.is_empty() && on_disk.cloaking.is_none());
    }

    #[test]
    fn error_messages() {
        let e = ActivationError::Step {
            step: "x",
            error: "y".into(),
            rollback: vec!["z".into()],
        };
        assert!(e.to_string().contains("could not fully roll back: z"));
        let e = ActivationError::Step {
            step: "x",
            error: "y".into(),
            rollback: vec![],
        };
        assert_eq!(e.to_string(), "x failed: y");
    }
}
