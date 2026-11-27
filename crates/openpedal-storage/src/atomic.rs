//! Crash-safe file writes.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::StorageError;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Suffix of temporary files. Leftovers from a crash are ignored by readers.
pub const TMP_SUFFIX: &str = ".tmp";

/// Writes `bytes` to `path` atomically.
///
/// The data goes to a unique temporary file in the same directory first. It
/// is flushed to disk (`sync_all`) and then renamed over the destination, so
/// readers see either the old file or the new one, never a partial write.
/// Parent directories are created if needed.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|e| StorageError::io(dir, e))?;
    let tmp = tmp_path(path);
    let result = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(StorageError::io(path, e));
    }
    Ok(())
}

fn tmp_path(path: &Path) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".{name}.{}.{n}{TMP_SUFFIX}", std::process::id()))
}

/// Reads a file to a string, mapping errors to [`StorageError`].
pub fn read_to_string(path: &Path) -> Result<String, StorageError> {
    fs::read_to_string(path).map_err(|e| StorageError::io(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_replaces() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub/dir/file.toml");
        write_atomic(&p, b"one").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "one");
        write_atomic(&p, b"two").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "two");
    }

    #[test]
    fn leaves_no_temp_files() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("f.toml");
        for i in 0..5 {
            write_atomic(&p, format!("{i}").as_bytes()).unwrap();
        }
        let names: Vec<_> = fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["f.toml"]);
    }

    #[test]
    fn failure_cleans_up_and_keeps_original() {
        let d = tempfile::tempdir().unwrap();
        // Destination is a directory: rename must fail.
        let p = d.path().join("target");
        fs::create_dir(&p).unwrap();
        fs::write(p.join("keep"), "x").unwrap();
        assert!(matches!(
            write_atomic(&p, b"data"),
            Err(StorageError::Io { .. })
        ));
        assert!(p.join("keep").exists());
        let leftovers = fs::read_dir(d.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .ends_with(TMP_SUFFIX)
            })
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn tmp_paths_are_unique_and_hidden() {
        let a = tmp_path(Path::new("x/p.toml"));
        let b = tmp_path(Path::new("x/p.toml"));
        assert_ne!(a, b);
        let name = a.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with(".p.toml."));
        assert!(name.ends_with(TMP_SUFFIX));
    }

    #[test]
    fn read_missing_is_io_error() {
        assert!(matches!(
            read_to_string(Path::new("Z:/nope/nope.toml")),
            Err(StorageError::Io { .. })
        ));
    }
}
