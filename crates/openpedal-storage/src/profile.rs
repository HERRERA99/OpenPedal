//! Named per-device profiles.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use openpedal_core::{AxisId, AxisOverride};
use openpedal_devices::DeviceDefinition;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::atomic::{self, write_atomic};
use crate::error::StorageError;
use crate::migrate::{self, Migration, MigrationOutcome};
use crate::paths::{Paths, check_device_id};

/// Current profile schema version.
pub const CURRENT_PROFILE_VERSION: u32 = 1;
/// Maximum profile name length (characters).
pub const MAX_NAME_LEN: usize = 64;
/// Migration chain for profiles. v1 is the baseline; add steps here.
const PROFILE_MIGRATIONS: &[Migration] = &[];
/// File holding the slug of the default profile, per device directory.
const DEFAULT_FILE: &str = "_default";

/// A named set of axis configurations for one device model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// Schema version of this document.
    pub schema_version: u32,
    /// Display name.
    pub name: String,
    /// Device definition id this profile applies to.
    pub device: String,
    /// Creation time.
    #[serde(with = "time::serde::rfc3339")]
    pub created: OffsetDateTime,
    /// Last modification time.
    #[serde(with = "time::serde::rfc3339")]
    pub modified: OffsetDateTime,
    /// Free-form notes.
    #[serde(default)]
    pub notes: String,
    /// Per-axis overrides. Missing axes and omitted fields inherit the
    /// device definition defaults (see [`crate::resolve`]).
    #[serde(default)]
    pub axes: BTreeMap<AxisId, AxisOverride>,
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

impl Profile {
    /// A new, empty profile stamped with the current time.
    pub fn new(name: impl Into<String>, device: impl Into<String>) -> Self {
        let now = now();
        Self {
            schema_version: CURRENT_PROFILE_VERSION,
            name: name.into(),
            device: device.into(),
            created: now,
            modified: now,
            notes: String::new(),
            axes: BTreeMap::new(),
        }
    }

    /// Validates name, device id and every axis override (structure only).
    pub fn validate(&self) -> Result<(), StorageError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(StorageError::InvalidProfile(
                "name must not be empty".into(),
            ));
        }
        if name.chars().count() > MAX_NAME_LEN {
            return Err(StorageError::InvalidProfile(format!(
                "name must be at most {MAX_NAME_LEN} characters"
            )));
        }
        check_device_id(&self.device)?;
        for (axis, cfg) in &self.axes {
            cfg.validate().map_err(|source| StorageError::InvalidAxis {
                axis: *axis,
                source,
            })?;
        }
        Ok(())
    }

    /// Validates the profile against the device it targets (review R30):
    /// same device id, only axes the device has, and every resolved axis
    /// configuration valid.
    pub fn validate_for(&self, def: &DeviceDefinition) -> Result<(), StorageError> {
        self.validate()?;
        if self.device != def.id {
            return Err(StorageError::DeviceMismatch {
                expected: def.id.clone(),
                found: self.device.clone(),
            });
        }
        for (axis, o) in &self.axes {
            if !def.axes.iter().any(|a| a.id == *axis) {
                return Err(StorageError::UnknownAxis {
                    device: def.id.clone(),
                    axis: *axis,
                });
            }
            o.apply(&def.default_config(*axis))
                .validate()
                .map_err(|source| StorageError::InvalidAxis {
                    axis: *axis,
                    source,
                })?;
        }
        Ok(())
    }

    /// Serializes to TOML after validating, and checks that the text parses
    /// back to an equal, valid profile (so a save never produces a file that
    /// cannot be loaded).
    pub fn to_toml(&self) -> Result<String, StorageError> {
        self.validate()?;
        let text = toml::to_string_pretty(self)?;
        let back: Profile = toml::from_str(&text).map_err(|source| StorageError::Parse {
            path: PathBuf::from("<serialized profile>"),
            source,
        })?;
        back.validate()?;
        if back != *self {
            return Err(StorageError::InvalidProfile(
                "profile does not round-trip through TOML".into(),
            ));
        }
        Ok(text)
    }
}

/// Health of a profile file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileStatus {
    /// Loads and can be edited.
    Ok,
    /// Written by a newer version: can be used (if readable), never saved.
    ReadOnly,
    /// Cannot be loaded; the message explains why.
    Corrupt(String),
}

/// One entry in a profile listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileEntry {
    /// File stem (stable identifier within the device).
    pub slug: String,
    /// Display name (the slug if the file is corrupt).
    pub name: String,
    /// Status.
    pub status: ProfileStatus,
}

/// A profile read from disk.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedProfile {
    /// Slug the profile was loaded from.
    pub slug: String,
    /// Contents, as understood by this version.
    pub profile: Profile,
    /// `true` if written by a newer schema version (do not save over it).
    pub read_only: bool,
    /// `Some(old_version)` if it was migrated on load (a backup was made).
    pub migrated_from: Option<u32>,
    /// The file's exact original text. Export uses it for read-only
    /// profiles so nothing a newer version wrote is lost (review R23).
    pub original: String,
}

/// Turns a profile name into a file-system-safe slug.
///
/// Lowercases ASCII letters, keeps digits, maps everything else to `-`,
/// collapses repeats and trims dashes. Returns `"profile"` if nothing is
/// left (e.g. a name made only of symbols or non-ASCII characters).
pub fn slugify(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    let mut s: String = trimmed.chars().take(48).collect();
    while s.ends_with('-') {
        s.pop();
    }
    if s.is_empty() {
        "profile".to_owned()
    } else {
        s
    }
}

/// Reads and writes profiles under [`Paths::profiles_root`].
#[derive(Debug, Clone)]
pub struct ProfileStore {
    paths: Paths,
}

impl ProfileStore {
    /// Creates a store over the given paths.
    pub fn new(paths: Paths) -> Self {
        Self { paths }
    }

    fn file(&self, device: &str, slug: &str) -> Result<PathBuf, StorageError> {
        Ok(self
            .paths
            .profiles_dir(device)?
            .join(format!("{slug}.toml")))
    }

    fn check_slug(slug: &str) -> Result<(), StorageError> {
        let ok = !slug.is_empty()
            && slug != DEFAULT_FILE
            && slug
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if ok {
            Ok(())
        } else {
            Err(StorageError::NotFound(slug.to_owned()))
        }
    }

    /// Lists the profiles of a device, sorted by name (case-insensitive).
    pub fn list(&self, device: &str) -> Result<Vec<ProfileEntry>, StorageError> {
        let dir = self.paths.profiles_dir(device)?;
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(StorageError::io(dir, e)),
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(slug) = name.strip_suffix(".toml") else {
                continue;
            };
            if slug.starts_with('.') || Self::check_slug(slug).is_err() {
                continue; // temp files and foreign names
            }
            let entry = match read_profile_file(&path) {
                Ok(r) => ProfileEntry {
                    slug: slug.to_owned(),
                    name: r.profile.name,
                    status: if r.read_only {
                        ProfileStatus::ReadOnly
                    } else {
                        ProfileStatus::Ok
                    },
                },
                Err(StorageError::ReadOnly { .. }) => ProfileEntry {
                    slug: slug.to_owned(),
                    name: future_name(&path).unwrap_or_else(|| slug.to_owned()),
                    status: ProfileStatus::ReadOnly,
                },
                Err(e) => ProfileEntry {
                    slug: slug.to_owned(),
                    name: slug.to_owned(),
                    status: ProfileStatus::Corrupt(e.to_string()),
                },
            };
            out.push(entry);
        }
        out.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.slug.cmp(&b.slug))
        });
        Ok(out)
    }

    /// Loads a profile, migrating (with a backup) if it is older.
    pub fn load(&self, device: &str, slug: &str) -> Result<LoadedProfile, StorageError> {
        Self::check_slug(slug)?;
        let path = self.file(device, slug)?;
        if !path.exists() {
            return Err(StorageError::NotFound(slug.to_owned()));
        }
        let r = read_profile_file(&path)?;
        if let Some(from) = r.migrated_from {
            self.backup(&path, from)?;
            write_atomic(&path, r.profile.to_toml()?.as_bytes())?;
        }
        Ok(LoadedProfile {
            slug: slug.to_owned(),
            profile: r.profile,
            read_only: r.read_only,
            migrated_from: r.migrated_from,
            original: r.original,
        })
    }

    fn backup(&self, path: &Path, version: u32) -> Result<(), StorageError> {
        let stamp = OffsetDateTime::now_utc().unix_timestamp();
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("profile");
        let dest = self
            .paths
            .backups_dir()
            .join(format!("{name}.v{version}.{stamp}.toml"));
        let bytes = fs::read(path).map_err(|e| StorageError::io(path, e))?;
        write_atomic(&dest, &bytes)
    }

    fn unique_slug(&self, device: &str, name: &str) -> Result<String, StorageError> {
        let base = slugify(name);
        if !self.file(device, &base)?.exists() {
            return Ok(base);
        }
        for n in 2..=u32::MAX {
            let s = format!("{base}-{n}");
            if !self.file(device, &s)?.exists() {
                return Ok(s);
            }
        }
        Err(StorageError::InvalidProfile("no free profile name".into()))
    }

    /// Saves a new profile under a fresh slug derived from its name.
    pub fn create(&self, profile: &Profile) -> Result<String, StorageError> {
        let text = profile.to_toml()?;
        let slug = self.unique_slug(&profile.device, &profile.name)?;
        write_atomic(&self.file(&profile.device, &slug)?, text.as_bytes())?;
        Ok(slug)
    }

    /// Overwrites the profile stored at `slug`, updating `modified`.
    ///
    /// Refuses to overwrite a file written by a newer version.
    pub fn save(&self, slug: &str, profile: &mut Profile) -> Result<(), StorageError> {
        Self::check_slug(slug)?;
        let path = self.file(&profile.device, slug)?;
        refuse_newer(&path, CURRENT_PROFILE_VERSION)?;
        let previous = profile.modified;
        profile.modified = now();
        let text = match profile.to_toml() {
            Ok(t) => t,
            Err(e) => {
                profile.modified = previous;
                return Err(e);
            }
        };
        write_atomic(&path, text.as_bytes())
    }

    fn read_only_error(&self, device: &str, slug: &str, found: u32) -> StorageError {
        StorageError::ReadOnly {
            path: self.file(device, slug).unwrap_or_default(),
            found,
            supported: CURRENT_PROFILE_VERSION,
        }
    }

    /// Renames a profile; returns the new slug.
    pub fn rename(&self, device: &str, slug: &str, new_name: &str) -> Result<String, StorageError> {
        let mut loaded = self.load(device, slug)?;
        if loaded.read_only {
            return Err(self.read_only_error(device, slug, loaded.profile.schema_version));
        }
        loaded.profile.name = new_name.to_owned();
        loaded.profile.validate()?;
        let new_slug = if slugify(new_name) == slug {
            slug.to_owned()
        } else {
            self.unique_slug(device, new_name)?
        };
        self.save(&new_slug, &mut loaded.profile)?;
        if new_slug != slug {
            let was_default = self.default_for(device)?.as_deref() == Some(slug);
            let old = self.file(device, slug)?;
            fs::remove_file(&old).map_err(|e| StorageError::io(old, e))?;
            if was_default {
                self.set_default(device, Some(&new_slug))?;
            }
        }
        Ok(new_slug)
    }

    /// Copies a profile under a new name; returns the new slug.
    ///
    /// Read-only (newer-version) profiles cannot be duplicated, because the
    /// copy would silently drop what this version does not understand.
    pub fn duplicate(
        &self,
        device: &str,
        slug: &str,
        new_name: &str,
    ) -> Result<String, StorageError> {
        let loaded = self.load(device, slug)?;
        if loaded.read_only {
            return Err(self.read_only_error(device, slug, loaded.profile.schema_version));
        }
        let mut copy = loaded.profile;
        let fresh = Profile::new(new_name, device);
        copy.name = fresh.name;
        copy.created = fresh.created;
        copy.modified = fresh.modified;
        self.create(&copy)
    }

    /// Deletes a profile (and clears it as default).
    pub fn delete(&self, device: &str, slug: &str) -> Result<(), StorageError> {
        Self::check_slug(slug)?;
        let path = self.file(device, slug)?;
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(StorageError::NotFound(slug.to_owned()));
            }
            Err(e) => return Err(StorageError::io(path, e)),
        }
        if self.default_for(device)?.as_deref() == Some(slug) {
            self.set_default(device, None)?;
        }
        Ok(())
    }

    /// Writes a profile to a path outside the store (export).
    ///
    /// Read-only profiles are exported byte-for-byte. The destination may
    /// not be inside the profile store and may not be an existing file
    /// written by a newer version (review R23).
    pub fn export(&self, device: &str, slug: &str, dest: &Path) -> Result<(), StorageError> {
        // A profile from a newer version that this one cannot even parse is
        // exported byte for byte (review R43).
        let loaded = match self.load(device, slug) {
            Ok(l) => Some(l),
            Err(StorageError::ReadOnly { .. }) => None,
            Err(e) => return Err(e),
        };
        let root = self.paths.profiles_root();
        let dest_abs = std::path::absolute(dest).unwrap_or_else(|_| dest.to_owned());
        let root_abs = std::path::absolute(&root).unwrap_or(root);
        if dest_abs.starts_with(&root_abs) {
            return Err(StorageError::InvalidProfile(
                "cannot export into the profile store".into(),
            ));
        }
        refuse_newer(dest, CURRENT_PROFILE_VERSION)?;
        match loaded {
            Some(l) if !l.read_only => write_atomic(dest, l.profile.to_toml()?.as_bytes()),
            Some(l) => write_atomic(dest, l.original.as_bytes()),
            None => {
                let src = self.file(device, slug)?;
                let bytes = fs::read(&src).map_err(|e| StorageError::io(&src, e))?;
                write_atomic(dest, &bytes)
            }
        }
    }

    /// Imports a profile file; returns `(device id, new slug)`.
    ///
    /// The file is migrated and validated against the definition of the
    /// device it names (review R30). Files from newer versions are rejected
    /// because they could not be saved afterwards.
    pub fn import(
        &self,
        src: &Path,
        definitions: &[DeviceDefinition],
    ) -> Result<(String, String), StorageError> {
        self.import_read(read_profile_file(src)?, src, definitions)
    }

    /// Imports a profile share code (`docs/profile-sharing.md`); returns
    /// `(device id, new slug)`. Same checks as [`import`](Self::import).
    pub fn import_share_code(
        &self,
        code: &str,
        definitions: &[DeviceDefinition],
    ) -> Result<(String, String), StorageError> {
        let text = crate::share::decode(code)?;
        let origin = Path::new("share code");
        self.import_read(read_profile_str(text, origin)?, origin, definitions)
    }

    /// The share code of a stored profile (without calibrations).
    pub fn share_code(&self, device: &str, slug: &str) -> Result<String, StorageError> {
        crate::share::encode(&self.load(device, slug)?.profile)
    }

    fn import_read(
        &self,
        r: ReadProfile,
        src: &Path,
        definitions: &[DeviceDefinition],
    ) -> Result<(String, String), StorageError> {
        if r.read_only {
            return Err(StorageError::ReadOnly {
                path: src.to_owned(),
                found: r.profile.schema_version,
                supported: CURRENT_PROFILE_VERSION,
            });
        }
        let mut profile = r.profile;
        let def = definitions
            .iter()
            .find(|d| d.id == profile.device)
            .ok_or_else(|| StorageError::UnknownDevice(profile.device.clone()))?;
        profile.validate_for(def)?;
        profile.schema_version = CURRENT_PROFILE_VERSION;
        let taken: Vec<String> = self
            .list(&profile.device)?
            .into_iter()
            .map(|e| e.name)
            .collect();
        profile.name = unique_name(&profile.name, &taken);
        let slug = self.create(&profile)?;
        Ok((profile.device, slug))
    }

    /// The default profile slug of a device, if set and still present.
    pub fn default_for(&self, device: &str) -> Result<Option<String>, StorageError> {
        let path = self.paths.profiles_dir(device)?.join(DEFAULT_FILE);
        match fs::read_to_string(&path) {
            Ok(s) => {
                let slug = s.trim().to_owned();
                Ok(
                    (Self::check_slug(&slug).is_ok() && self.file(device, &slug)?.exists())
                        .then_some(slug),
                )
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(StorageError::io(path, e)),
        }
    }

    /// Sets (or clears with `None`) the default profile of a device.
    pub fn set_default(&self, device: &str, slug: Option<&str>) -> Result<(), StorageError> {
        let path = self.paths.profiles_dir(device)?.join(DEFAULT_FILE);
        match slug {
            Some(s) => {
                Self::check_slug(s)?;
                if !self.file(device, s)?.exists() {
                    return Err(StorageError::NotFound(s.to_owned()));
                }
                write_atomic(&path, s.as_bytes())
            }
            None => match fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(StorageError::io(path, e)),
            },
        }
    }
}

/// Fails with [`StorageError::ReadOnly`] if `path` holds a TOML document
/// with a `schema_version` newer than `supported`. Missing or unreadable
/// files are not an error (the caller is about to replace them).
pub(crate) fn refuse_newer(path: &Path, supported: u32) -> Result<(), StorageError> {
    if let Ok(text) = fs::read_to_string(path)
        && let Ok(table) = text.parse::<toml::Table>()
    {
        let found = migrate::version_of(&table);
        if found > supported {
            return Err(StorageError::ReadOnly {
                path: path.to_owned(),
                found,
                supported,
            });
        }
    }
    Ok(())
}

fn future_name(path: &Path) -> Option<String> {
    let table: toml::Table = fs::read_to_string(path).ok()?.parse().ok()?;
    table.get("name")?.as_str().map(ToOwned::to_owned)
}

struct ReadProfile {
    profile: Profile,
    read_only: bool,
    migrated_from: Option<u32>,
    original: String,
}

/// Reads, migrates and validates a profile file.
///
/// A newer-version file that this version cannot even deserialize (e.g. it
/// uses a new curve kind) is reported as [`StorageError::ReadOnly`], not as
/// corruption.
fn read_profile_file(path: &Path) -> Result<ReadProfile, StorageError> {
    read_profile_str(atomic::read_to_string(path)?, path)
}

/// Parses, migrates and validates profile text; `path` only labels errors.
fn read_profile_str(original: String, path: &Path) -> Result<ReadProfile, StorageError> {
    let table: toml::Table = original.parse().map_err(|source| StorageError::Parse {
        path: path.to_owned(),
        source,
    })?;
    let outcome = migrate::migrate(table, CURRENT_PROFILE_VERSION, PROFILE_MIGRATIONS)?;
    let (table, read_only, migrated_from, found) = match outcome {
        MigrationOutcome::UpToDate(t) => (t, false, None, CURRENT_PROFILE_VERSION),
        MigrationOutcome::Migrated { table, from } => (table, false, Some(from), from),
        MigrationOutcome::Newer { table, found } => (table, true, None, found),
    };
    let parsed: Result<Profile, _> = table.try_into();
    let profile = match parsed {
        Ok(p) => p,
        Err(_) if read_only => {
            return Err(StorageError::ReadOnly {
                path: path.to_owned(),
                found,
                supported: CURRENT_PROFILE_VERSION,
            });
        }
        Err(source) => {
            return Err(StorageError::Parse {
                path: path.to_owned(),
                source,
            });
        }
    };
    profile.validate()?;
    Ok(ReadProfile {
        profile,
        read_only,
        migrated_from,
        original,
    })
}

/// `base`, or `base (2)`, `base (3)`… so that it differs (ignoring case)
/// from every name in `taken`. Imported profiles get distinct display names.
pub fn unique_name(base: &str, taken: &[String]) -> String {
    let is_taken = |n: &str| taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    if !is_taken(base) {
        return base.to_owned();
    }
    // Among len + 1 candidates at least one is free (pigeonhole).
    (2..=taken.len() + 2)
        .map(|i| format!("{base} ({i})"))
        .find(|n| !is_taken(n))
        .unwrap_or_else(|| base.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use openpedal_core::{Calibration, Deadzone, ResponseCurve, Smoothing};

    const DEV: &str = "acme";

    fn store() -> (tempfile::TempDir, ProfileStore) {
        let d = tempfile::tempdir().unwrap();
        let s = ProfileStore::new(Paths::at(d.path()));
        (d, s)
    }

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
"#,
        )
        .unwrap()
    }

    fn sample(name: &str) -> Profile {
        let mut p = Profile::new(name, DEV);
        p.axes.insert(
            AxisId::Brake,
            AxisOverride {
                calibration: Some(Calibration {
                    min: 10,
                    max: 60000,
                }),
                deadzone: Some(Deadzone {
                    lower: 0.03,
                    upper: 0.04,
                }),
                curve: Some(ResponseCurve::Points {
                    points: vec![[0.0, 0.0], [0.3, 0.15], [0.7, 0.6], [1.0, 1.0]],
                }),
                smoothing: Some(Smoothing::Ema { alpha: 0.000_01 }),
                ..Default::default()
            },
        );
        p
    }

    fn dir(d: &tempfile::TempDir) -> PathBuf {
        Paths::at(d.path()).profiles_dir(DEV).unwrap()
    }

    #[test]
    fn share_codes_import_like_files() {
        let d = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(Paths::at(d.path()));
        let defs = vec![def()];
        let mut p = Profile::new("Race", &defs[0].id);
        p.notes = "shared".into();
        let slug = store.create(&p).unwrap();
        let code = store.share_code(&defs[0].id, &slug).unwrap();
        let (dev, imported) = store.import_share_code(&code, &defs).unwrap();
        assert_eq!(dev, defs[0].id);
        assert_ne!(imported, slug, "a new profile with a distinct name");
        let loaded = store.load(&dev, &imported).unwrap().profile;
        assert_eq!(loaded.name, "Race (2)");
        assert_eq!(loaded.notes, "shared");
        assert!(matches!(
            store.import_share_code("nope", &defs),
            Err(StorageError::InvalidShareCode(_))
        ));
        // A code for a device this installation does not know.
        let other = crate::share::encode(&Profile::new("X", "unknown-device")).unwrap();
        assert!(matches!(
            store.import_share_code(&other, &defs),
            Err(StorageError::UnknownDevice(_))
        ));
    }

    #[test]
    fn slugify_cases() {
        assert_eq!(slugify("ACC - GT3"), "acc-gt3");
        assert_eq!(slugify("  Hello,  World!! "), "hello-world");
        assert_eq!(slugify("Fórmula 1"), "f-rmula-1");
        assert_eq!(slugify("★★★"), "profile");
        assert_eq!(slugify(""), "profile");
        assert_eq!(slugify(&"a".repeat(100)).len(), 48);
        assert!(!slugify(&format!("{}-x", "a".repeat(47))).ends_with('-'));
    }

    #[test]
    fn validate_rules() {
        assert!(sample("ok").validate().is_ok());
        assert!(Profile::new("  ", DEV).validate().is_err());
        assert!(Profile::new("x".repeat(65), DEV).validate().is_err());
        assert!(Profile::new("x".repeat(64), DEV).validate().is_ok());
        for bad in ["", "../evil", "C:escape", "Acme"] {
            assert!(Profile::new("x", bad).validate().is_err(), "{bad}");
        }
        let mut bad = sample("bad");
        bad.axes.get_mut(&AxisId::Brake).unwrap().deadzone = Some(Deadzone {
            lower: 0.95,
            upper: 0.0,
        });
        assert!(matches!(
            bad.validate(),
            Err(StorageError::InvalidAxis { .. })
        ));
    }

    #[test]
    fn validate_for_device_context() {
        let d = def();
        assert!(sample("ok").validate_for(&d).is_ok());
        let other = Profile::new("x", "other-device");
        assert!(matches!(
            other.validate_for(&d),
            Err(StorageError::DeviceMismatch { .. })
        ));
        let mut extra = sample("x");
        extra.axes.insert(AxisId::Clutch, AxisOverride::default());
        assert!(matches!(
            extra.validate_for(&d),
            Err(StorageError::UnknownAxis {
                axis: AxisId::Clutch,
                ..
            })
        ));
    }

    #[test]
    fn toml_round_trip_preserves_tiny_floats() {
        let p = sample("tiny");
        let text = p.to_toml().unwrap();
        let back: Profile = toml::from_str(&text).unwrap();
        assert_eq!(back, p);
        assert_eq!(
            back.axes[&AxisId::Brake].smoothing,
            Some(Smoothing::Ema { alpha: 0.000_01 })
        );
    }

    #[test]
    fn create_load_and_list() {
        let (_d, s) = store();
        assert!(s.list(DEV).unwrap().is_empty());
        let slug = s.create(&sample("ACC GT3")).unwrap();
        assert_eq!(slug, "acc-gt3");
        let slug2 = s.create(&sample("acc gt3")).unwrap();
        assert_eq!(slug2, "acc-gt3-2");
        let l = s.load(DEV, &slug).unwrap();
        assert_eq!(l.profile, sample("ACC GT3").clone_with_times(&l.profile));
        assert!(!l.read_only);
        assert_eq!(l.migrated_from, None);
        assert!(l.original.contains("ACC GT3"));
        let names: Vec<_> = s.list(DEV).unwrap().into_iter().map(|e| e.slug).collect();
        assert_eq!(names, vec!["acc-gt3", "acc-gt3-2"]);
    }

    impl Profile {
        fn clone_with_times(mut self, other: &Profile) -> Profile {
            self.created = other.created;
            self.modified = other.modified;
            self
        }
    }

    #[test]
    fn hostile_device_ids_never_touch_the_disk() {
        let (_d, s) = store();
        for bad in ["C:escape", "..", "a/b"] {
            assert!(s.list(bad).is_err());
            assert!(s.load(bad, "x").is_err());
            assert!(s.delete(bad, "x").is_err());
            assert!(s.default_for(bad).is_err());
            assert!(s.create(&Profile::new("x", bad)).is_err());
        }
    }

    #[test]
    fn save_updates_modified_and_rejects_invalid() {
        let (_d, s) = store();
        let slug = s.create(&sample("p")).unwrap();
        let mut p = s.load(DEV, &slug).unwrap().profile;
        p.notes = "changed".into();
        s.save(&slug, &mut p).unwrap();
        assert_eq!(s.load(DEV, &slug).unwrap().profile.notes, "changed");
        p.axes.get_mut(&AxisId::Brake).unwrap().output =
            Some(openpedal_core::OutputRange { min: 0.0, max: 0.0 });
        let before = p.modified;
        assert!(s.save(&slug, &mut p).is_err());
        assert_eq!(p.modified, before, "modified restored on failure");
        assert_eq!(s.load(DEV, &slug).unwrap().profile.notes, "changed");
    }

    #[test]
    fn invalid_slugs_are_rejected() {
        let (_d, s) = store();
        assert!(matches!(
            s.load(DEV, "../x"),
            Err(StorageError::NotFound(_))
        ));
        assert!(matches!(
            s.load(DEV, "missing"),
            Err(StorageError::NotFound(_))
        ));
        assert!(s.load(DEV, DEFAULT_FILE).is_err());
        assert!(s.save("", &mut sample("x")).is_err());
    }

    #[test]
    fn corrupt_and_temp_files_in_listing() {
        let (d, s) = store();
        let dir = dir(&d);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("broken.toml"), "name = [").unwrap();
        fs::write(dir.join(".x.toml.1.2.tmp"), "junk").unwrap();
        fs::write(dir.join(".hidden.toml"), "junk").unwrap();
        fs::write(dir.join("Upper.toml"), "junk").unwrap();
        s.create(&sample("good")).unwrap();
        let list = s.list(DEV).unwrap();
        assert_eq!(list.len(), 2);
        let broken = list.iter().find(|e| e.slug == "broken").unwrap();
        assert!(matches!(broken.status, ProfileStatus::Corrupt(_)));
        assert!(matches!(
            s.load(DEV, "broken"),
            Err(StorageError::Parse { .. })
        ));
    }

    fn write_future(d: &tempfile::TempDir, extra: &str) -> String {
        let dir = dir(d);
        let mut text = sample("future").to_toml().unwrap();
        text = text.replace("schema_version = 1", "schema_version = 99");
        text.push_str(extra);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("future.toml"), &text).unwrap();
        text
    }

    #[test]
    fn newer_version_is_read_only() {
        let (d, s) = store();
        let text = write_future(&d, "\nfuture_field = true\n");
        let l = s.load(DEV, "future").unwrap();
        assert!(l.read_only);
        assert_eq!(l.original, text);
        let mut p = l.profile;
        assert!(matches!(
            s.save("future", &mut p),
            Err(StorageError::ReadOnly { .. })
        ));
        assert!(matches!(
            s.rename(DEV, "future", "x"),
            Err(StorageError::ReadOnly { .. })
        ));
        assert!(matches!(
            s.duplicate(DEV, "future", "copy"),
            Err(StorageError::ReadOnly { .. })
        ));
        assert_eq!(s.list(DEV).unwrap()[0].status, ProfileStatus::ReadOnly);
        // Export keeps the newer version's content byte-for-byte.
        let out = d.path().join("exported.toml");
        s.export(DEV, "future", &out).unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap(), text);
        assert!(matches!(
            s.import(&out, &[def()]),
            Err(StorageError::ReadOnly { .. })
        ));
    }

    #[test]
    fn unparseable_future_profile_is_read_only_not_corrupt() {
        // Review R23: a future curve kind must not be reported as corrupt.
        let (d, s) = store();
        let dir = dir(&d);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("future.toml"),
            "schema_version = 7\nname = \"From the future\"\ndevice = \"acme\"\n\
             created = \"2030-01-01T00:00:00Z\"\nmodified = \"2030-01-01T00:00:00Z\"\n\
             [axes.brake]\ncurve = { kind = \"bezier-3000\" }\n",
        )
        .unwrap();
        let list = s.list(DEV).unwrap();
        assert_eq!(list[0].status, ProfileStatus::ReadOnly);
        assert_eq!(list[0].name, "From the future");
        assert!(matches!(
            s.load(DEV, "future"),
            Err(StorageError::ReadOnly { found: 7, .. })
        ));
    }

    #[test]
    fn export_refuses_protected_destinations() {
        let (d, s) = store();
        let a = s.create(&sample("A")).unwrap();
        let inside = dir(&d).join("evil.toml");
        assert!(s.export(DEV, &a, &inside).is_err());
        let newer = d.path().join("newer.toml");
        fs::write(&newer, "schema_version = 50\n").unwrap();
        assert!(matches!(
            s.export(DEV, &a, &newer),
            Err(StorageError::ReadOnly { .. })
        ));
        assert_eq!(fs::read_to_string(&newer).unwrap(), "schema_version = 50\n");
    }

    #[test]
    fn missing_version_without_migration_is_an_error() {
        let (d, s) = store();
        let dir = dir(&d);
        fs::create_dir_all(&dir).unwrap();
        let text = sample("old")
            .to_toml()
            .unwrap()
            .replace("schema_version = 1\n", "");
        fs::write(dir.join("old.toml"), text).unwrap();
        assert!(matches!(
            s.load(DEV, "old"),
            Err(StorageError::Migration { from: 0, .. })
        ));
    }

    #[test]
    fn rename_moves_file_and_default() {
        let (_d, s) = store();
        let slug = s.create(&sample("First")).unwrap();
        s.set_default(DEV, Some(&slug)).unwrap();
        let new_slug = s.rename(DEV, &slug, "Second").unwrap();
        assert_eq!(new_slug, "second");
        assert!(s.load(DEV, &slug).is_err());
        assert_eq!(s.load(DEV, &new_slug).unwrap().profile.name, "Second");
        assert_eq!(s.default_for(DEV).unwrap().as_deref(), Some("second"));
        assert_eq!(s.rename(DEV, &new_slug, "SECOND").unwrap(), "second");
        assert_eq!(s.load(DEV, "second").unwrap().profile.name, "SECOND");
        assert!(s.rename(DEV, "second", "").is_err());
    }

    #[test]
    fn duplicate_and_delete() {
        let (_d, s) = store();
        let a = s.create(&sample("A")).unwrap();
        let b = s.duplicate(DEV, &a, "B").unwrap();
        let pb = s.load(DEV, &b).unwrap().profile;
        assert_eq!(pb.name, "B");
        assert_eq!(pb.axes, sample("A").axes);
        s.set_default(DEV, Some(&b)).unwrap();
        s.delete(DEV, &b).unwrap();
        assert_eq!(s.default_for(DEV).unwrap(), None);
        assert!(matches!(s.delete(DEV, &b), Err(StorageError::NotFound(_))));
    }

    #[test]
    fn export_import_round_trip_and_context_checks() {
        let (d, s) = store();
        let a = s.create(&sample("Share me")).unwrap();
        let file = d.path().join("out/shared.toml");
        s.export(DEV, &a, &file).unwrap();
        let (dev, slug) = s.import(&file, &[def()]).unwrap();
        assert_eq!(dev, DEV);
        assert_eq!(slug, "share-me-2");
        let imported = s.load(DEV, &slug).unwrap().profile;
        assert_eq!(imported.axes, sample("x").axes);
        assert_eq!(imported.name, "Share me (2)");
        assert!(matches!(
            s.import(&file, &[]),
            Err(StorageError::UnknownDevice(_))
        ));
        fs::write(&file, "schema_version = 1\nname = \"\"").unwrap();
        assert!(s.import(&file, &[def()]).is_err());
    }

    #[test]
    fn unparseable_future_profile_exports_byte_for_byte() {
        let (d, s) = store();
        let dir = s.paths.profiles_dir(DEV).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let text = "schema_version = 99\nname = \"Future\"\ndevice = \"acme\"\n\
                    [axes.brake]\ncurve = { type = \"neural\", layers = 3 }\n";
        fs::write(dir.join("future.toml"), text).unwrap();
        assert!(matches!(
            s.load(DEV, "future"),
            Err(StorageError::ReadOnly { .. })
        ));
        let out = d.path().join("out/future.toml");
        s.export(DEV, "future", &out).unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap(), text);
    }

    #[test]
    fn unique_name_appends_a_counter() {
        let taken = vec!["Rain".to_owned(), "rain (2)".to_owned()];
        assert_eq!(unique_name("Dry", &taken), "Dry");
        assert_eq!(unique_name("Rain", &taken), "Rain (3)");
        assert_eq!(unique_name("RAIN", &[]), "RAIN");
        assert_eq!(
            unique_name("Rain (2)", &["Rain (2)".to_owned()]),
            "Rain (2) (2)"
        );
    }

    #[test]
    fn defaults() {
        let (_d, s) = store();
        assert_eq!(s.default_for(DEV).unwrap(), None);
        assert!(matches!(
            s.set_default(DEV, Some("nope")),
            Err(StorageError::NotFound(_))
        ));
        let a = s.create(&sample("A")).unwrap();
        s.set_default(DEV, Some(&a)).unwrap();
        assert_eq!(s.default_for(DEV).unwrap(), Some(a.clone()));
        s.set_default(DEV, None).unwrap();
        s.set_default(DEV, None).unwrap();
        assert_eq!(s.default_for(DEV).unwrap(), None);
        s.set_default(DEV, Some(&a)).unwrap();
        fs::remove_file(s.file(DEV, &a).unwrap()).unwrap();
        assert_eq!(s.default_for(DEV).unwrap(), None);
    }

    #[test]
    fn refuse_newer_cases() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("f.toml");
        assert!(refuse_newer(&p, 1).is_ok(), "missing file");
        fs::write(&p, "garbage [").unwrap();
        assert!(refuse_newer(&p, 1).is_ok(), "unparseable file");
        fs::write(&p, "schema_version = 1").unwrap();
        assert!(refuse_newer(&p, 1).is_ok());
        fs::write(&p, "schema_version = 2").unwrap();
        assert!(refuse_newer(&p, 1).is_err());
    }
}
