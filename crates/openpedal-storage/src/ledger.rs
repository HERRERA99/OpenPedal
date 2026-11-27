//! Recovery ledger for devices hidden through HidHide.
//!
//! An entry is written as [`LedgerState::Pending`] **before** a device is
//! hidden and removed only after it was successfully un-hidden, so a crash
//! at any point leaves enough information to restore the device at the next
//! start (see `VirtualOutputCoordinator` in `openpedal-engine`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::atomic::{self, write_atomic};
use crate::error::StorageError;
use crate::paths::Paths;

/// Lifecycle state of a ledger entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LedgerState {
    /// We are about to hide the device (or the hide result is unknown).
    Pending,
    /// The device was hidden by OpenPedal.
    Hidden,
}

/// One device OpenPedal is responsible for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEntry {
    /// Device instance path, as HidHide expects it.
    pub instance_path: String,
    /// State.
    pub state: LedgerState,
    /// `true` if the device was already hidden before OpenPedal touched it;
    /// such devices are never un-hidden by OpenPedal.
    pub pre_existing: bool,
}

/// Record that OpenPedal turned HidHide's **global** cloaking on (review
/// R12). It exists only while OpenPedal owns that change, and is written
/// before cloaking is enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloakingRecord {
    /// `Pending` until cloaking is confirmed on, then `Hidden` (applied).
    pub state: LedgerState,
}

/// The persisted ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HiddenDevicesLedger {
    /// Entries, at most one per instance path.
    #[serde(default)]
    pub entries: Vec<LedgerEntry>,
    /// Set while OpenPedal owns the global cloaking flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloaking: Option<CloakingRecord>,
    #[serde(skip)]
    path: PathBuf,
}

impl HiddenDevicesLedger {
    /// Loads the ledger at the standard location (empty if missing).
    pub fn load(paths: &Paths) -> Result<Self, StorageError> {
        Self::load_from(&paths.ledger_file())
    }

    /// Loads the ledger from an explicit file (empty if missing).
    pub fn load_from(path: &Path) -> Result<Self, StorageError> {
        let mut l = if path.exists() {
            let text = atomic::read_to_string(path)?;
            toml::from_str::<Self>(&text).map_err(|source| StorageError::Parse {
                path: path.to_owned(),
                source,
            })?
        } else {
            Self::default()
        };
        l.path = path.to_owned();
        Ok(l)
    }

    /// Persists the ledger (fsynced, atomic).
    pub fn save(&self) -> Result<(), StorageError> {
        let text = toml::to_string_pretty(self)?;
        write_atomic(&self.path, text.as_bytes())
    }

    /// Looks up an entry.
    pub fn get(&self, instance_path: &str) -> Option<&LedgerEntry> {
        self.entries
            .iter()
            .find(|e| e.instance_path == instance_path)
    }

    /// Applies `change` and saves; if saving fails the in-memory state is
    /// restored, so memory never claims something the disk does not.
    fn transact(&mut self, change: impl FnOnce(&mut Self)) -> Result<(), StorageError> {
        let before = self.clone();
        change(self);
        if *self == before {
            return Ok(());
        }
        self.save().inspect_err(|_| *self = before)
    }

    /// Inserts or replaces an entry and saves immediately.
    pub fn upsert(&mut self, entry: LedgerEntry) -> Result<(), StorageError> {
        self.transact(|l| {
            if let Some(e) = l
                .entries
                .iter_mut()
                .find(|e| e.instance_path == entry.instance_path)
            {
                *e = entry;
            } else {
                l.entries.push(entry);
            }
        })
    }

    /// Removes an entry (if present) and saves immediately.
    pub fn remove(&mut self, instance_path: &str) -> Result<(), StorageError> {
        self.transact(|l| l.entries.retain(|e| e.instance_path != instance_path))
    }

    /// Sets or clears the cloaking record and saves immediately.
    pub fn set_cloaking(&mut self, record: Option<CloakingRecord>) -> Result<(), StorageError> {
        self.transact(|l| l.cloaking = record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(p: &str, state: LedgerState) -> LedgerEntry {
        LedgerEntry {
            instance_path: p.into(),
            state,
            pre_existing: false,
        }
    }

    #[test]
    fn missing_is_empty() {
        let d = tempfile::tempdir().unwrap();
        let l = HiddenDevicesLedger::load(&Paths::at(d.path())).unwrap();
        assert!(l.entries.is_empty());
    }

    #[test]
    fn upsert_get_remove_persist() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        let mut l = HiddenDevicesLedger::load(&paths).unwrap();
        l.upsert(entry("HID\\A", LedgerState::Pending)).unwrap();
        l.upsert(entry("HID\\B", LedgerState::Pending)).unwrap();
        l.upsert(entry("HID\\A", LedgerState::Hidden)).unwrap();
        let reloaded = HiddenDevicesLedger::load(&paths).unwrap();
        assert_eq!(reloaded.entries.len(), 2);
        assert_eq!(reloaded.get("HID\\A").unwrap().state, LedgerState::Hidden);
        l.remove("HID\\A").unwrap();
        l.remove("HID\\missing").unwrap();
        let reloaded = HiddenDevicesLedger::load(&paths).unwrap();
        assert!(reloaded.get("HID\\A").is_none());
        assert!(reloaded.get("HID\\B").is_some());
    }

    #[test]
    fn cloaking_record_persists_and_clears() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::at(d.path());
        let mut l = HiddenDevicesLedger::load(&paths).unwrap();
        l.set_cloaking(Some(CloakingRecord {
            state: LedgerState::Pending,
        }))
        .unwrap();
        assert_eq!(
            HiddenDevicesLedger::load(&paths).unwrap().cloaking,
            Some(CloakingRecord {
                state: LedgerState::Pending
            })
        );
        l.set_cloaking(None).unwrap();
        assert_eq!(HiddenDevicesLedger::load(&paths).unwrap().cloaking, None);
    }

    #[test]
    fn failed_save_restores_memory() {
        let d = tempfile::tempdir().unwrap();
        // The ledger path is a directory, so saving must fail.
        let p = d.path().join("ledger-dir");
        std::fs::create_dir(&p).unwrap();
        let mut l = HiddenDevicesLedger {
            path: p,
            ..Default::default()
        };
        assert!(l.upsert(entry("HID\\A", LedgerState::Pending)).is_err());
        assert!(l.entries.is_empty(), "memory rolled back");
        assert!(
            l.set_cloaking(Some(CloakingRecord {
                state: LedgerState::Hidden
            }))
            .is_err()
        );
        assert_eq!(l.cloaking, None);
        // No-op changes do not touch the disk at all.
        assert!(l.remove("missing").is_ok());
    }

    #[test]
    fn corrupt_ledger_is_error() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("l.toml");
        std::fs::write(&p, "entries = 3").unwrap();
        assert!(matches!(
            HiddenDevicesLedger::load_from(&p),
            Err(StorageError::Parse { .. })
        ));
    }
}
