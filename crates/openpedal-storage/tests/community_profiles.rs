//! Every profile in `community/profiles/` (the website gallery) must load in
//! the app: valid for its device, in the right folder, described, and
//! without calibrations (they belong to one physical unit).

use std::path::{Path, PathBuf};

use openpedal_devices::DeviceRegistry;
use openpedal_storage::{Paths, Profile, ProfileStore};

fn community_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../community/profiles")
}

fn profile_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in std::fs::read_dir(community_dir()).expect("community/profiles") {
        let dir = dir.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        for f in std::fs::read_dir(&dir).unwrap() {
            let f = f.unwrap().path();
            if f.extension().is_some_and(|e| e == "toml") {
                out.push(f);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn community_profiles_load_in_the_app() {
    let files = profile_files();
    assert!(!files.is_empty(), "no community profiles found");
    let defs = DeviceRegistry::with_builtins().definitions().to_vec();
    let tmp = tempfile::tempdir().unwrap();
    let store = ProfileStore::new(Paths::at(tmp.path()));
    for f in &files {
        let name = f.file_stem().unwrap().to_string_lossy();
        assert!(
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "{}: use lower-case letters, digits and dashes",
            f.display()
        );
        let text = std::fs::read_to_string(f).unwrap();
        let p: Profile = toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let folder = f.parent().unwrap().file_name().unwrap().to_string_lossy();
        assert_eq!(p.device, folder, "{}: wrong folder", f.display());
        assert!(
            !p.notes.trim().is_empty(),
            "{}: describe the profile in `notes`",
            f.display()
        );
        assert!(
            p.axes.values().all(|a| a.calibration.is_none()),
            "{}: remove the calibration lines",
            f.display()
        );
        store
            .import(f, &defs)
            .unwrap_or_else(|e| panic!("{}: {e}", f.display()));
    }
}

/// A code made by the website (`site/js/share.js`, through the browser's
/// `CompressionStream`) imports in the app.
#[test]
fn website_share_codes_import_in_the_app() {
    let code = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-share-code.txt"),
    )
    .unwrap();
    let text = openpedal_storage::share::decode(&code).unwrap();
    let expected =
        std::fs::read_to_string(community_dir().join("thrustmaster-t3pm/gt-trail-braking.toml"))
            .unwrap();
    assert_eq!(text.replace("\r\n", "\n"), expected.replace("\r\n", "\n"));
}
