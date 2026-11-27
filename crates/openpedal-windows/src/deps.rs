//! Detection of the third-party drivers OpenPedal relies on (ADR-0005/0008).

use std::path::{Path, PathBuf};

/// One "Programs and Features" entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UninstallEntry {
    /// Display name.
    pub name: String,
    /// Display version, if present.
    pub version: Option<String>,
    /// Install location, if present.
    pub location: Option<PathBuf>,
}

/// Source of uninstall entries (abstracted for tests).
pub trait UninstallSource {
    /// All entries from the machine (64- and 32-bit views).
    fn entries(&self) -> Vec<UninstallEntry>;
}

/// Reads the real registry (`HKLM\...\Uninstall` and its WOW6432Node twin).
#[derive(Debug, Clone, Copy, Default)]
pub struct RegistryUninstallSource;

impl UninstallSource for RegistryUninstallSource {
    fn entries(&self) -> Vec<UninstallEntry> {
        use winreg::RegKey;
        use winreg::enums::HKEY_LOCAL_MACHINE;
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let mut out = Vec::new();
        for root in [
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            let Ok(key) = hklm.open_subkey(root) else {
                continue;
            };
            for sub in key.enum_keys().flatten() {
                let Ok(k) = key.open_subkey(&sub) else {
                    continue;
                };
                let Ok(name) = k.get_value::<String, _>("DisplayName") else {
                    continue;
                };
                out.push(UninstallEntry {
                    name,
                    version: k.get_value::<String, _>("DisplayVersion").ok(),
                    location: k
                        .get_value::<String, _>("InstallLocation")
                        .ok()
                        .filter(|s| !s.trim().is_empty())
                        .map(PathBuf::from),
                });
            }
        }
        out
    }
}

/// Installation state of one dependency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepState {
    /// Installed (version if known).
    Installed {
        /// Version string.
        version: Option<String>,
    },
    /// Not found.
    Missing,
}

/// Status of all dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyStatus {
    /// vJoy driver.
    pub vjoy: DepState,
    /// HidHide driver.
    pub hidhide: DepState,
    /// Path to `HidHideCLI.exe`, if found.
    pub hidhide_cli: Option<PathBuf>,
    /// Path to `vJoyInterface.dll`, if found. Shared with the vJoy backend so
    /// detection and loading agree on custom install locations (review R44).
    pub vjoy_dll: Option<PathBuf>,
}

impl DependencyStatus {
    /// Whether everything the virtual backend needs is present.
    pub fn virtual_ready(&self) -> bool {
        matches!(self.vjoy, DepState::Installed { .. })
            && self.vjoy_dll.is_some()
            && matches!(self.hidhide, DepState::Installed { .. })
            && self.hidhide_cli.is_some()
    }
}

const DEFAULT_HIDHIDE_CLI: &str =
    r"C:\Program Files\Nefarius Software Solutions\HidHide\x64\HidHideCLI.exe";
const DEFAULT_VJOY_DLL: &str = r"C:\Program Files\vJoy\x64\vJoyInterface.dll";

fn find<'a>(entries: &'a [UninstallEntry], needle: &str) -> Option<&'a UninstallEntry> {
    entries
        .iter()
        .find(|e| e.name.to_ascii_lowercase().contains(needle))
}

/// Detects vJoy and HidHide.
///
/// `exists` checks file existence (injected for tests).
pub fn detect(source: &dyn UninstallSource, exists: &dyn Fn(&Path) -> bool) -> DependencyStatus {
    let entries = source.entries();
    let state = |e: Option<&UninstallEntry>| match e {
        Some(e) => DepState::Installed {
            version: e.version.clone(),
        },
        None => DepState::Missing,
    };
    let hh = find(&entries, "hidhide");
    let mut cli_candidates: Vec<PathBuf> = Vec::new();
    if let Some(loc) = hh.and_then(|e| e.location.as_ref()) {
        cli_candidates.push(loc.join("x64").join("HidHideCLI.exe"));
        cli_candidates.push(loc.join("HidHideCLI.exe"));
    }
    cli_candidates.push(PathBuf::from(DEFAULT_HIDHIDE_CLI));
    let vj = find(&entries, "vjoy");
    let mut dll_candidates: Vec<PathBuf> = Vec::new();
    if let Some(loc) = vj.and_then(|e| e.location.as_ref()) {
        dll_candidates.push(loc.join("x64").join("vJoyInterface.dll"));
        dll_candidates.push(loc.join("vJoyInterface.dll"));
    }
    dll_candidates.push(PathBuf::from(DEFAULT_VJOY_DLL));
    DependencyStatus {
        vjoy: state(vj),
        hidhide: state(hh),
        hidhide_cli: cli_candidates.into_iter().find(|p| exists(p)),
        vjoy_dll: dll_candidates.into_iter().find(|p| exists(p)),
    }
}

/// Detects dependencies on this machine.
pub fn detect_system() -> DependencyStatus {
    detect(&RegistryUninstallSource, &|p| p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Vec<UninstallEntry>);
    impl UninstallSource for Fake {
        fn entries(&self) -> Vec<UninstallEntry> {
            self.0.clone()
        }
    }

    fn entry(name: &str, version: Option<&str>, loc: Option<&str>) -> UninstallEntry {
        UninstallEntry {
            name: name.into(),
            version: version.map(Into::into),
            location: loc.map(PathBuf::from),
        }
    }

    #[test]
    fn nothing_installed() {
        let s = detect(&Fake(vec![entry("Steam", None, None)]), &|_| false);
        assert_eq!(s.vjoy, DepState::Missing);
        assert_eq!(s.hidhide, DepState::Missing);
        assert_eq!(s.hidhide_cli, None);
        assert!(!s.virtual_ready());
    }

    #[test]
    fn both_installed_with_cli_in_location() {
        let entries = vec![
            entry("vJoy Device Driver", Some("2.2.2.0"), None),
            entry("Nefarius HidHide", Some("1.5.230"), Some(r"D:\HH")),
        ];
        let s = detect(&Fake(entries), &|p| {
            p == Path::new(r"D:\HH\x64\HidHideCLI.exe") || p == Path::new(DEFAULT_VJOY_DLL)
        });
        assert_eq!(
            s.vjoy,
            DepState::Installed {
                version: Some("2.2.2.0".into())
            }
        );
        assert_eq!(
            s.hidhide_cli.as_deref(),
            Some(Path::new(r"D:\HH\x64\HidHideCLI.exe"))
        );
        assert!(s.virtual_ready());
    }

    #[test]
    fn cli_falls_back_to_default_path() {
        let entries = vec![entry("HidHide", None, None), entry("VJOY", None, None)];
        let s = detect(&Fake(entries), &|p| {
            p == Path::new(DEFAULT_HIDHIDE_CLI) || p == Path::new(DEFAULT_VJOY_DLL)
        });
        assert_eq!(
            s.hidhide_cli.as_deref(),
            Some(Path::new(DEFAULT_HIDHIDE_CLI))
        );
        assert!(s.virtual_ready());
    }

    #[test]
    fn vjoy_dll_found_in_custom_install_location() {
        let entries = vec![
            entry("vJoy Device Driver", Some("2.2.2.0"), Some(r"D:\vJoy")),
            entry("HidHide", None, None),
        ];
        let s = detect(&Fake(entries), &|p| {
            p == Path::new(r"D:\vJoy\x64\vJoyInterface.dll") || p == Path::new(DEFAULT_HIDHIDE_CLI)
        });
        assert_eq!(
            s.vjoy_dll.as_deref(),
            Some(Path::new(r"D:\vJoy\x64\vJoyInterface.dll"))
        );
        assert!(s.virtual_ready());
    }

    #[test]
    fn vjoy_registered_but_dll_missing_is_not_ready() {
        let entries = vec![entry("vJoy", None, None), entry("HidHide", None, None)];
        let s = detect(&Fake(entries), &|p| p == Path::new(DEFAULT_HIDHIDE_CLI));
        assert!(matches!(s.vjoy, DepState::Installed { .. }));
        assert_eq!(s.vjoy_dll, None);
        assert!(!s.virtual_ready());
    }

    #[test]
    fn installed_but_cli_missing_is_not_ready() {
        let entries = vec![entry("HidHide", None, None), entry("vJoy", None, None)];
        let s = detect(&Fake(entries), &|_| false);
        assert!(!s.virtual_ready());
    }

    #[test]
    fn real_registry_is_readable() {
        // Must not panic on any machine.
        let _ = detect_system();
    }
}
