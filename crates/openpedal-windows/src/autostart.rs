//! "Start with Windows" via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

use std::path::Path;

use crate::WindowsError;

/// Registry value name used by OpenPedal.
pub const VALUE_NAME: &str = "OpenPedal";
/// Argument added to the autostart command line.
pub const MINIMIZED_ARG: &str = "--minimized";

/// Minimal access to the `Run` key (abstracted for tests).
pub trait RunKey {
    /// Reads a value.
    fn get(&self, name: &str) -> Option<String>;
    /// Writes a value.
    fn set(&self, name: &str, value: &str) -> Result<(), WindowsError>;
    /// Deletes a value (no error if missing).
    fn delete(&self, name: &str) -> Result<(), WindowsError>;
}

/// The real per-user `Run` key.
#[derive(Debug, Clone, Copy, Default)]
pub struct UserRunKey;

const RUN_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn io(context: &str, source: std::io::Error) -> WindowsError {
    WindowsError::Io {
        context: context.into(),
        source,
    }
}

impl RunKey for UserRunKey {
    fn get(&self, name: &str) -> Option<String> {
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        hkcu.open_subkey(RUN_PATH).ok()?.get_value(name).ok()
    }
    fn set(&self, name: &str, value: &str) -> Result<(), WindowsError> {
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(RUN_PATH)
            .map_err(|e| io("opening Run key", e))?;
        key.set_value(name, &value)
            .map_err(|e| io("writing Run value", e))
    }
    fn delete(&self, name: &str) -> Result<(), WindowsError> {
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let Ok(key) = hkcu.open_subkey_with_flags(RUN_PATH, winreg::enums::KEY_SET_VALUE) else {
            return Ok(());
        };
        match key.delete_value(name) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io("deleting Run value", e)),
        }
    }
}

/// The command line stored in the registry for `exe`.
pub fn command_line(exe: &Path) -> String {
    format!("\"{}\" {MINIMIZED_ARG}", exe.display())
}

/// Whether autostart currently points at `exe`.
pub fn is_enabled(key: &dyn RunKey, exe: &Path) -> bool {
    key.get(VALUE_NAME)
        .is_some_and(|v| v.eq_ignore_ascii_case(&command_line(exe)))
}

/// Enables or disables autostart for `exe`.
pub fn set_enabled(key: &dyn RunKey, exe: &Path, enabled: bool) -> Result<(), WindowsError> {
    if enabled {
        key.set(VALUE_NAME, &command_line(exe))
    } else {
        key.delete(VALUE_NAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Fake(RefCell<HashMap<String, String>>);
    impl RunKey for Fake {
        fn get(&self, name: &str) -> Option<String> {
            self.0.borrow().get(name).cloned()
        }
        fn set(&self, name: &str, value: &str) -> Result<(), WindowsError> {
            self.0.borrow_mut().insert(name.into(), value.into());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<(), WindowsError> {
            self.0.borrow_mut().remove(name);
            Ok(())
        }
    }

    #[test]
    fn command_line_quotes_path() {
        assert_eq!(
            command_line(Path::new(r"C:\Program Files\OpenPedal\openpedal-app.exe")),
            r#""C:\Program Files\OpenPedal\openpedal-app.exe" --minimized"#
        );
    }

    #[test]
    fn enable_disable_cycle() {
        let k = Fake::default();
        let exe = Path::new(r"C:\x\openpedal-app.exe");
        assert!(!is_enabled(&k, exe));
        set_enabled(&k, exe, true).unwrap();
        assert!(is_enabled(&k, exe));
        assert!(
            !is_enabled(&k, Path::new(r"C:\other.exe")),
            "points elsewhere"
        );
        set_enabled(&k, exe, false).unwrap();
        assert!(!is_enabled(&k, exe));
        set_enabled(&k, exe, false).unwrap();
    }

    #[test]
    fn real_key_read_does_not_fail() {
        // Read-only probe of the real registry; never writes.
        let _ = UserRunKey.get("OpenPedal-Nonexistent-Test-Value");
    }
}
