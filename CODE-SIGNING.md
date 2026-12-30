# Code signing policy

**Status: unsigned development release.** No certificate, SignPath account,
approval, or signed Windows executable is represented as already obtained.
A public repository and verified GitHub commit do not themselves sign an EXE.

## Proposed free open-source signing process
The project owner should apply to [SignPath Foundation](https://signpath.org/)
after the source and an unsigned release are publicly available, and confirm
eligibility under its [terms](https://signpath.org/terms). If accepted, publish
the provider's required attribution on the public home and download pages:
free code signing provided by [SignPath.io](https://about.signpath.io/), with
certificate by [SignPath Foundation](https://signpath.org/). Do not claim
provider sponsorship until acceptance.

## Maintainer responsibilities

ReelScale is maintained by one developer, [justeric-sudo](https://github.com/justeric-sudo).
- Author / committer: justeric-sudo.
- Reviewer of outside contributions: justeric-sudo.
- Release and signature approver: justeric-sudo.

The maintainer confirms that GitHub two-factor authentication is enabled.
SignPath multi-factor authentication, service approval, and signing setup are
not yet complete. Outside contributions must be reviewed by the maintainer
before merging. All signing requests require manual release approval; no
automatic signature approval is intended. Repository branch and tag
protection must be checked and configured before requesting signatures.
See [Privacy policy](PRIVACY.md) and [Security policy](SECURITY.md).

## Automatic preview publication

The [published v0.9.1 preview](https://github.com/justeric-sudo/ReelScale-Rust/releases/tag/v0.9.1)
is unsigned. For future versions, a new, deliberately created tag of the form
`vMAJOR.MINOR.PATCH` on reviewed main-branch history is the maintainer's
publication decision. The tag must match Cargo.toml's package version.

The Windows portable build workflow performs the existing tests, builds and
attests the portable package, and runs the Windows terminal smoke job.
Only after both jobs pass, a separate tag-only publication job verifies the
source commit, SHA-256 manifest and ZIP, then creates a new unsigned GitHub
pre-release with the portable archive and SHA256SUMS.txt. It never updates an
existing release, and ordinary main-branch pushes, pull requests and forced
tag moves do not publish. The manually dispatched Publish unsigned preview
workflow remains available for deliberately selected unsigned builds.

This automatic publication mode is for unsigned previews only. Once SignPath
is approved and signed releases are ready, set the repository Actions
variable `REELSCALE_SIGNED_ONLY` to `true` before creating further
version tags. Do not run the manual unsigned publication workflow for signed
release versions. Signing requests and signed-release approval remain manual
under the service's terms. At that point review the signed-release publishing
job and the provider policy before enabling any new signed-publication flow.

## Build and signing
1. Create a public GitHub repository and upload the contents of the source
   folder, including hidden .github files, Cargo.lock and all license notices.
   Do not upload tools/, Data/, Output/, private keys, passwords or media.
2. Review the source; publish an unsigned release using the GitHub workflow.
   The workflow builds both Windows executables on GitHub-hosted runners using
   the locked Cargo dependency graph and tests the release. Build provenance is
   an attestation, not Windows Authenticode.
3. Apply to SignPath. If approved, install its GitHub app and create the
   organization/project, signing policy and artifact configuration for TWO
   project-owned executable files, ReelScale-gui.exe and ReelScale-terminal.exe,
   at the root of a ZIP. Do not sign downloaded upstream engines.
4. Configure a GitHub environment called release-signing with restricted
   deployable tags and required reviewers where available. In that environment
   set these values as variables: SIGNPATH_ORGANIZATION_ID,
   SIGNPATH_PROJECT_SLUG, SIGNPATH_POLICY_SLUG. Add SIGNPATH_API_TOKEN as a
   secret. Never include signing credentials in source or artifacts.
5. The optional signing workflow uploads the just-built two EXEs as an artifact
   and submits them for provider approval. On success it downloads the signed
   executables, creates a portable ZIP and generates new hashes.
6. Verify both signed executables on a clean Windows machine using PowerShell:
   Get-AuthenticodeSignature .\ReelScale-gui.exe
   Get-AuthenticodeSignature .\ReelScale-terminal.exe
   Check status Valid and the expected publisher. Verify published SHA-256
   hashes. Do not replace signed files after verification. Publish the signed ZIP
   and matching checksums, not the unsigned intermediate artifact.

Provider and workflow reference:
https://docs.signpath.io/trusted-build-systems/github
https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations

Authenticode signatures can establish publisher identity and integrity; they
do not guarantee SmartScreen reputation, Defender acceptance or every user's
organization policy. Signing service eligibility and fees can change.
