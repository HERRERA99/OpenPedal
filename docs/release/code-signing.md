# Code signing study (Q7)

**Status:** study, no decision yet. **Date:** 2026-11-27.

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
- The public repository URL. `Cargo.toml` says
  `github.com/openpedal/openpedal`; confirm it.

Sources: [SAC FAQ](https://support.microsoft.com/windows/smart-app-control-faq-285ea03d-fa88-4d56-882e-6698afdb7003),
[Smart App Control for developers](https://learn.microsoft.com/windows/apps/develop/smart-app-control/overview),
[SmartScreen reputation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation),
[SignPath Foundation](https://signpath.org/), [SignPath terms](https://signpath.org/terms),
[SignPath for open source](https://about.signpath.io/product/open-source),
[Artifact Signing pricing](https://azure.microsoft.com/pricing/details/artifact-signing/).
