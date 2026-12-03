# ADR-0116: One-command install bootstrap and clean-room acceptance

- Status: accepted
- Date: 2026-12-03
- Validation: PASS

## Context

The v0.1.4 installer was tested only through the local archive branch:

- CI ran sh "$package/install.sh", which found bin/gts and returned before the
  remote download, checksum, and Sigstore code.
- The README described Sigstore as optional, while install.sh required cosign.
- The Windows install.ps1 only worked from an extracted archive.
- A fresh macOS or Linux user without cosign could not use the advertised
  one-line command.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Keep cosign as a prerequisite and document it | No new bootstrap code | Not one-command for clean machines | Rejected |
| Default to checksum-only | Works everywhere | Weakens supply-chain verification | Rejected |
| Auto-provision a pinned cosign, test the remote branch | One command without prerequisites; preserves Sigstore | Pinned verifier version needs maintenance | Chosen |
| Package-manager distribution | Best native UX | Needs Homebrew/Scoop/apt accounts and signing | Deferred |

## Decision

1. install.sh keeps Sigstore verification mandatory. When cosign is absent, it
   downloads cosign 3.1.6 for macOS arm64 or Linux x86_64 and verifies its
   pinned SHA-256 before use. GTS_ALLOW_CHECKSUM_ONLY=1 is the only explicit
   downgrade.
2. install.ps1 supports both an extracted archive and a remote bootstrap. The
   remote path resolves the latest release, verifies the zip SHA-256 and
   Sigstore bundle, provisions a pinned Windows cosign when needed, extracts,
   and delegates to the packaged installer.
3. tools/install_smoke.py exercises the remote install.sh branch against a
   local fake release and verifies checksum failure closes the install. It runs
   inside tools/verify.sh.
4. The release workflow runs the existing local archive install, a remote
   install.sh download with a local file base URL, the PowerShell local
   install, and the documented PowerShell Invoke-Expression remote path.
5. Release artifacts include root install.sh and install.ps1 plus Sigstore
   bundles, so releases/latest/download/install.* resolves.
6. Version 0.1.6 carries this installer change.

## Assumptions

- A1: The pinned cosign assets and checksums for 3.1.6 remain available.
- A2: Sigstore verification needs network access to Fulcio/Rekor at install
  time; the archive path remains available offline.
- A3: PowerShell 5.1+ accepts the documented irm ... | iex bootstrap.
- A4: Auto-provisioning cosign does not add a trust root beyond the repository
  and GitHub release channel already trusted for the installer itself.

## Consequences

- Positive: the macOS/Linux one-liner works on a clean machine.
- Positive: CI now tests the code path users actually run.
- Positive: Windows has a documented remote bootstrap with artifact checks.
- Negative: a pinned cosign version and three checksums need maintenance.
- Negative: first install downloads an additional binary.
- Negative: the Windows bootstrap script itself is not Authenticode-signed.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Remote shell install works without ambient cosign | tools/install_smoke.py | checksum-only local release; binaries and skill installed | PASS |
| V-2 | A bad checksum fails closed | tools/install_smoke.py | checksum mismatch and no binary installed | PASS |
| V-3 | Release workflow tests remote install | workflow review | Remote install smoke step | PASS |
| V-4 | PowerShell local and iex install paths work | Windows release job | PowerShell install smoke step in run 47086049990 | PASS |
| V-5 | Published one-liner works on a clean macOS shell | manual clean-PATH test | v0.1.6 latest install with no cosign on PATH: provisioned cosign, Sigstore Verified OK, `gts 0.1.6` | PASS |

## Revisit triggers

- cosign 3.1.6 is unavailable or has a security advisory.
- Homebrew/Scoop/apt distribution is added.
- Windows Authenticode signing becomes available.
- The installer needs offline verification.

## Rollback

Revert the installer and workflow commit. Users can still install from an
extracted release archive using the packaged install.sh or install.ps1.
