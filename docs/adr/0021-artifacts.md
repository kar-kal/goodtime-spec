# ADR-0021: Content-addressed evidence artifacts

- Status: accepted
- Date: 2026-11-29
- Validation: PASS

## Context

Review and semantic evidence currently reference mutable workspace paths plus a
hash. Deleting or replacing the path makes verification depend on local files,
and export cannot prove which bytes were reviewed.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Content-addressed artifact store | Immutable bytes, portable export, hash verification | Additional storage and copy on record | Chosen |
| Keep path references only | Simple | Fragile and not independently portable | Rejected |
| Embed artifacts in event rows | Self-contained | Bloats hash chain and event log | Rejected |
| External object store | Scalable | Deployment and credential complexity | Rejected |

## Decision

Store review reports, semantic reports, and captured command output in
`.goodtime/artifacts/sha256/<hash>`. Events keep the workspace path and hash for
human reference. Verification reads the path only when its bytes match; otherwise
it falls back to the content-addressed artifact.

## Assumptions

- A1: Artifact hashes are SHA-256 of exact bytes.
- A2: The local artifact directory is excluded from code evidence.
- A3: Atomic artifact writes are sufficient for concurrent readers.
- A4. Export can copy the artifact directory without trusting the live workspace.

## Consequences

- Positive: evidence survives path deletion and can be independently exported.
- Negative: storage grows; retention policy is deferred.
- Risk: whole-artifact substitution is detectable only through the event hash.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Artifact roundtrip verifies exact bytes | Unit test | artifact tests | PASS |
| V-2 | Corrupt artifact is rejected | Negative test | artifact test | PASS |
| V-3 | Review remains verifiable after source path deletion | Integration test | app test | PASS |
| V-4 | Semantic report remains verifiable after path deletion | Integration test | app test | PASS |
| V-5 | Artifact writes are atomic and concurrent-safe | Unit test | artifact test | PASS |
| V-6 | Artifacts do not enter tree digest | Scope test | existing scope tests | PASS |

## Revisit triggers

- Artifact retention or garbage collection becomes required.
- Evidence volume exceeds local storage expectations.
- Cross-machine signing is required.

## Rollback

Keep event hashes and workspace paths. Disable artifact fallback rather than
accepting unverified bytes.
