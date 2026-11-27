//! Command-line options of the desktop app.

use std::path::PathBuf;

use anyhow::{Result, bail};

/// Parsed options.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// Use a simulated pedal set instead of real HID devices.
    pub simulate: bool,
    /// Start minimized (used by the autostart entry).
    pub minimized: bool,
    /// Store everything under this directory (testing, demos).
    pub data_dir: Option<PathBuf>,
    /// Capture every page as PNG into this directory, then quit.
    pub screenshot: Option<PathBuf>,
}

impl Options {
    /// Parses arguments (without the program name).
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut o = Options::default();
        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--simulate" => o.simulate = true,
                "--minimized" => o.minimized = true,
                "--data-dir" => match it.next() {
                    Some(d) => o.data_dir = Some(PathBuf::from(d)),
                    None => bail!("--data-dir needs a directory"),
                },
                "--screenshot" => match it.next() {
                    Some(d) => o.screenshot = Some(PathBuf::from(d)),
                    None => bail!("--screenshot needs a directory"),
                },
                other => bail!(
                    "unknown option `{other}` (expected --simulate, --minimized, --data-dir DIR)"
                ),
            }
        }
        Ok(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(a: &[&str]) -> Result<Options> {
        Options::parse(a.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn parses_flags() {
        assert_eq!(parse(&[]).unwrap(), Options::default());
        let o = parse(&["--simulate", "--minimized", "--data-dir", "X"]).unwrap();
        assert!(o.simulate && o.minimized);
        assert_eq!(o.data_dir, Some(PathBuf::from("X")));
        let o = parse(&["--screenshot", "S"]).unwrap();
        assert_eq!(o.screenshot, Some(PathBuf::from("S")));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(&["--data-dir"]).is_err());
        assert!(parse(&["--screenshot"]).is_err());
        assert!(parse(&["--bogus"]).is_err());
    }
}
