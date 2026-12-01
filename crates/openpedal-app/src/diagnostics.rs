//! The diagnostics archive (Settings → Save diagnostics): one ZIP to attach
//! to a bug report, with the report, the settings, the latest logs and the
//! device definitions the user created. It is only written where the user
//! chooses; OpenPedal never sends it anywhere (PRIVACY.md).

use std::path::Path;
use std::time::SystemTime;

use openpedal_storage::StorageError;
use openpedal_storage::zip::{ZipWriter, utc_stamp};

/// Newest log files included.
pub const MAX_LOG_FILES: usize = 4;
/// Bytes kept from the end of each log file.
pub const MAX_LOG_BYTES: usize = 2 * 1024 * 1024;
/// Largest device definition file included.
const MAX_DEFINITION_BYTES: u64 = 256 * 1024;

/// A file to put in the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Path inside the archive.
    pub name: String,
    /// Contents.
    pub data: Vec<u8>,
}

/// The last `max` bytes, starting at a line boundary when possible.
pub fn tail(data: &[u8], max: usize) -> &[u8] {
    if data.len() <= max {
        return data;
    }
    let cut = &data[data.len() - max..];
    match cut.iter().position(|&b| b == b'\n') {
        Some(i) if i + 1 < cut.len() => &cut[i + 1..],
        _ => cut,
    }
}

/// The newest [`MAX_LOG_FILES`] files of a log folder, each cut to its last
/// [`MAX_LOG_BYTES`], as `logs/<name>`.
pub fn collect_logs(dir: &Path) -> Vec<Part> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(SystemTime, std::path::PathBuf)> = rd
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files
        .into_iter()
        .take(MAX_LOG_FILES)
        .filter_map(|(_, p)| {
            let data = std::fs::read(&p).ok()?;
            Some(Part {
                name: format!("logs/{}", p.file_name()?.to_string_lossy()),
                data: tail(&data, MAX_LOG_BYTES).to_vec(),
            })
        })
        .collect()
}

/// The `.toml` device definitions the user created (pedal setup), as
/// `devices/<name>`.
pub fn collect_definitions(dir: &Path) -> Vec<Part> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Part> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.len() <= MAX_DEFINITION_BYTES))
        .filter_map(|p| {
            Some(Part {
                name: format!("devices/{}", p.file_name()?.to_string_lossy()),
                data: std::fs::read(&p).ok()?,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Builds the archive: `diagnostics.txt` first, then the other parts.
pub fn build(report: &str, parts: &[Part], now: SystemTime) -> Result<Vec<u8>, StorageError> {
    let secs = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut z = ZipWriter::new(utc_stamp(secs));
    z.add("diagnostics.txt", report.as_bytes())?;
    for p in parts {
        z.add(&p.name, &p.data)?;
    }
    z.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_keeps_whole_lines() {
        assert_eq!(tail(b"abc", 10), b"abc");
        assert_eq!(tail(b"one\ntwo\nthree\n", 9), b"three\n");
        assert_eq!(tail(b"xxxxxxxxxx", 4), b"xxxx", "no line break: raw cut");
    }

    #[test]
    fn collects_newest_logs_and_user_definitions() {
        let d = tempfile::tempdir().unwrap();
        let logs = d.path().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        for i in 0..6 {
            let f = logs.join(format!("openpedal.log.2026-11-0{i}"));
            std::fs::write(&f, format!("day {i}\n")).unwrap();
            let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000 + i);
            std::fs::File::options()
                .write(true)
                .open(&f)
                .unwrap()
                .set_modified(t)
                .unwrap();
        }
        let parts = collect_logs(&logs);
        let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "logs/openpedal.log.2026-11-05",
                "logs/openpedal.log.2026-11-04",
                "logs/openpedal.log.2026-11-03",
                "logs/openpedal.log.2026-11-02"
            ]
        );
        assert_eq!(parts[0].data, b"day 5\n");
        assert!(collect_logs(&d.path().join("missing")).is_empty());

        let devs = d.path().join("devices");
        std::fs::create_dir_all(&devs).unwrap();
        std::fs::write(devs.join("custom-1234-5678.toml"), "id = 'x'").unwrap();
        std::fs::write(devs.join("notes.txt"), "ignored").unwrap();
        let defs = collect_definitions(&devs);
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].name, "devices/custom-1234-5678.toml");
    }

    #[test]
    fn archive_starts_with_the_report() {
        let parts = [Part {
            name: "settings.toml".into(),
            data: b"theme = \"dark\"".to_vec(),
        }];
        let zip = build("OpenPedal 0.4.0", &parts, SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(&zip[..4], b"PK\x03\x04");
        assert_eq!(&zip[30..45], b"diagnostics.txt");
        let pos = |needle: &[u8]| zip.windows(needle.len()).position(|w| w == needle);
        assert!(pos(b"settings.toml").is_some());
        assert_eq!(&zip[zip.len() - 22..zip.len() - 18], b"PK\x05\x06");
    }
}
