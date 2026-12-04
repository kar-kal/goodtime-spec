# ADR-0080: Remote workspace handles and artifact transfer

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

The worker protocol carried a raw local workspace path. A worker on another
host could not resolve that path, and command artifacts could not be returned to
the authority. Gate 10A needs a workspace handle, an upload contract, and a
download contract while preserving the local reference path.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `WorkspaceLocation` plus upload/download request kinds | Remote workspace handles; explicit artifact transfer; local default preserved | File payloads are buffered as hex | Chosen |
| Keep raw local paths | No protocol change | Cross-host execution impossible | Rejected |
| Mount a shared network filesystem | No protocol transfer | Operational dependency and no explicit contract | Deferred |
| Stream a tar workspace | Better for large trees | Larger protocol and lifecycle surface | Deferred |

## Decision

1. Replace the raw workspace string in test/command requests with
   `WorkspaceLocation::{Local, Remote}`.
2. Add `WorkspaceFile { path, content_hex }` and worker request kinds:
   - `Upload { handle, files }`
   - `Download { handle, paths }`
3. Add `gts-worker --workspace-root <path>`; remote handles resolve to
   `<root>/<handle>`. Handles and file paths reject absolute paths, parent
   traversal, and unsafe separators.
4. `RemoteTestRunner::with_remote_workspace(handle)` switches test/command
   requests to the handle; `upload_workspace` and `download_workspace` provide
   the transfer API.
5. The default remains `Local { path }`, so existing local worker behavior and
   tests are unchanged.
6. Artifact transfer is explicit in this slice; kernel semantic/effect
   integration and scope-aware upload are follow-ups.

## Assumptions

- A1: Hex file payloads are acceptable for the first contract; streaming is a
  later optimization.
- A2: The caller decides which workspace files to upload.
- A3: The worker workspace root is trusted local storage.

## Consequences

- Positive: A worker can execute against a handle instead of a local path.
- Positive: Commands can return generated artifacts through a typed contract.
- Positive: Local mode remains the default and is hash-compatible.
- Negative: Whole files are buffered as hex.
- Negative: Kernel semantic/effect paths do not upload scoped workspaces yet.
- Negative: No symlink or permission policy is defined for uploaded files.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | A remote workspace can be uploaded, executed, and downloaded | Runtime integration test | `remote_workspace_upload_executes_and_downloads_artifacts` | PASS |
| V-2 | Local workspace mode still works | Runtime worker suite | 27 worker tests | PASS |
| V-3 | The workspace still passes all suites | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Kernel semantic/effect workspace upload integration.
- Streaming or content-addressed workspace transfer.
- Symlink, permission, and quota policy for uploaded files.
- Cross-host artifact transport and retention.

## Rollback

Remove `WorkspaceLocation`, upload/download request kinds, and the remote
workspace mode; restore raw local paths. No event or bundle migration is
required.
