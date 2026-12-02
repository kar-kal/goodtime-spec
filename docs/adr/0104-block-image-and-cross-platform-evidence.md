# ADR-0104: Block-image reattach and cross-platform build evidence

- Status: accepted
- Date: 2026-12-02
- Validation: PASS

## Context

Gate 17 needs evidence beyond process exit: a filesystem/block-layer reattach,
Windows runtime coverage, and cross-platform build hashes. A Linux VM with
device-mapper is not available on the local macOS host, so this slice uses a
macOS disk image and delegates Windows execution to the CI matrix.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| macOS disk image + forced detach/reattach | Real filesystem remount after an interrupted commit | Not a VM or physical power cut | Chosen for local evidence |
| Linux VM with dm-flakey | Stronger block-layer fault | Requires Linux root, VM image, and device-mapper | Deferred |
| Process crash only | Already available | Does not exercise remount/recovery | Rejected as sufficient |
| Compare binaries across platforms | Cross-platform build evidence | Cross-platform binaries are not expected to be identical | Chosen as hash collection, not equality |

## Decision

1. Add `gts-store-verify` helper: load a store, accept either the original or
   committed state, require no journal residue, and reject mixed state.
2. Add `tools/powerloss_image.sh`:
   - create an APFS disk image with `hdiutil`;
   - crash the store helper at `after-journal`;
   - force detach and reattach;
   - require either the original state with zero events or the committed state
     with one event, and no journal residue.
3. Add `tools/cross_platform_hashes.py` to record binary SHA-256, size, target,
   and rustc version.
4. Run the image check in a macOS CI job and collect a hash artifact in each
   CI matrix entry.
5. Keep Windows runtime tests in the existing matrix; local Windows evidence is
   compile/Clippy only.
6. Treat real VM/device power loss as an explicit residual risk, not a proven
   property.

## Assumptions

- A1: A forced image detach approximates a block-layer interruption but does
  not model device write caches.
- A2: Losing the uncommitted journal and retaining the original state is safe;
  a committed state must contain exactly one event.
- A3: Cross-platform hashes are evidence, not a reproducibility equality claim.

## Consequences

- Positive: Remount/recovery is exercised on a real filesystem image.
- Positive: Mixed states are rejected by the verification helper.
- Positive: Build hashes are collected for every CI platform.
- Negative: No VM, dm-flakey, or physical power-cut evidence.
- Negative: Windows runtime behavior is only proven in CI.
- Negative: Cross-platform hashes may differ by design.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Crash + force detach/reattach never exposes mixed state | `tools/powerloss_image.sh` | `name=initial events=0 journal=false` local run | PASS |
| V-2 | Build hashes are recorded correctly | Python test | `test_release_hashes` | PASS |
| V-3 | Windows and macOS jobs are configured | CI workflow inspection | matrix + `powerloss-image` job | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Linux VM with dm-flakey or a power-cut lab.
- Windows runtime test failures or path regressions.
- Cross-platform reproducibility policy.
- Block-image filesystem changes.

## Rollback

Remove the helpers, scripts, and CI jobs. Store and journal formats are
unchanged.
