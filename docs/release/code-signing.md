# Code signing study (Q7)

**Status:** decided: SignPath Foundation (2026-12-01). The repository side
is ready (below); the application is the maintainer's step.
**Date:** 2026-11-27, updated 2026-12-01.

## Ready in the repository (2026-12-01)

- [code-signing-policy.md](code-signing-policy.md), with the attribution
  line, team roles and privacy statement SignPath requires, linked as
  "Code signing policy" from the README, the website's download section and
  footer. [PRIVACY.md](../../PRIVACY.md) lists every network access.
- Both executables carry `ProductName = OpenPedal` and the release version
  (the CLI got its own `build.rs`); SignPath checks this metadata.
- `.github/workflows/release.yml` builds the executables once, sends them to
  SignPath, packs the signed ones into the MSI (`build_msi.py --no-cargo`)
  and signs the MSI. The steps run only when the repository variable
  `SIGNPATH_ORGANIZATION_ID` exists, and check the signatures afterwards.
- Artifact configurations to paste into SignPath: `.signpath/exes.xml` and
  `.signpath/msi.xml`; signing policy slug `release-signing`.

## Maintainer checklist

1. Turn on MFA for GitHub (and later SignPath) for everyone with write
   access, and keep the `main` ruleset requiring reviews for pull requests.
2. Apply at <https://signpath.org/apply> with: project name OpenPedal,
   repository URL, licence `MIT OR Apache-2.0` (OSI-approved, no commercial
   dual licensing), homepage <https://herrera99.github.io/OpenPedal/>, the
   policy URL, the release page, and a short description (open-source
   Windows tool to configure sim-racing pedals; uses vJoy/HidHide).
3. Once accepted, in SignPath: create the project, the artifact
   configurations `exes` and `msi` from `.signpath/`, and the signing policy
   `release-signing` with manual approval and the GitHub trusted build
   system. Add the GitHub repository variables `SIGNPATH_ORGANIZATION_ID`
   and `SIGNPATH_PROJECT_SLUG` and the secret `SIGNPATH_API_TOKEN`.
4. Release a version: approve the two signing requests in SignPath when the
   workflow waits. Then update the SmartScreen notes in the README and the
   website FAQ.

## Why it matters

- **Smart App Control (SAC)** blocks unknown, unsigned code by default, and
  it checks every executable, not only downloaded ones. Users cannot exempt a
  single app. When Microsoft's cloud cannot predict that an app is safe, SAC
  still lets it run if it is signed with a certificate from a CA in the
  Microsoft Trusted Root Program. This blocked our own builds on the
  maintainer's machine (os error 4551, see `development.md`).
- **SmartScreen** warns on new downloads until the file or the publisher
  certificate builds a reputation. EV certificates no longer skip this.
- So **every** shipped binary must be signed: `OpenPedal.exe`,
  `openpedal-cli.exe` and the MSI. vJoy and HidHide are signed by their own
  publishers.

## Options

| Option | Cost | Publisher shown | Fit for OpenPedal |
| --- | --- | --- | --- |
| **SignPath Foundation** (free OSS program) | Free | "SignPath Foundation" | Good: needs a public repo, a fully automated CI build (we have GitHub Actions), MFA for every team member, a published code-signing policy and an attribution line. **To check:** its "approved license, no dual-licensing" rule against our `MIT OR Apache-2.0`. |
| **Azure Artifact Signing** (formerly Trusted Signing) | Monthly fee per tier (Basic: 5,000 signatures/month). Billing starts when the account is created. | Our own name, after identity validation | Good technically (`signtool`/GitHub Action integration). Price and individual-developer eligibility were not visible without signing in: **to check** in the Azure portal. |
| Classic OV certificate (e.g. an "open source" OV offer from a CA) | Paid yearly, with a hardware or cloud key | Our own name | Works, but costs money and key handling is manual. Reputation starts at zero. |
| Microsoft Store (MSIX) | Store developer account | Store-signed | Avoids SmartScreen most simply, but it is a different packaging and distribution model. Consider it after 1.0. |

## Recommendation

1. Apply to the **SignPath Foundation** program once the GitHub repository is
   public and the CI `msi` job is green. Before applying, confirm the
   dual-license question with them.
2. If SignPath is not possible, price **Azure Artifact Signing** Basic in the
   portal and check eligibility for an individual maintainer.
3. Either way: sign in CI only (never on a developer machine), with
   timestamping, and sign the two executables before WiX packs them, then
   sign the MSI. Publish `docs/release/code-signing-policy.md` (who can
   trigger a signed release, and how).

## Open items

- Who the maintainer(s) are, and their MFA (needed for any program).
- Public repository: https://github.com/HERRERA99/OpenPedal (public since
  2026-11-27).

Sources: [SAC FAQ](https://support.microsoft.com/windows/smart-app-control-faq-285ea03d-fa88-4d56-882e-6698afdb7003),
[Smart App Control for developers](https://learn.microsoft.com/windows/apps/develop/smart-app-control/overview),
[SmartScreen reputation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation),
[SignPath Foundation](https://signpath.org/), [SignPath terms](https://signpath.org/terms),
[SignPath for open source](https://about.signpath.io/product/open-source),
[Artifact Signing pricing](https://azure.microsoft.com/pricing/details/artifact-signing/).
