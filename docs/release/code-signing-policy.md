# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io),
certificate by [SignPath Foundation](https://signpath.org).

> **Status:** application to the SignPath Foundation program in preparation
> (see [code-signing.md](code-signing.md)). Until it is approved, releases are
> not signed, and this page describes how they will be.

## What is signed

Every official release published at
<https://github.com/HERRERA99/OpenPedal/releases>:

- `OpenPedal.exe` (the app) and `openpedal-cli.exe` (the command-line tool),
  inside the MSI and the portable ZIP;
- the installer `OpenPedal-<version>-x64.msi`.

Only binaries built from this repository's source are signed. Third-party
programs that OpenPedal can install for you (vJoy, HidHide) are signed by
their own publishers and are never re-signed by us.

## How a release is signed

1. A maintainer pushes a version tag (`vX.Y.Z`). The
   [release workflow](../../.github/workflows/release.yml) runs on
   GitHub-hosted runners, from the tagged commit only.
2. It runs every check (format, lint, translations, tests), builds the two
   executables and submits them to SignPath.
3. **An approver confirms each signing request by hand** in SignPath.
   Nothing is signed automatically.
4. The signed executables are packed into the MSI, which is signed the same
   way, then published with `SHA256SUMS` and the Ed25519-signed update
   manifest (ADR-0015).

No signing key ever exists on a developer machine or in this repository: the
certificate's key is held by SignPath. The product name of every signed file
is `OpenPedal` and its version is the release version; SignPath checks both.

## Team roles

| Role | Who | Responsibility |
| --- | --- | --- |
| Committers and reviewers | Members with write access to [HERRERA99/OpenPedal](https://github.com/HERRERA99/OpenPedal) | Commit to the repository. Every change from anyone else (pull requests) is reviewed by one of them before it is merged |
| Approvers | The repository owner, [HERRERA99](https://github.com/HERRERA99) | Approve each signing request in SignPath |

All team members use multi-factor authentication for GitHub and for
SignPath. The `main` branch is protected by a ruleset.

## Privacy

This program will not transfer any information to other networked systems
unless specifically requested by the user or the person installing or
operating it. Details, including the optional update check and driver
downloads: [PRIVACY.md](../../PRIVACY.md).

## Reporting a problem

If you find a signed file that you think was not built from this repository,
or that misbehaves, report it as described in [SECURITY.md](../../SECURITY.md).
We will help SignPath investigate any complaint.
