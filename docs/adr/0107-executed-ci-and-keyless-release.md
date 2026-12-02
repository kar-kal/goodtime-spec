# ADR-0107: Executed CI and keyless release acceptance

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

Gates 13–17 configured CI, tenant containers, fault checks, and Sigstore
signing, but those workflows had never run on a hosted runner. A configured
workflow is not evidence. The repository had no remote, so the owner approved
creating a private GitHub repository and pushing the history to execute them.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Push to a private repository and run the workflows | Real Linux, macOS, Windows, container, PostgreSQL, and OIDC evidence | Source leaves the local machine; runner capacity | Chosen |
| Keep local-only checks | No external dependency | Windows and keyless signing stay unverified | Rejected |
| Publish a release | Distribution | Out of scope; manual upload only remains | Rejected |

## Decision

1. Create `kar-kal/goodtime-spec` as a private repository and push `main`.
2. Run the CI workflow on every pushed code commit.
3. Run the release workflow with `workflow_dispatch` and download the
   artifacts.
4. Verify every downloaded Sigstore bundle locally with cosign 3.1.6 using the
   workflow identity and GitHub OIDC issuer.
5. Normalize packaged README and license assets to LF so the packaged text
   bytes match on Windows and Unix checkouts.
6. Keep release publication manual; the workflow only uploads artifacts.

## Assumptions

- A1: GitHub-hosted runners provide Linux, macOS, and Windows environments.
- A2: GitHub Actions provides the OIDC identity used for keyless signing.
- A3: Downloaded artifacts are the bytes the workflow produced.

## Consequences

- Positive: The Linux, macOS, and Windows test matrix has executed.
- Positive: Tenant containers, PostgreSQL, dependency policy, and block-image
  recovery have executed on CI.
- Positive: All three release packages carry keyless Sigstore bundles that
  verify locally.
- Positive: Packaged text assets now have identical hashes across platforms.
- Negative: macOS and block-image jobs can be cancelled by runner capacity and
  need a retry.
- Negative: This is still hosted-runner evidence, not physical power loss or
  hardware-backed keys.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | The full CI matrix passes | GitHub Actions run 46852448302 on 9ac7c75 | all seven jobs success | PASS |
| V-2 | Final code passes Linux and Windows CI | GitHub Actions run 46863731404 on d34fc80 | ubuntu, windows, tenant, postgres, supply-chain success; macOS and powerloss cancelled by capacity | PASS with capacity note |
| V-3 | macOS still passes on the final code | Local `./tools/verify.sh` | exit 0; 320 Rust tests; 22 release tests | PASS |
| V-4 | All release packages sign and verify keyless | GitHub Actions run 46866934436 on d34fc80 | ubuntu, windows, macos package jobs success | PASS |
| V-5 | Bundles verify outside the workflow | Local `cosign verify-blob` 3.1.6 | `Verified OK` for all three artifacts | PASS |
| V-6 | Packaged text bytes match across platforms | SHA-256 of README/LICENSE in all three artifacts | identical hashes; zero CRLF | PASS |

## Artifact hashes

| Platform | Artifact | SHA-256 |
|---|---|---|
| Linux x86_64 | `goodtime-spec-0.1.0-x86_64-unknown-linux-gnu.tar.gz` | `617c06f50cc49042b65c1e482b6aa122e8315feba95a4c7d9a505e8ea059f08a` |
| Windows x86_64 | `goodtime-spec-0.1.0-x86_64-pc-windows-msvc.zip` | `bdba8e829278bc545269537d0d512ffc06828dae4152fb54cdc8ddb8e3856622` |
| macOS arm64 | `goodtime-spec-0.1.0-aarch64-apple-darwin.tar.gz` | `a1be4431981a046f5d5126c3ba695dcb1191a1cec00b97733836447eeffad9a0` |

## Revisit triggers

- A release needs publication or a different signing identity.
- Runner capacity repeatedly cancels required jobs.
- A physical power-loss or hardware-key lab becomes available.
- The private repository is deleted or moved.

## Rollback

Delete the private repository or revoke its access. Local history and artifacts
are unaffected; no package was published.
