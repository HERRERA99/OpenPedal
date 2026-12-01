//! # openpedal-windows
//!
//! Everything OpenPedal needs from Windows beyond HID:
//!
//! * [`SingleInstance`] – machine-wide named mutex (one hardware owner).
//! * [`hidhide`] – driving `HidHideCLI.exe` and converting device paths.
//! * [`deps`] – detecting vJoy and HidHide installations.
//! * [`autostart`] – the "start with Windows" registry value.
//! * [`installer`] – downloading, verifying and running the official driver
//!   installers (ADR-0014).
//! * [`hotkeys`] – system-wide keyboard shortcuts.
//! * [`processes`] – names of the running programs (per-game profiles).
//! * [`open_url`] – opening official download pages in the browser.
//!
//! Decision logic is pure and unit-tested; OS calls sit behind small traits
//! so tests never touch the real registry or run external programs.

pub mod autostart;
pub mod deps;
pub mod hidhide;
pub mod hotkeys;
pub mod installer;
mod instance;
pub mod processes;
pub mod update;

pub use instance::{HARDWARE_OWNER_MUTEX, SingleInstance};

/// Official vJoy release page (BrunnerInnovation fork, ADR-0005).
pub const VJOY_RELEASES_URL: &str = "https://github.com/BrunnerInnovation/vJoy/releases";
/// Official HidHide release page.
pub const HIDHIDE_RELEASES_URL: &str = "https://github.com/nefarius/HidHide/releases";

/// Errors from Windows integration.
#[derive(Debug, thiserror::Error)]
pub enum WindowsError {
    /// Registry or file-system error.
    #[error("{context}: {source}")]
    Io {
        /// What we were doing.
        context: String,
        /// Cause.
        source: std::io::Error,
    },
    /// An external tool failed.
    #[error("{tool} failed (exit code {code:?}): {stderr}")]
    Tool {
        /// Tool name.
        tool: &'static str,
        /// Exit code, if any.
        code: Option<i32>,
        /// Captured stderr.
        stderr: String,
    },
    /// A required tool is not installed.
    #[error("{0} is not installed")]
    NotInstalled(&'static str),
    /// The system is configured in a way OpenPedal cannot work with.
    #[error("{0}")]
    Unsupported(String),
    /// A URL was refused (only https is allowed).
    #[error("refusing to open non-https URL: {0}")]
    BadUrl(String),
}

/// Opens an `https://` URL in the default browser.
pub fn open_url(url: &str) -> Result<(), WindowsError> {
    if !url.starts_with("https://") || url.contains(['"', '\n', '\r', ' ']) {
        return Err(WindowsError::BadUrl(url.to_owned()));
    }
    std::process::Command::new("explorer.exe")
        .arg(url)
        .spawn()
        .map(drop)
        .map_err(|source| WindowsError::Io {
            context: "opening browser".into(),
            source,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_url_rejects_unsafe_urls() {
        for bad in [
            "http://example.com",
            "file:///C:/x",
            "https://a b",
            "https://x\"&calc",
            "javascript:alert(1)",
        ] {
            assert!(
                matches!(open_url(bad), Err(WindowsError::BadUrl(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn official_urls_are_https() {
        assert!(VJOY_RELEASES_URL.starts_with("https://github.com/"));
        assert!(HIDHIDE_RELEASES_URL.starts_with("https://github.com/"));
    }
}
