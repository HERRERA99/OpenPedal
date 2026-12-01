//! A minimal ZIP writer for the diagnostics archive (`docs/development.md`,
//! "Diagnostics"): DEFLATE-compressed entries with UTF-8 names, built in
//! memory. Enough for a few small text files; no ZIP64, so the archive and
//! every entry must stay under 4 GB (the caller caps sizes far below that).

use crate::error::StorageError;

const LOCAL_HEADER: u32 = 0x0403_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const END_OF_CENTRAL_DIR: u32 = 0x0605_4b50;
/// Version 2.0: DEFLATE.
const VERSION: u16 = 20;
/// General-purpose flag bit 11: names are UTF-8.
const UTF8_NAMES: u16 = 1 << 11;
const DEFLATE: u16 = 8;

struct Entry {
    name: String,
    crc: u32,
    size: u32,
    compressed: u32,
    offset: u32,
}

/// `(year, month, day, hour, minute, second)` in UTC of a Unix time, for
/// [`ZipWriter::new`].
pub fn utc_stamp(unix_secs: u64) -> (u16, u8, u8, u8, u8, u8) {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (
        year.clamp(1980, 2107) as u16,
        month as u8,
        day as u8,
        (rem / 3600) as u8,
        (rem / 60 % 60) as u8,
        (rem % 60) as u8,
    )
}

/// Builds a ZIP archive in memory.
#[derive(Default)]
pub struct ZipWriter {
    out: Vec<u8>,
    entries: Vec<Entry>,
    /// DOS time and date stamped on every entry.
    dos_time: u16,
    dos_date: u16,
}

fn too_big() -> StorageError {
    StorageError::InvalidProfile("archive too large".into())
}

impl ZipWriter {
    /// An empty archive whose entries carry the given local time
    /// (`year, month, day, hour, minute, second`).
    pub fn new(stamp: (u16, u8, u8, u8, u8, u8)) -> Self {
        let (y, mo, d, h, mi, s) = stamp;
        Self {
            out: Vec::new(),
            entries: Vec::new(),
            dos_time: (u16::from(h) << 11) | (u16::from(mi) << 5) | u16::from(s / 2),
            dos_date: (y.saturating_sub(1980) << 9) | (u16::from(mo) << 5) | u16::from(d),
        }
    }

    /// Adds a file. Later files with the same name are kept as well.
    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<(), StorageError> {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let size = u32::try_from(data.len()).map_err(|_| too_big())?;
        let compressed = u32::try_from(packed.len()).map_err(|_| too_big())?;
        let offset = u32::try_from(self.out.len()).map_err(|_| too_big())?;
        let name_len = u16::try_from(name.len()).map_err(|_| too_big())?;
        let crc = crc32fast::hash(data);
        let o = &mut self.out;
        o.extend_from_slice(&LOCAL_HEADER.to_le_bytes());
        o.extend_from_slice(&VERSION.to_le_bytes());
        o.extend_from_slice(&UTF8_NAMES.to_le_bytes());
        o.extend_from_slice(&DEFLATE.to_le_bytes());
        o.extend_from_slice(&self.dos_time.to_le_bytes());
        o.extend_from_slice(&self.dos_date.to_le_bytes());
        o.extend_from_slice(&crc.to_le_bytes());
        o.extend_from_slice(&compressed.to_le_bytes());
        o.extend_from_slice(&size.to_le_bytes());
        o.extend_from_slice(&name_len.to_le_bytes());
        o.extend_from_slice(&0u16.to_le_bytes()); // extra field length
        o.extend_from_slice(name.as_bytes());
        o.extend_from_slice(&packed);
        self.entries.push(Entry {
            name: name.to_owned(),
            crc,
            size,
            compressed,
            offset,
        });
        Ok(())
    }

    /// The finished archive.
    pub fn finish(mut self) -> Result<Vec<u8>, StorageError> {
        let start = u32::try_from(self.out.len()).map_err(|_| too_big())?;
        let count = u16::try_from(self.entries.len()).map_err(|_| too_big())?;
        for e in &self.entries {
            let o = &mut self.out;
            o.extend_from_slice(&CENTRAL_HEADER.to_le_bytes());
            o.extend_from_slice(&VERSION.to_le_bytes()); // made by
            o.extend_from_slice(&VERSION.to_le_bytes()); // needed
            o.extend_from_slice(&UTF8_NAMES.to_le_bytes());
            o.extend_from_slice(&DEFLATE.to_le_bytes());
            o.extend_from_slice(&self.dos_time.to_le_bytes());
            o.extend_from_slice(&self.dos_date.to_le_bytes());
            o.extend_from_slice(&e.crc.to_le_bytes());
            o.extend_from_slice(&e.compressed.to_le_bytes());
            o.extend_from_slice(&e.size.to_le_bytes());
            o.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
            o.extend_from_slice(&[0; 2]); // extra length
            o.extend_from_slice(&[0; 2]); // comment length
            o.extend_from_slice(&[0; 2]); // disk number
            o.extend_from_slice(&[0; 2]); // internal attributes
            o.extend_from_slice(&[0; 4]); // external attributes
            o.extend_from_slice(&e.offset.to_le_bytes());
            o.extend_from_slice(e.name.as_bytes());
        }
        let size = u32::try_from(self.out.len()).map_err(|_| too_big())? - start;
        let o = &mut self.out;
        o.extend_from_slice(&END_OF_CENTRAL_DIR.to_le_bytes());
        o.extend_from_slice(&[0; 4]); // disk numbers
        o.extend_from_slice(&count.to_le_bytes());
        o.extend_from_slice(&count.to_le_bytes());
        o.extend_from_slice(&size.to_le_bytes());
        o.extend_from_slice(&start.to_le_bytes());
        o.extend_from_slice(&[0; 2]); // comment length
        Ok(self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_at(b: &[u8], i: usize) -> u16 {
        u16::from_le_bytes([b[i], b[i + 1]])
    }
    fn u32_at(b: &[u8], i: usize) -> u32 {
        u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
    }

    /// Reads an archive back through its central directory, as unzip does.
    fn read(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
        let end = zip.len() - 22;
        assert_eq!(u32_at(zip, end), END_OF_CENTRAL_DIR);
        let count = u16_at(zip, end + 10) as usize;
        let mut at = u32_at(zip, end + 16) as usize;
        let mut out = Vec::new();
        for _ in 0..count {
            assert_eq!(u32_at(zip, at), CENTRAL_HEADER);
            assert_eq!(u16_at(zip, at + 8), UTF8_NAMES);
            let crc = u32_at(zip, at + 16);
            let csize = u32_at(zip, at + 20) as usize;
            let size = u32_at(zip, at + 24) as usize;
            let nlen = u16_at(zip, at + 28) as usize;
            let offset = u32_at(zip, at + 42) as usize;
            let name = String::from_utf8(zip[at + 46..at + 46 + nlen].to_vec()).unwrap();
            assert_eq!(u32_at(zip, offset), LOCAL_HEADER);
            let data_at = offset + 30 + u16_at(zip, offset + 26) as usize;
            let data =
                miniz_oxide::inflate::decompress_to_vec(&zip[data_at..data_at + csize]).unwrap();
            assert_eq!(data.len(), size);
            assert_eq!(crc32fast::hash(&data), crc, "{name}");
            out.push((name, data));
            at += 46 + nlen;
        }
        out
    }

    #[test]
    fn archive_round_trips() {
        let mut z = ZipWriter::new((2026, 12, 1, 13, 45, 30));
        z.add("diagnostics.txt", b"OpenPedal 0.4.0\n").unwrap();
        let log = "línea de log\n".repeat(5000);
        z.add("logs/openpedal.log", log.as_bytes()).unwrap();
        z.add("empty.txt", b"").unwrap();
        let bytes = z.finish().unwrap();
        assert!(bytes.len() < log.len() / 10, "compressed");
        let files = read(&bytes);
        assert_eq!(files.len(), 3);
        assert_eq!(
            files[0],
            ("diagnostics.txt".into(), b"OpenPedal 0.4.0\n".to_vec())
        );
        assert_eq!(files[1].0, "logs/openpedal.log");
        assert_eq!(files[1].1, log.as_bytes());
        assert!(files[2].1.is_empty());
        // 2026-12-01 13:45:30 in DOS format.
        assert_eq!(u16_at(&bytes, 10), (13 << 11) | (45 << 5) | 15);
        assert_eq!(u16_at(&bytes, 12), (46 << 9) | (12 << 5) | 1);
    }

    #[test]
    fn utc_stamps() {
        assert_eq!(
            utc_stamp(0),
            (1980, 1, 1, 0, 0, 0),
            "clamped to the DOS epoch"
        );
        // 2026-12-01 13:45:30 UTC
        assert_eq!(utc_stamp(1_796_132_730), (2026, 12, 1, 13, 45, 30));
        // 2024-02-29 (leap day) 23:59:59 UTC
        assert_eq!(utc_stamp(1_709_251_199), (2024, 2, 29, 23, 59, 59));
    }

    #[test]
    fn empty_archive_is_valid() {
        let bytes = ZipWriter::new((2026, 1, 1, 0, 0, 0)).finish().unwrap();
        assert_eq!(bytes.len(), 22);
        assert!(read(&bytes).is_empty());
    }
}
