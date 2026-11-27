//! `openpedal release …`: maintainer commands that produce the signed update
//! manifest published with every GitHub Release (ADR-0015).
//!
//! The private key is 32 random bytes in hex. It lives outside the
//! repository (a local file for `keygen`, the `OPENPEDAL_UPDATE_KEY` secret
//! in CI) and is never printed.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use clap::Subcommand;
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use openpedal_windows::update::{
    ASSET_PREFIX, Asset, Manifest, REPOSITORY, Version, decode_hex, verify_manifest,
};

/// Environment variable holding the hex private key in CI.
pub const KEY_ENV: &str = "OPENPEDAL_UPDATE_KEY";

/// `openpedal release` subcommands.
#[derive(Debug, Subcommand, PartialEq, Eq)]
pub enum ReleaseCommand {
    /// Create a new signing key pair (run once, by the maintainer).
    Keygen {
        /// Where to write the PRIVATE key (hex). Keep it secret.
        #[arg(long)]
        private: std::path::PathBuf,
        /// Where to write the public key (hex) embedded in the app.
        #[arg(long, default_value = "assets/update-public-key.txt")]
        public: std::path::PathBuf,
    },
    /// Write `latest.json` for a built MSI.
    Manifest {
        /// Version being released (`X.Y.Z`).
        #[arg(long)]
        version: String,
        /// Release date (`YYYY-MM-DD`).
        #[arg(long)]
        date: String,
        /// The MSI file (size and SHA-256 are read from it).
        #[arg(long)]
        msi: std::path::PathBuf,
        /// Authenticode signer CN, once releases are code-signed.
        #[arg(long)]
        signer_cn: Option<String>,
        /// Output file.
        #[arg(short, long, default_value = "latest.json")]
        output: std::path::PathBuf,
    },
    /// Sign a manifest with the key in `OPENPEDAL_UPDATE_KEY`
    /// (writes `<manifest>.sig`).
    Sign {
        /// Manifest file.
        manifest: std::path::PathBuf,
    },
    /// Check a manifest and its `.sig` against the app's public key.
    Verify {
        /// Manifest file.
        manifest: std::path::PathBuf,
        /// Public key file (hex).
        #[arg(long, default_value = "assets/update-public-key.txt")]
        public: std::path::PathBuf,
    },
}

/// Lower-case hex.
pub fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Parses a hex private key.
pub fn signing_key(hex: &str) -> Result<SigningKey> {
    let bytes: [u8; 32] = decode_hex(hex)
        .and_then(|b| b.try_into().ok())
        .context("the private key must be 64 hex characters")?;
    Ok(SigningKey::from_bytes(&bytes))
}

/// Parses a hex public key.
pub fn verifying_key(hex: &str) -> Result<VerifyingKey> {
    let bytes: [u8; 32] = decode_hex(hex)
        .and_then(|b| b.try_into().ok())
        .context("the public key must be 64 hex characters")?;
    VerifyingKey::from_bytes(&bytes).context("invalid public key")
}

/// Creates a key pair from OS randomness: `(private_hex, public_hex)`.
pub fn keygen() -> Result<(String, String)> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| anyhow::anyhow!("no OS randomness: {e}"))?;
    let key = SigningKey::from_bytes(&seed);
    Ok((to_hex(&seed), to_hex(key.verifying_key().as_bytes())))
}

/// Builds the manifest for `msi_bytes`.
pub fn build_manifest(
    version: &str,
    date: &str,
    file_name: &str,
    msi_bytes: &[u8],
    signer_cn: Option<String>,
) -> Result<Manifest> {
    use sha2::{Digest, Sha256};
    ensure!(
        Version::parse(version).is_some(),
        "invalid version `{version}`"
    );
    ensure!(
        date.len() == 10 && date.chars().filter(|c| *c == '-').count() == 2,
        "date must be YYYY-MM-DD"
    );
    let tag = format!("v{}", version.trim_start_matches('v'));
    Ok(Manifest {
        schema_version: 1,
        version: version.trim_start_matches('v').to_owned(),
        date: date.to_owned(),
        notes_url: format!("{REPOSITORY}/releases/tag/{tag}"),
        msi: Asset {
            url: format!("{ASSET_PREFIX}{tag}/{file_name}"),
            size: msi_bytes.len() as u64,
            sha256: to_hex(&Sha256::digest(msi_bytes)),
            signer_cn,
        },
    })
}

/// Signs `manifest` bytes, returning the hex signature.
pub fn sign(manifest: &[u8], key: &SigningKey) -> String {
    to_hex(&key.sign(manifest).to_bytes())
}

/// Runs a release subcommand.
pub fn run(cmd: ReleaseCommand) -> Result<()> {
    match cmd {
        ReleaseCommand::Keygen { private, public } => {
            if private.exists() {
                bail!(
                    "{} already exists: refusing to overwrite a key",
                    private.display()
                );
            }
            let (sk, pk) = keygen()?;
            if let Some(dir) = private.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&private, format!("{sk}\n"))
                .with_context(|| format!("writing {}", private.display()))?;
            std::fs::write(&public, format!("{pk}\n"))
                .with_context(|| format!("writing {}", public.display()))?;
            println!(
                "private key written to {} (keep it secret)",
                private.display()
            );
            println!("public key written to {}: {pk}", public.display());
        }
        ReleaseCommand::Manifest {
            version,
            date,
            msi,
            signer_cn,
            output,
        } => {
            let bytes =
                std::fs::read(&msi).with_context(|| format!("reading {}", msi.display()))?;
            let name = msi
                .file_name()
                .and_then(|n| n.to_str())
                .context("MSI file name")?;
            let m = build_manifest(&version, &date, name, &bytes, signer_cn)?;
            std::fs::write(&output, serde_json::to_string_pretty(&m)? + "\n")?;
            println!("wrote {}", output.display());
        }
        ReleaseCommand::Sign { manifest } => {
            let hex = std::env::var(KEY_ENV).with_context(|| format!("{KEY_ENV} is not set"))?;
            let key = signing_key(&hex)?;
            let bytes = std::fs::read(&manifest)?;
            let out = sig_path(&manifest);
            std::fs::write(&out, sign(&bytes, &key))?;
            println!("wrote {}", out.display());
        }
        ReleaseCommand::Verify { manifest, public } => {
            let key = verifying_key(&std::fs::read_to_string(&public)?)?;
            let bytes = std::fs::read(&manifest)?;
            let sig = std::fs::read_to_string(sig_path(&manifest))?;
            let m = verify_manifest(&bytes, &sig, &key)?;
            println!(
                "OK: OpenPedal {} ({} bytes, sha256 {})",
                m.version, m.msi.size, m.msi.sha256
            );
        }
    }
    Ok(())
}

fn sig_path(manifest: &Path) -> std::path::PathBuf {
    let mut s = manifest.as_os_str().to_owned();
    s.push(".sig");
    s.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keygen_produces_a_working_pair() {
        let (sk, pk) = keygen().unwrap();
        assert_eq!((sk.len(), pk.len()), (64, 64));
        let key = signing_key(&sk).unwrap();
        assert_eq!(to_hex(key.verifying_key().as_bytes()), pk);
        assert_ne!(keygen().unwrap().0, sk, "fresh randomness each time");
    }

    #[test]
    fn manifest_sign_verify_round_trip() {
        let key = signing_key(&"11".repeat(32)).unwrap();
        let m = build_manifest(
            "0.2.0",
            "2026-11-28",
            "OpenPedal-0.2.0-x64.msi",
            b"msi bytes",
            None,
        )
        .unwrap();
        assert_eq!(
            m.msi.url,
            format!("{ASSET_PREFIX}v0.2.0/OpenPedal-0.2.0-x64.msi")
        );
        assert_eq!(m.notes_url, format!("{REPOSITORY}/releases/tag/v0.2.0"));
        assert_eq!(m.msi.size, 9);
        let bytes = serde_json::to_vec_pretty(&m).unwrap();
        let sig = sign(&bytes, &key);
        assert_eq!(
            verify_manifest(&bytes, &sig, &key.verifying_key()).unwrap(),
            m
        );
    }

    #[test]
    fn rejects_bad_inputs() {
        assert!(build_manifest("1.2", "2026-11-28", "x.msi", b"x", None).is_err());
        assert!(build_manifest("1.2.3", "28/11/2026", "x.msi", b"x", None).is_err());
        assert!(signing_key("abc").is_err());
        assert!(verifying_key(&"zz".repeat(32)).is_err());
        assert_eq!(
            sig_path(Path::new("a/latest.json")),
            Path::new("a/latest.json.sig")
        );
    }

    #[test]
    fn verify_command_with_files() {
        let d = tempfile::tempdir().unwrap();
        let key = signing_key(&"22".repeat(32)).unwrap();
        let m = build_manifest(
            "1.0.0",
            "2026-12-01",
            "OpenPedal-1.0.0-x64.msi",
            b"abc",
            None,
        )
        .unwrap();
        let mpath = d.path().join("latest.json");
        let bytes = serde_json::to_string_pretty(&m).unwrap() + "\n";
        std::fs::write(&mpath, &bytes).unwrap();
        std::fs::write(sig_path(&mpath), sign(bytes.as_bytes(), &key)).unwrap();
        let pk = d.path().join("pk.txt");
        std::fs::write(&pk, to_hex(key.verifying_key().as_bytes())).unwrap();
        run(ReleaseCommand::Verify {
            manifest: mpath.clone(),
            public: pk.clone(),
        })
        .unwrap();
        std::fs::write(&mpath, bytes.replace("1.0.0", "9.0.0")).unwrap();
        assert!(
            run(ReleaseCommand::Verify {
                manifest: mpath,
                public: pk
            })
            .is_err()
        );
    }
}
