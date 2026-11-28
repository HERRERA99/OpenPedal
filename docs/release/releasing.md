# Releasing OpenPedal

Releases are built and published by GitHub Actions when a version tag is
pushed (`.github/workflows/release.yml`). The app updates itself from them
(ADR-0015).

## One-time setup (maintainer)

1. **Update signing key.** It was generated on 2026-11-27 with:
   ```powershell
   cargo run -p openpedal-cli -- release keygen --private $env:USERPROFILE\.openpedal\update-signing.key
   ```
   The public half is in `assets/update-public-key.txt` and is compiled into
   the app. **Back up the private key offline.** Losing it breaks automatic
   updates for every installed copy.
2. **Repository secret** with the private key, so CI can sign:
   ```powershell
   gh secret set OPENPEDAL_UPDATE_KEY --repo HERRERA99/OpenPedal < $env:USERPROFILE\.openpedal\update-signing.key
   ```
3. **Code signing** (optional until Q7 is resolved): see
   [code-signing.md](code-signing.md). The workflow marks where the SignPath
   steps go.

## Cutting a release

1. Pick the version ([SemVer](https://semver.org/)): `X.Y.Z` for stable,
   `X.Y.Z-beta.N` for a pre-release (never offered by the updater).
2. Set it in the root `Cargo.toml` (`[workspace.package] version`) and run
   `cargo check` to refresh `Cargo.lock`.
3. In `CHANGELOG.md`, rename `## [Unreleased]` to
   `## [X.Y.Z] – YYYY-MM-DD` and add an empty `## [Unreleased]` above it.
   That section becomes the GitHub Release notes.
4. If dependencies changed: `python -I tools/third_party_notices.py`.
5. Commit, then tag and push:
   ```powershell
   git tag vX.Y.Z
   git push origin main vX.Y.Z
   ```
6. The workflow checks that the tag matches `Cargo.toml` and runs every
   check. It then builds the MSI and the portable ZIP, signs and verifies
   `latest.json`, and publishes the release with:
   `OpenPedal-X.Y.Z-x64.msi`, `OpenPedal-X.Y.Z-x64-portable.zip`,
   `latest.json`, `latest.json.sig`, `SHA256SUMS`.
7. Installed copies with update checks on see the new version within a day.
   "Check now" in Settings finds it at once.

## Trying a release locally

```powershell
python -I tools/build_msi.py
python -I tools/package_release.py
$env:OPENPEDAL_UPDATE_KEY = Get-Content $env:USERPROFILE\.openpedal\update-signing.key
target\release\openpedal.exe release sign dist\latest.json
target\release\openpedal.exe release verify dist\latest.json
```

## For the website

The landing page ([website.md](../website.md)) picks up a new release by
itself: it reads the GitHub API for the latest release and links the MSI,
the ZIP and `SHA256SUMS`. Nothing to do on release, as long as the asset
names keep the `OpenPedal-X.Y.Z-x64.msi` / `-portable.zip` pattern.

- The download card shows a **"Made with Slint"** link. The app already
  shows the `AboutSlint` widget (Settings → About), which is enough for the
  Slint Royalty-free License, but the mention on the page is good practice.
- Until releases are code-signed, the page explains that Windows may warn
  about the installer and links `SHA256SUMS`. Update that text and the FAQ
  once releases are signed.
