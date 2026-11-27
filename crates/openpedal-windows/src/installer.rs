//! In-app installation of vJoy and HidHide (ADR-0014, refining ADR-0008).
//!
//! Flow for one driver, started only by an explicit click after a consent
//! dialog:
//!
//! 1. **Download** the official installer from its GitHub release
//!    ([`DriverPackage::url`], HTTPS only), up to the pinned size.
//! 2. **Verify** the exact size and SHA-256 against the pinned values, and the
//!    Authenticode signature (status `Valid`, signer common name pinned).
//! 3. **Run** the official installer wizard elevated (UAC) and wait for it.
//!    The user reads and accepts the driver's license in that wizard.
//!
//! OpenPedal itself never runs elevated, and nothing runs if any check fails.
//! Pure parts (hashing, signature-output parsing, decisions) are unit-tested.
//! The network and process parts sit behind [`Fetcher`] and [`Shell`].

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::WindowsError;

/// A pinned official driver installer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DriverPackage {
    /// Display name.
    pub name: &'static str,
    /// Version installed by this package.
    pub version: &'static str,
    /// Official download URL (GitHub release asset).
    pub url: &'static str,
    /// File name to save as.
    pub file_name: &'static str,
    /// Exact size in bytes.
    pub size: u64,
    /// Lower-case hex SHA-256.
    pub sha256: &'static str,
    /// Expected `CN=` of the Authenticode signer.
    pub signer_cn: &'static str,
    /// The driver may need a restart before it works.
    pub may_need_restart: bool,
}

/// HidHide 1.5.230, pinned on 2026-11-27 (signature checked: Valid, issued by
/// DigiCert Trusted G4 Code Signing RSA4096 SHA384 2021 CA1).
pub const HIDHIDE: DriverPackage = DriverPackage {
    name: "HidHide",
    version: "1.5.230",
    url: "https://github.com/nefarius/HidHide/releases/download/v1.5.230.0/HidHide_1.5.230_x64.exe",
    file_name: "HidHide_1.5.230_x64.exe",
    size: 8_078_016,
    sha256: "f4bbbcb82e6258641b887c74bc81c4c5f66e4aa811808dfc304347687b7605f6",
    signer_cn: "Nefarius Software Solutions e.U.",
    may_need_restart: true,
};

/// vJoy 2.2.2.0 for Windows 10/11, pinned on 2026-11-27 (signature checked:
/// Valid, issued by Entrust Extended Validation Code Signing CA - EVCS2).
pub const VJOY: DriverPackage = DriverPackage {
    name: "vJoy",
    version: "2.2.2.0",
    url: "https://github.com/BrunnerInnovation/vJoy/releases/download/v2.2.2.0/vJoySetup_v2.2.2.0_Win10_Win11.exe",
    file_name: "vJoySetup_v2.2.2.0_Win10_Win11.exe",
    size: 5_302_312,
    sha256: "ef569a3105cd301b89580f18f60c66b339e95296acf2c0dfcaf4b4bbf8ab68fe",
    signer_cn: "Brunner Elektronik AG",
    may_need_restart: false,
};

/// Progress of an installation, reported to the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallStep {
    /// Downloading: bytes received so far, of the total.
    Downloading {
        /// Bytes received.
        done: u64,
        /// Expected total.
        total: u64,
    },
    /// Checking size, SHA-256 and signature.
    Verifying,
    /// The official installer is running (after the UAC prompt).
    Installing,
}

/// Result of a finished installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOutcome {
    /// The installer reported success.
    Installed,
    /// The installer succeeded and asked for a restart (exit code 3010).
    RestartRequired,
}

/// Installation errors. Each says what happened in user terms.
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    /// Download failed.
    #[error("download failed: {0}")]
    Download(String),
    /// The file does not match the pinned size or hash.
    #[error(
        "the downloaded file does not match the expected {what} (expected {expected}, got {got}); it was deleted"
    )]
    Mismatch {
        /// `size` or `SHA-256`.
        what: &'static str,
        /// Pinned value.
        expected: String,
        /// Observed value.
        got: String,
    },
    /// The signature is missing, invalid, or from another publisher.
    #[error(
        "the installer's digital signature is not valid for {expected} ({found}); it was deleted"
    )]
    Signature {
        /// Expected signer.
        expected: &'static str,
        /// What was found.
        found: String,
    },
    /// The user cancelled the administrator prompt.
    #[error("installation cancelled at the administrator prompt")]
    Cancelled,
    /// The installer exited with an error code.
    #[error("{name} installer failed (exit code {code})")]
    InstallerFailed {
        /// Driver name.
        name: &'static str,
        /// Exit code.
        code: i32,
    },
    /// Local I/O or process error.
    #[error(transparent)]
    System(#[from] WindowsError),
}

/// Downloads a URL into a writer (abstracted for tests).
pub trait Fetcher {
    /// Streams `url` into `out`, calling `progress(bytes_so_far)`. Must stop
    /// with an error once more than `max_bytes` arrive.
    fn fetch(
        &self,
        url: &str,
        max_bytes: u64,
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64),
    ) -> Result<u64, String>;
}

/// Runs the OS-level steps (abstracted for tests).
pub trait Shell {
    /// `(status, signer subject)` of the file's Authenticode signature.
    fn signature(&self, file: &Path) -> Result<(String, String), WindowsError>;
    /// Runs `file` elevated and waits; returns its exit code, or `None` if
    /// the user declined the UAC prompt.
    fn run_elevated(&self, file: &Path) -> Result<Option<i32>, WindowsError>;
}

/// Lower-case hex SHA-256 of a file.
pub fn sha256_file(path: &Path) -> Result<String, WindowsError> {
    let io = |source| WindowsError::Io {
        context: format!("reading {}", path.display()),
        source,
    };
    let mut f = File::open(path).map_err(io)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(to_hex(&h.finalize()))
}

/// Lower-case hex of `bytes`.
fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Checks size and SHA-256 against the pinned values.
pub fn verify_file(path: &Path, pkg: &DriverPackage) -> Result<(), InstallError> {
    let size = std::fs::metadata(path)
        .map_err(|source| WindowsError::Io {
            context: format!("reading {}", path.display()),
            source,
        })?
        .len();
    if size != pkg.size {
        return Err(InstallError::Mismatch {
            what: "size",
            expected: pkg.size.to_string(),
            got: size.to_string(),
        });
    }
    let hash = sha256_file(path)?;
    if hash != pkg.sha256 {
        return Err(InstallError::Mismatch {
            what: "SHA-256",
            expected: pkg.sha256.into(),
            got: hash,
        });
    }
    Ok(())
}

/// The `CN=` value of an X.500 subject such as
/// `CN=Brunner Elektronik AG, SERIALNUMBER=…, O=…`. Handles quoted values.
pub fn common_name(subject: &str) -> Option<String> {
    let mut rest = subject.trim();
    while !rest.is_empty() {
        let (key, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let (value, tail) = if let Some(q) = after.strip_prefix('"') {
            let end = q.find('"')?;
            (
                q[..end].to_owned(),
                q[end + 1..].trim_start_matches([',', ' ']),
            )
        } else {
            match after.find(',') {
                Some(i) => (after[..i].trim().to_owned(), after[i + 1..].trim_start()),
                None => (after.trim().to_owned(), ""),
            }
        };
        if key.trim().eq_ignore_ascii_case("CN") {
            return Some(value);
        }
        rest = tail;
    }
    None
}

/// Accepts only a `Valid` signature whose signer CN is exactly `expected`.
pub fn check_signature(
    status: &str,
    subject: &str,
    expected: &'static str,
) -> Result<(), InstallError> {
    let cn = common_name(subject);
    if status.trim() == "Valid" && cn.as_deref() == Some(expected) {
        Ok(())
    } else {
        Err(InstallError::Signature {
            expected,
            found: format!(
                "status {}, signer {}",
                status.trim(),
                cn.unwrap_or_else(|| "unknown".into())
            ),
        })
    }
}

/// Maps an installer exit code to the outcome (MSI conventions: 0 success,
/// 3010 success with restart, 1641 restart started, 1602 cancelled).
pub fn outcome_for(name: &'static str, code: i32) -> Result<InstallOutcome, InstallError> {
    match code {
        0 => Ok(InstallOutcome::Installed),
        3010 | 1641 => Ok(InstallOutcome::RestartRequired),
        1602 | 1223 => Err(InstallError::Cancelled),
        code => Err(InstallError::InstallerFailed { name, code }),
    }
}

/// Downloads, verifies and runs one driver installer. The downloaded file is
/// deleted afterwards, also when a check fails.
pub fn install(
    pkg: &DriverPackage,
    download_dir: &Path,
    fetcher: &dyn Fetcher,
    shell: &dyn Shell,
    progress: &mut dyn FnMut(InstallStep),
) -> Result<InstallOutcome, InstallError> {
    if !pkg.url.starts_with("https://github.com/") {
        return Err(InstallError::Download(format!(
            "refusing non-GitHub URL {}",
            pkg.url
        )));
    }
    std::fs::create_dir_all(download_dir).map_err(|source| WindowsError::Io {
        context: format!("creating {}", download_dir.display()),
        source,
    })?;
    let path = download_dir.join(pkg.file_name);
    let _cleanup = RemoveOnDrop(path.clone());
    {
        let mut file = File::create(&path).map_err(|source| WindowsError::Io {
            context: format!("creating {}", path.display()),
            source,
        })?;
        progress(InstallStep::Downloading {
            done: 0,
            total: pkg.size,
        });
        fetcher
            .fetch(pkg.url, pkg.size, &mut file, &mut |done| {
                progress(InstallStep::Downloading {
                    done,
                    total: pkg.size,
                });
            })
            .map_err(InstallError::Download)?;
        file.flush().map_err(|source| WindowsError::Io {
            context: format!("writing {}", path.display()),
            source,
        })?;
    }
    progress(InstallStep::Verifying);
    verify_file(&path, pkg)?;
    let (status, subject) = shell.signature(&path)?;
    check_signature(&status, &subject, pkg.signer_cn)?;
    progress(InstallStep::Installing);
    match shell.run_elevated(&path)? {
        None => Err(InstallError::Cancelled),
        Some(code) => outcome_for(pkg.name, code),
    }
}

struct RemoveOnDrop(PathBuf);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// HTTPS downloads with `ureq` (rustls, system-independent roots).
#[derive(Debug, Default, Clone, Copy)]
pub struct HttpsFetcher;

impl Fetcher for HttpsFetcher {
    fn fetch(
        &self,
        url: &str,
        max_bytes: u64,
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64),
    ) -> Result<u64, String> {
        if !url.starts_with("https://") {
            return Err(format!("refusing non-HTTPS URL {url}"));
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(std::time::Duration::from_secs(300)))
            .build()
            .into();
        let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
        let mut reader = resp.body_mut().with_config().limit(max_bytes + 1).reader();
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > max_bytes {
                return Err(format!("larger than the expected {max_bytes} bytes"));
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            progress(done);
        }
        Ok(done)
    }
}

/// Uses Windows PowerShell for the signature check and the elevated run.
/// The file path is passed through an environment variable, never spliced
/// into the script text.
#[derive(Debug, Default, Clone, Copy)]
pub struct PowerShell;

const SIGNATURE_SCRIPT: &str = "$s = Get-AuthenticodeSignature -LiteralPath $env:OPENPEDAL_FILE; \
     Write-Output $s.Status; Write-Output $s.SignerCertificate.Subject";
const ELEVATED_SCRIPT: &str = "try { $p = Start-Process -FilePath $env:OPENPEDAL_FILE -Verb RunAs -Wait -PassThru -ErrorAction Stop; \
     Write-Output ('EXIT ' + $p.ExitCode) } catch { Write-Output 'CANCELLED' }";

impl PowerShell {
    fn run(script: &str, file: &Path) -> Result<String, WindowsError> {
        let out = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ])
            .env("OPENPEDAL_FILE", file)
            .output()
            .map_err(|source| WindowsError::Io {
                context: "running PowerShell".into(),
                source,
            })?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// Parses the elevated-run script output: `EXIT <code>` or `CANCELLED`.
pub fn parse_elevated_output(out: &str) -> Option<Option<i32>> {
    let line = out.lines().map(str::trim).rfind(|l| !l.is_empty())?;
    if line == "CANCELLED" {
        return Some(None);
    }
    line.strip_prefix("EXIT ")
        .and_then(|c| c.trim().parse().ok())
        .map(Some)
}

impl Shell for PowerShell {
    fn signature(&self, file: &Path) -> Result<(String, String), WindowsError> {
        let out = Self::run(SIGNATURE_SCRIPT, file)?;
        let mut lines = out.lines().map(str::trim);
        let status = lines.next().unwrap_or_default().to_owned();
        let subject = lines.next().unwrap_or_default().to_owned();
        Ok((status, subject))
    }

    fn run_elevated(&self, file: &Path) -> Result<Option<i32>, WindowsError> {
        let out = Self::run(ELEVATED_SCRIPT, file)?;
        parse_elevated_output(&out).ok_or_else(|| WindowsError::Tool {
            tool: "PowerShell",
            code: None,
            stderr: format!("unexpected output: {}", out.trim()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct FakeFetcher(Vec<u8>);
    impl Fetcher for FakeFetcher {
        fn fetch(
            &self,
            _url: &str,
            max_bytes: u64,
            out: &mut dyn Write,
            progress: &mut dyn FnMut(u64),
        ) -> Result<u64, String> {
            if self.0.len() as u64 > max_bytes {
                return Err("too big".into());
            }
            for (i, chunk) in self.0.chunks(3).enumerate() {
                out.write_all(chunk).unwrap();
                progress(((i * 3) + chunk.len()) as u64);
            }
            Ok(self.0.len() as u64)
        }
    }

    struct FakeShell {
        status: &'static str,
        subject: &'static str,
        exit: Option<i32>,
        ran: RefCell<Vec<PathBuf>>,
    }
    impl FakeShell {
        fn ok(subject: &'static str, exit: Option<i32>) -> Self {
            Self {
                status: "Valid",
                subject,
                exit,
                ran: RefCell::new(Vec::new()),
            }
        }
    }
    impl Shell for FakeShell {
        fn signature(&self, file: &Path) -> Result<(String, String), WindowsError> {
            assert!(file.exists(), "checked before deletion");
            Ok((self.status.into(), self.subject.into()))
        }
        fn run_elevated(&self, file: &Path) -> Result<Option<i32>, WindowsError> {
            self.ran.borrow_mut().push(file.to_owned());
            Ok(self.exit)
        }
    }

    fn hex_sha(data: &[u8]) -> String {
        to_hex(&Sha256::digest(data))
    }

    fn leak(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }

    fn pkg_for(data: &[u8]) -> DriverPackage {
        DriverPackage {
            name: "Test",
            version: "1",
            url: "https://github.com/x/y/releases/download/v1/t.exe",
            file_name: "t.exe",
            size: data.len() as u64,
            sha256: leak(hex_sha(data)),
            signer_cn: "Good Signer",
            may_need_restart: false,
        }
    }

    #[test]
    fn pinned_packages_are_sane() {
        for p in [HIDHIDE, VJOY] {
            assert!(p.url.starts_with("https://github.com/"));
            assert!(p.url.ends_with(p.file_name));
            assert_eq!(p.sha256.len(), 64);
            assert!(
                p.sha256
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            );
            assert!(p.size > 1_000_000);
        }
    }

    #[test]
    fn sha256_of_a_known_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("f");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            sha256_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn common_name_parsing() {
        assert_eq!(
            common_name("CN=Brunner Elektronik AG, SERIALNUMBER=CHE-107, O=Brunner Elektronik AG")
                .as_deref(),
            Some("Brunner Elektronik AG")
        );
        assert_eq!(
            common_name("O=\"DigiCert, Inc.\", CN=\"Quoted, Name\", C=US").as_deref(),
            Some("Quoted, Name")
        );
        assert_eq!(common_name("O=x, C=US"), None);
        assert_eq!(common_name(""), None);
        // A CN appearing inside another value does not count.
        assert_eq!(common_name("O=CN=fake").as_deref(), None);
    }

    #[test]
    fn signature_must_be_valid_and_from_the_pinned_signer() {
        let s = "CN=Good Signer, O=Good";
        assert!(check_signature("Valid", s, "Good Signer").is_ok());
        assert!(check_signature("NotSigned", "", "Good Signer").is_err());
        assert!(check_signature("HashMismatch", s, "Good Signer").is_err());
        assert!(check_signature("Valid", "CN=Good Signer Ltd, O=x", "Good Signer").is_err());
        assert!(check_signature("Valid", "CN=Evil, O=Good Signer", "Good Signer").is_err());
    }

    #[test]
    fn exit_codes() {
        assert_eq!(outcome_for("x", 0).unwrap(), InstallOutcome::Installed);
        assert_eq!(
            outcome_for("x", 3010).unwrap(),
            InstallOutcome::RestartRequired
        );
        assert!(matches!(
            outcome_for("x", 1602),
            Err(InstallError::Cancelled)
        ));
        assert!(matches!(
            outcome_for("x", 5),
            Err(InstallError::InstallerFailed { code: 5, .. })
        ));
    }

    #[test]
    fn elevated_output_parsing() {
        assert_eq!(parse_elevated_output("EXIT 0\r\n"), Some(Some(0)));
        assert_eq!(
            parse_elevated_output("noise\nEXIT 3010\n\n"),
            Some(Some(3010))
        );
        assert_eq!(parse_elevated_output("CANCELLED\n"), Some(None));
        assert_eq!(parse_elevated_output("garbage"), None);
        assert_eq!(parse_elevated_output(""), None);
    }

    #[test]
    fn happy_path_runs_the_verified_installer_and_cleans_up() {
        let data = b"official installer bytes".to_vec();
        let pkg = pkg_for(&data);
        let d = tempfile::tempdir().unwrap();
        let shell = FakeShell::ok("CN=Good Signer, O=Good", Some(0));
        let mut steps = Vec::new();
        let r = install(
            &pkg,
            d.path(),
            &FakeFetcher(data.clone()),
            &shell,
            &mut |s| steps.push(s),
        );
        assert_eq!(r.unwrap(), InstallOutcome::Installed);
        assert_eq!(shell.ran.borrow().len(), 1);
        assert!(!d.path().join("t.exe").exists(), "download deleted");
        assert_eq!(
            steps.first(),
            Some(&InstallStep::Downloading {
                done: 0,
                total: pkg.size
            })
        );
        assert!(steps.contains(&InstallStep::Downloading {
            done: pkg.size,
            total: pkg.size
        }));
        assert_eq!(
            &steps[steps.len() - 2..],
            &[InstallStep::Verifying, InstallStep::Installing]
        );
    }

    #[test]
    fn tampered_download_never_runs() {
        let data = b"official installer bytes".to_vec();
        let pkg = pkg_for(&data);
        let d = tempfile::tempdir().unwrap();
        let shell = FakeShell::ok("CN=Good Signer", Some(0));
        let mut evil = data.clone();
        evil[0] ^= 1;
        let r = install(&pkg, d.path(), &FakeFetcher(evil), &shell, &mut |_| {});
        assert!(
            matches!(
                r,
                Err(InstallError::Mismatch {
                    what: "SHA-256",
                    ..
                })
            ),
            "{r:?}"
        );
        assert!(shell.ran.borrow().is_empty());
        assert!(!d.path().join("t.exe").exists());
        // Wrong size is caught before hashing.
        let r = install(
            &pkg,
            d.path(),
            &FakeFetcher(data[1..].to_vec()),
            &shell,
            &mut |_| {},
        );
        assert!(matches!(
            r,
            Err(InstallError::Mismatch { what: "size", .. })
        ));
        assert!(shell.ran.borrow().is_empty());
    }

    #[test]
    fn bad_signature_or_cancel_never_succeeds() {
        let data = b"bytes".to_vec();
        let pkg = pkg_for(&data);
        let d = tempfile::tempdir().unwrap();
        let wrong = FakeShell::ok("CN=Someone Else", Some(0));
        let r = install(
            &pkg,
            d.path(),
            &FakeFetcher(data.clone()),
            &wrong,
            &mut |_| {},
        );
        assert!(matches!(r, Err(InstallError::Signature { .. })));
        assert!(wrong.ran.borrow().is_empty());
        let cancel = FakeShell::ok("CN=Good Signer", None);
        let r = install(
            &pkg,
            d.path(),
            &FakeFetcher(data.clone()),
            &cancel,
            &mut |_| {},
        );
        assert!(matches!(r, Err(InstallError::Cancelled)));
        let restart = FakeShell::ok("CN=Good Signer", Some(3010));
        let r = install(&pkg, d.path(), &FakeFetcher(data), &restart, &mut |_| {});
        assert_eq!(r.unwrap(), InstallOutcome::RestartRequired);
    }

    #[test]
    fn oversized_or_non_github_downloads_are_refused() {
        let pkg = pkg_for(b"abc");
        let d = tempfile::tempdir().unwrap();
        let shell = FakeShell::ok("CN=Good Signer", Some(0));
        let r = install(
            &pkg,
            d.path(),
            &FakeFetcher(vec![0; 10]),
            &shell,
            &mut |_| {},
        );
        assert!(matches!(r, Err(InstallError::Download(_))));
        let mut other = pkg;
        other.url = "https://example.com/t.exe";
        let r = install(
            &other,
            d.path(),
            &FakeFetcher(b"abc".to_vec()),
            &shell,
            &mut |_| {},
        );
        assert!(matches!(r, Err(InstallError::Download(_))));
        assert!(shell.ran.borrow().is_empty());
    }

    #[test]
    fn https_fetcher_refuses_plain_http() {
        let mut out = Vec::new();
        let r = HttpsFetcher.fetch("http://github.com/x", 10, &mut out, &mut |_| {});
        assert!(r.unwrap_err().contains("non-HTTPS"));
    }

    /// Real network + real signature check against the pinned packages.
    /// Run with `cargo test -p openpedal-windows -- --ignored real_`.
    #[test]
    #[ignore = "downloads ~13 MB from GitHub"]
    fn real_download_and_signature_of_pinned_packages() {
        for pkg in [HIDHIDE, VJOY] {
            let d = tempfile::tempdir().unwrap();
            let path = d.path().join(pkg.file_name);
            let mut f = File::create(&path).unwrap();
            HttpsFetcher
                .fetch(pkg.url, pkg.size, &mut f, &mut |_| {})
                .unwrap();
            drop(f);
            verify_file(&path, &pkg).unwrap();
            let (status, subject) = PowerShell.signature(&path).unwrap();
            check_signature(&status, &subject, pkg.signer_cn).unwrap();
        }
    }
}
