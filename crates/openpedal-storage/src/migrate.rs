//! Versioned schema migrations for TOML documents.
//!
//! A migration upgrades a document from version `n` to `n + 1`. A chain is a
//! slice of migrations indexed by their starting version.

use crate::error::StorageError;

/// One migration step.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    /// Version this step upgrades from.
    pub from: u32,
    /// The transformation; must set nothing but content (the version field is
    /// updated by [`migrate`]).
    pub apply: fn(toml::Table) -> Result<toml::Table, String>,
}

/// Outcome of [`migrate`].
#[derive(Debug, Clone, PartialEq)]
pub enum MigrationOutcome {
    /// Already at `current`.
    UpToDate(toml::Table),
    /// Upgraded from an older version.
    Migrated {
        /// Upgraded document.
        table: toml::Table,
        /// Original version.
        from: u32,
    },
    /// Written by a newer version than `current`.
    Newer {
        /// Document as read.
        table: toml::Table,
        /// Version found.
        found: u32,
    },
}

/// Reads `schema_version` (missing or invalid counts as 0).
pub fn version_of(table: &toml::Table) -> u32 {
    table
        .get("schema_version")
        .and_then(toml::Value::as_integer)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0)
}

/// Brings `table` up to `current` using `chain`.
pub fn migrate(
    mut table: toml::Table,
    current: u32,
    chain: &[Migration],
) -> Result<MigrationOutcome, StorageError> {
    let found = version_of(&table);
    if found == current {
        return Ok(MigrationOutcome::UpToDate(table));
    }
    if found > current {
        return Ok(MigrationOutcome::Newer { table, found });
    }
    let mut v = found;
    while v < current {
        let step = chain
            .iter()
            .find(|m| m.from == v)
            .ok_or_else(|| StorageError::Migration {
                from: v,
                reason: "no migration available".into(),
            })?;
        table =
            (step.apply)(table).map_err(|reason| StorageError::Migration { from: v, reason })?;
        v += 1;
        table.insert("schema_version".into(), toml::Value::Integer(i64::from(v)));
    }
    Ok(MigrationOutcome::Migrated { table, from: found })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> toml::Table {
        s.parse().unwrap()
    }

    fn rename_title(mut t: toml::Table) -> Result<toml::Table, String> {
        let v = t.remove("title").ok_or("missing title")?;
        t.insert("name".into(), v);
        Ok(t)
    }

    fn add_notes(mut t: toml::Table) -> Result<toml::Table, String> {
        t.entry("notes").or_insert_with(|| "".into());
        Ok(t)
    }

    const CHAIN: &[Migration] = &[
        Migration {
            from: 0,
            apply: rename_title,
        },
        Migration {
            from: 1,
            apply: add_notes,
        },
    ];

    #[test]
    fn version_of_cases() {
        assert_eq!(version_of(&t("schema_version = 3")), 3);
        assert_eq!(version_of(&t("x = 1")), 0);
        assert_eq!(version_of(&t("schema_version = -1")), 0);
        assert_eq!(version_of(&t("schema_version = \"1\"")), 0);
    }

    #[test]
    fn up_to_date() {
        let r = migrate(t("schema_version = 2"), 2, CHAIN).unwrap();
        assert!(matches!(r, MigrationOutcome::UpToDate(_)));
    }

    #[test]
    fn multi_step_chain() {
        let r = migrate(t("title = \"x\""), 2, CHAIN).unwrap();
        let MigrationOutcome::Migrated { table, from } = r else {
            panic!("expected migration")
        };
        assert_eq!(from, 0);
        assert_eq!(version_of(&table), 2);
        assert_eq!(table["name"].as_str(), Some("x"));
        assert_eq!(table["notes"].as_str(), Some(""));
        assert!(!table.contains_key("title"));
    }

    #[test]
    fn newer_is_reported() {
        let r = migrate(t("schema_version = 9"), 2, CHAIN).unwrap();
        assert!(matches!(r, MigrationOutcome::Newer { found: 9, .. }));
    }

    #[test]
    fn missing_step_and_failing_step() {
        assert!(matches!(
            migrate(t("schema_version = 1"), 3, CHAIN),
            Err(StorageError::Migration { from: 2, .. })
        ));
        assert!(matches!(
            migrate(t("x = 1"), 1, CHAIN),
            Err(StorageError::Migration { from: 0, .. })
        ));
    }
}
