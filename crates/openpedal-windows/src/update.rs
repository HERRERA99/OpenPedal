//! Self-update (ADR-0015).
//!
//! Every GitHub Release carries `latest.json` (this [`Manifest`]) and
//! `latest.json.sig`, an Ed25519 signature of the exact manifest bytes. The
//! public key ships inside the app (`assets/update-public-key.txt`), so a
//! compromised website, mirror or GitHub account without the private key
//! cannot push an installer.
//!
//! Flow: [`check`] fetches and verifies the manifest of the latest stable
//! release and compares versions. [`download`] fetches the MSI and checks the
//! size and SHA-256 from the signed manifest (plus the Authenticode signer
//! once releases are code-signed). [`launch_installer`] starts a detached
//! helper that waits for the app to exit, runs the per-user MSI with
//! `/passive` (no UAC), and starts the new version.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::WindowsError;
use crate::installer::{Fetcher, Shell, check_signature, sha256_file};

/// Repository the releases come from.
pub const REPOSITORY: &str = "https://github.com/HERRERA99/OpenPedal";
/// Manifest of the latest stable (non-pre-release) GitHub Release.
pub const MANIFEST_URL: &str =
    "https://github.com/HERRERA99/OpenPedal/releases/latest/download/latest.json";
/// Its detached signature (hex, 64 bytes).
pub const SIGNATURE_URL: &str =
    "https://github.com/HERRERA99/OpenPedal/releases/latest/download/latest.json.sig";
/// Release assets must come from this prefix.
pub const ASSET_PREFIX: &str = "https://github.com/HERRERA99/OpenPedal/releases/download/";
/// Hex Ed25519 public key that signs manifests (see `docs/release/releasing.md`).
pub const PUBLIC_KEY_HEX: &str = include_str!("../../../assets/update-public-key.txt");
/// Hours between automatic checks.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

const MAX_MANIFEST: u64 = 64 * 1024;
const MAX_SIGNATURE: u64 = 1024;
const MAX_MSI: u64 = 512 * 1024 * 1024;

/// The installer described by a manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    /// Download URL (must start with [`ASSET_PREFIX`]).
    pub url: String,
    /// Exact size in bytes.
    pub size: u64,
    /// Lower-case hex SHA-256.
    pub sha256: String,
    /// Expected Authenticode signer CN, once releases are code-signed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_cn: Option<String>,
}

/// `latest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Format version of this file.
    pub schema_version: u32,
    /// Released version (`X.Y.Z`).
    pub version: String,
    /// Release date (`YYYY-MM-DD`).
    pub date: String,
    /// Release page with the notes.
    pub notes_url: String,
    /// Per-user MSI for Windows x64.
    pub msi: Asset,
}

/// Update errors, in user terms.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// Network failure.
    #[error("could not reach GitHub: {0}")]
    Network(String),
    /// The manifest or its signature is invalid.
    #[error("the update information is not authentic ({0}); nothing was installed")]
    NotAuthentic(String),
    /// The manifest is well signed but unusable.
    #[error("invalid update information: {0}")]
    Invalid(String),
    /// The download does not match the signed manifest.
    #[error("the downloaded update does not match its signed description ({0}); it was deleted")]
    Mismatch(String),
    /// Local error.
    #[error(transparent)]
    System(#[from] WindowsError),
}

/// Parsed `MAJOR.MINOR.PATCH[-PRE]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// Numeric core.
    pub core: (u64, u64, u64),
    /// Pre-release tag, if any (sorts before the release).
    pub pre: Option<String>,
}

impl Version {
    /// Parses `1.2.3`, `v1.2.3` or `1.2.3-beta.1`. Build metadata (`+…`) is
    /// ignored.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('v');
        let s = s.split_once('+').map_or(s, |(a, _)| a);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p.to_owned())),
            Some(_) => return None,
            None => (s, None),
        };
        let mut it = core.split('.');
        let mut num = || it.next()?.parse::<u64>().ok();
        let v = (num()?, num()?, num()?);
        if it.next().is_some() {
            return None;
        }
        Some(Self { core: v, pre })
    }

    /// Whether `self` is newer than `other` (a release beats its own
    /// pre-releases; pre-release tags compare as text).
    pub fn is_newer_than(&self, other: &Version) -> bool {
        if self.core != other.core {
            return self.core > other.core;
        }
        match (&self.pre, &other.pre) {
            (None, Some(_)) => true,
            (Some(a), Some(b)) => a > b,
            _ => false,
        }
    }
}

/// Decodes lower/upper-case hex.
pub fn decode_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// The built-in public key, or `None` if it is not configured (all zero or
/// malformed). Without a key, updates are disabled.
pub fn public_key() -> Option<VerifyingKey> {
    key_from_hex(PUBLIC_KEY_HEX)
}

fn key_from_hex(hex: &str) -> Option<VerifyingKey> {
    let bytes: [u8; 32] = decode_hex(hex)?.try_into().ok()?;
    if bytes == [0; 32] {
        return None;
    }
    VerifyingKey::from_bytes(&bytes).ok()
}

/// Verifies `sig_hex` over the exact `manifest` bytes and parses them.
pub fn verify_manifest(
    manifest: &[u8],
    sig_hex: &str,
    key: &VerifyingKey,
) -> Result<Manifest, UpdateError> {
    let sig: [u8; 64] = decode_hex(sig_hex)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| UpdateError::NotAuthentic("malformed signature".into()))?;
    key.verify_strict(manifest, &Signature::from_bytes(&sig))
        .map_err(|_| UpdateError::NotAuthentic("bad signature".into()))?;
    let m: Manifest =
        serde_json::from_slice(manifest).map_err(|e| UpdateError::Invalid(e.to_string()))?;
    validate(&m)?;
    Ok(m)
}

fn validate(m: &Manifest) -> Result<(), UpdateError> {
    let bad = |what: &str| Err(UpdateError::Invalid(what.into()));
    if m.schema_version != 1 {
        return bad("unsupported schema_version");
    }
    if Version::parse(&m.version).is_none() {
        return bad("version");
    }
    if !m.msi.url.starts_with(ASSET_PREFIX) || !m.notes_url.starts_with(REPOSITORY) {
        return bad("URL outside the official repository");
    }
    if m.msi.size == 0 || m.msi.size > MAX_MSI {
        return bad("size");
    }
    if m.msi.sha256.len() != 64 || decode_hex(&m.msi.sha256).is_none() {
        return bad("sha256");
    }
    Ok(())
}

/// Whether an automatic check is due.
pub fn should_check(enabled: bool, last_check: Option<u64>, now: u64) -> bool {
    enabled && last_check.is_none_or(|t| now.saturating_sub(t) >= CHECK_INTERVAL_SECS || t > now)
}

/// Result of a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckResult {
    /// A newer version is available.
    Available(Manifest),
    /// Already on the latest version (or a newer development build).
    UpToDate,
}

/// Fetches and verifies the latest manifest and compares it with `current`.
pub fn check(
    fetcher: &dyn Fetcher,
    current: &str,
    key: &VerifyingKey,
) -> Result<CheckResult, UpdateError> {
    let fetch = |url: &str, max: u64| -> Result<Vec<u8>, UpdateError> {
        let mut buf = Vec::new();
        fetcher
            .fetch(url, max, &mut buf, &mut |_| {})
            .map_err(UpdateError::Network)?;
        Ok(buf)
    };
    let manifest = fetch(MANIFEST_URL, MAX_MANIFEST)?;
    let sig = fetch(SIGNATURE_URL, MAX_SIGNATURE)?;
    let sig = String::from_utf8(sig).map_err(|_| UpdateError::NotAuthentic("signature".into()))?;
    let m = verify_manifest(&manifest, &sig, key)?;
    decide(m, current)
}

/// Compares a verified manifest with the running version.
pub fn decide(m: Manifest, current: &str) -> Result<CheckResult, UpdateError> {
    let latest =
        Version::parse(&m.version).ok_or_else(|| UpdateError::Invalid("version".into()))?;
    let cur =
        Version::parse(current).ok_or_else(|| UpdateError::Invalid("current version".into()))?;
    Ok(if latest.is_newer_than(&cur) {
        CheckResult::Available(m)
    } else {
        CheckResult::UpToDate
    })
}

/// Downloads the MSI of `m` into `dir` and verifies it. Returns its path;
/// the file is deleted if any check fails.
pub fn download(
    m: &Manifest,
    dir: &Path,
    fetcher: &dyn Fetcher,
    shell: &dyn Shell,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, UpdateError> {
    validate(m)?;
    let io = |context: String| move |source| WindowsError::Io { context, source };
    std::fs::create_dir_all(dir).map_err(io(format!("creating {}", dir.display())))?;
    let path = dir.join(format!("OpenPedal-{}-x64.msi", m.version));
    let result = (|| {
        let mut f =
            std::fs::File::create(&path).map_err(io(format!("creating {}", path.display())))?;
        fetcher
            .fetch(&m.msi.url, m.msi.size, &mut f, &mut |done| {
                progress(done, m.msi.size);
            })
            .map_err(UpdateError::Network)?;
        f.flush()
            .map_err(io(format!("writing {}", path.display())))?;
        drop(f);
        let size = std::fs::metadata(&path)
            .map_err(io(format!("reading {}", path.display())))?
            .len();
        if size != m.msi.size {
            return Err(UpdateError::Mismatch(format!(
                "size {size} instead of {}",
                m.msi.size
            )));
        }
        let hash = sha256_file(&path)?;
        if hash != m.msi.sha256.to_ascii_lowercase() {
            return Err(UpdateError::Mismatch("SHA-256".into()));
        }
        if let Some(cn) = &m.msi.signer_cn {
            let (status, subject) = shell.signature(&path)?;
            check_signature(&status, &subject, cn)
                .map_err(|e| UpdateError::Mismatch(e.to_string()))?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(path),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(e)
        }
    }
}

/// Where the per-user MSI installs the app.
pub fn installed_exe() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        Path::new(&base)
            .join("Programs")
            .join("OpenPedal")
            .join("OpenPedal.exe"),
    )
}

/// Whether `exe` is the MSI-installed copy (only that copy can update
/// itself; portable and development builds open the release page instead).
pub fn is_installed_copy(exe: &Path, installed: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
    norm(exe) == norm(installed)
}

/// PowerShell run by the detached helper: wait for the app to exit, install
/// the MSI per user with a progress window, start the new version, delete
/// the MSI. Values come from environment variables, never from the text.
const HELPER_SCRIPT: &str = "Wait-Process -Id ([int]$env:OPENPEDAL_PID) -Timeout 60 -ErrorAction SilentlyContinue; \
     $p = Start-Process msiexec.exe -ArgumentList @('/i', ('\"' + $env:OPENPEDAL_MSI + '\"'), '/passive', '/norestart') -Wait -PassThru; \
     if ($p.ExitCode -eq 0 -or $p.ExitCode -eq 3010) { Start-Process -FilePath $env:OPENPEDAL_APP }; \
     Remove-Item -LiteralPath $env:OPENPEDAL_MSI -ErrorAction SilentlyContinue";

/// Starts the detached update helper. The caller must then quit the app.
pub fn launch_installer(msi: &Path, app: &Path) -> Result<(), WindowsError> {
    use std::os::windows::process::CommandExt as _;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            HELPER_SCRIPT,
        ])
        .env("OPENPEDAL_PID", std::process::id().to_string())
        .env("OPENPEDAL_MSI", msi)
        .env("OPENPEDAL_APP", app)
        .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
        .spawn()
        .map(drop)
        .map_err(|source| WindowsError::Io {
            context: "starting the update helper".into(),
            source,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    fn hex(b: &[u8]) -> String {
        use std::fmt::Write as _;
        b.iter().fold(String::new(), |mut s, x| {
            let _ = write!(s, "{x:02x}");
            s
        })
    }

    fn manifest(version: &str, data: &[u8]) -> Manifest {
        Manifest {
            schema_version: 1,
            version: version.into(),
            date: "2026-11-28".into(),
            notes_url: format!("{REPOSITORY}/releases/tag/v{version}"),
            msi: Asset {
                url: format!("{ASSET_PREFIX}v{version}/OpenPedal-{version}-x64.msi"),
                size: data.len() as u64,
                sha256: hex(&Sha256::digest(data)),
                signer_cn: None,
            },
        }
    }

    fn signed(m: &Manifest) -> (Vec<u8>, String) {
        let bytes = serde_json::to_vec_pretty(m).unwrap();
        let sig = hex(&key().sign(&bytes).to_bytes());
        (bytes, sig)
    }

    struct MapFetcher(HashMap<String, Vec<u8>>);
    impl Fetcher for MapFetcher {
        fn fetch(
            &self,
            url: &str,
            max: u64,
            out: &mut dyn std::io::Write,
            progress: &mut dyn FnMut(u64),
        ) -> Result<u64, String> {
            let d = self.0.get(url).ok_or_else(|| format!("404 {url}"))?;
            if d.len() as u64 > max {
                return Err("too big".into());
            }
            out.write_all(d).unwrap();
            progress(d.len() as u64);
            Ok(d.len() as u64)
        }
    }

    struct NoShell;
    impl Shell for NoShell {
        fn signature(&self, _: &Path) -> Result<(String, String), WindowsError> {
            Ok(("NotSigned".into(), String::new()))
        }
        fn run_elevated(&self, _: &Path) -> Result<Option<i32>, WindowsError> {
            unreachable!()
        }
    }

    #[test]
    fn versions() {
        let v = |s| Version::parse(s).unwrap();
        assert_eq!(v("v1.2.3").core, (1, 2, 3));
        assert_eq!(v("1.2.3-beta.1+abc").pre.as_deref(), Some("beta.1"));
        assert!(Version::parse("1.2").is_none());
        assert!(Version::parse("1.2.3.4").is_none());
        assert!(Version::parse("1.2.x").is_none());
        assert!(Version::parse("1.2.3-").is_none());
        assert!(v("0.2.0").is_newer_than(&v("0.1.9")));
        assert!(v("1.0.0").is_newer_than(&v("1.0.0-rc.1")));
        assert!(v("1.0.0-rc.2").is_newer_than(&v("1.0.0-rc.1")));
        assert!(!v("1.0.0").is_newer_than(&v("1.0.0")));
        assert!(!v("1.0.0-rc.1").is_newer_than(&v("1.0.0")));
        assert!(!v("0.9.9").is_newer_than(&v("1.0.0")));
    }

    #[test]
    fn hex_decoding() {
        assert_eq!(decode_hex("00ff10"), Some(vec![0, 255, 16]));
        assert_eq!(decode_hex(" AB \n"), Some(vec![0xAB]));
        assert_eq!(decode_hex("abc"), None);
        assert_eq!(decode_hex("zz"), None);
    }

    #[test]
    fn public_key_parsing() {
        assert!(
            key_from_hex(&"0".repeat(64)).is_none(),
            "placeholder disables updates"
        );
        assert!(key_from_hex("1234").is_none());
        let k = hex(key().verifying_key().as_bytes());
        assert_eq!(key_from_hex(&format!("{k}\n")), Some(key().verifying_key()));
    }

    #[test]
    fn verifies_signed_manifests_only() {
        let m = manifest("0.2.0", b"msi");
        let (bytes, sig) = signed(&m);
        let vk = key().verifying_key();
        assert_eq!(verify_manifest(&bytes, &sig, &vk).unwrap(), m);
        // Any byte change breaks the signature.
        let mut tampered = bytes.clone();
        let i = tampered.iter().position(|b| *b == b'2').unwrap();
        tampered[i] = b'9';
        assert!(matches!(
            verify_manifest(&tampered, &sig, &vk),
            Err(UpdateError::NotAuthentic(_))
        ));
        // Another key.
        let other = SigningKey::from_bytes(&[9u8; 32]).verifying_key();
        assert!(matches!(
            verify_manifest(&bytes, &sig, &other),
            Err(UpdateError::NotAuthentic(_))
        ));
        assert!(matches!(
            verify_manifest(&bytes, "nothex", &vk),
            Err(UpdateError::NotAuthentic(_))
        ));
    }

    #[test]
    fn signed_but_unsafe_manifests_are_rejected() {
        let vk = key().verifying_key();
        let mut m = manifest("0.2.0", b"msi");
        m.msi.url = "https://evil.example/OpenPedal.msi".into();
        let (b, s) = signed(&m);
        assert!(matches!(
            verify_manifest(&b, &s, &vk),
            Err(UpdateError::Invalid(_))
        ));
        let mut m = manifest("0.2.0", b"msi");
        m.schema_version = 2;
        let (b, s) = signed(&m);
        assert!(matches!(
            verify_manifest(&b, &s, &vk),
            Err(UpdateError::Invalid(_))
        ));
        let mut m = manifest("0.2.0", b"msi");
        m.msi.sha256 = "abc".into();
        let (b, s) = signed(&m);
        assert!(verify_manifest(&b, &s, &vk).is_err());
    }

    #[test]
    fn check_compares_with_the_running_version() {
        let m = manifest("0.2.0", b"msi");
        let (bytes, sig) = signed(&m);
        let f = MapFetcher(HashMap::from([
            (MANIFEST_URL.to_owned(), bytes),
            (SIGNATURE_URL.to_owned(), sig.into_bytes()),
        ]));
        let vk = key().verifying_key();
        assert_eq!(check(&f, "0.1.0", &vk).unwrap(), CheckResult::Available(m));
        assert_eq!(check(&f, "0.2.0", &vk).unwrap(), CheckResult::UpToDate);
        assert_eq!(check(&f, "0.3.0-dev", &vk).unwrap(), CheckResult::UpToDate);
        let empty = MapFetcher(HashMap::new());
        assert!(matches!(
            check(&empty, "0.1.0", &vk),
            Err(UpdateError::Network(_))
        ));
    }

    #[test]
    fn download_verifies_size_and_hash() {
        let data = b"the real msi".to_vec();
        let m = manifest("0.2.0", &data);
        let d = tempfile::tempdir().unwrap();
        let f = MapFetcher(HashMap::from([(m.msi.url.clone(), data.clone())]));
        let mut last = 0;
        let p = download(&m, d.path(), &f, &NoShell, &mut |done, _| last = done).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), data);
        assert_eq!(last, data.len() as u64);
        // Same size, different bytes: hash mismatch, file removed.
        let mut evil = data.clone();
        evil[0] ^= 1;
        let f = MapFetcher(HashMap::from([(m.msi.url.clone(), evil)]));
        std::fs::remove_file(&p).unwrap();
        assert!(matches!(
            download(&m, d.path(), &f, &NoShell, &mut |_, _| {}),
            Err(UpdateError::Mismatch(_))
        ));
        assert!(!p.exists());
        // A required signer that is missing fails too.
        let mut signed_m = m.clone();
        signed_m.msi.signer_cn = Some("HERRERA99".into());
        let f = MapFetcher(HashMap::from([(m.msi.url.clone(), data)]));
        assert!(matches!(
            download(&signed_m, d.path(), &f, &NoShell, &mut |_, _| {}),
            Err(UpdateError::Mismatch(_))
        ));
    }

    #[test]
    fn check_schedule() {
        assert!(!should_check(false, None, 100));
        assert!(should_check(true, None, 100));
        assert!(!should_check(true, Some(100), 100 + 3600));
        assert!(should_check(true, Some(100), 100 + CHECK_INTERVAL_SECS));
        assert!(should_check(true, Some(5_000), 100), "clock went backwards");
    }

    #[test]
    fn installed_copy_detection() {
        let inst = Path::new(r"C:\Users\x\AppData\Local\Programs\OpenPedal\OpenPedal.exe");
        assert!(is_installed_copy(
            Path::new(r"c:\users\X\appdata\local\programs\openpedal\openpedal.EXE"),
            inst
        ));
        assert!(!is_installed_copy(
            Path::new(r"C:\dev\target\release\openpedal-app.exe"),
            inst
        ));
    }
}
