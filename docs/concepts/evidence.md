# Evidence model

## Observations

A test observation records the exact argv, exit code, output hash, bound test
file hash, scenario hash, commit and workspace tree digest. Only review,
operator, or meta actors may write observations.

Red evidence is mandatory before a code node starts. It must match the current
verifier and test file. Custom runners and external tests are denied unless the
run policy explicitly enables them. Only meta/operator actors may change that
policy, and a downgrade that conflicts with existing bindings is rejected.

## Freshness

The tree digest covers tracked and untracked-not-ignored files in a git worktree,
or a deterministic walk outside git. The run scope supports include, exclude, and
precise reinclude globs. Conventional build/cache paths are excluded by default.
Safety paths (`.git`, `.goodtime`, lock files, and `reviews`) can never be
re-included. Any effective file-set or content change makes observations and
semantic evidence stale.

## Semantic evidence

Code runs require a mutation report whose requirements match the event and whose
mutant ids are unique. Killed mutants pass directly. Surviving mutants need a
latest `equivalent` or `accepted` review event; `test_gap` and `unknown` keep
R16 red. `no_tests` and `other` cannot be reviewed away. Reviews are append-only
events bound to provider, mutant, tree digest, reason, and reviewer. A stale
provider or unknown mutant rejects review.

Docs runs require an owner/reason exemption bound to the current tree. The
exemption event records the reason and owner, and `gts report --proof` exposes
them as first-class audit entries.

Research and Operation runs can attest an external snapshot. The snapshot bytes
are stored in the content-addressed artifact store, so exported bundles can
verify the attestation offline even when the snapshot path is outside the
evidence scope. A live snapshot file that exists but does not match its recorded
hash still makes the evidence stale.

## Observed gate execution

`semantic run` executes a gate outside the workspace lock. It requires an absent
out-of-scope report path, captures the tree and declarations before execution,
and records nothing unless the gate exits 0, leaves the tree and declarations
unchanged, and writes a valid report. The event stores exact argv, exit code,
output hash, truncation flag, timestamp, report hash and `observed` strength.
`semantic record` remains the `attested` path.

## Diagnostic projection

The assessment derives per-node workflow state, per-test
current/stale/failing/untested state, and per-semantic provider freshness,
strength, survivor count, and unresolved findings. `report`, `next`, and
`doctor` consume this same projection; none stores a second result.

## Review

Review reports must live outside the evidence scope, for example under
`reviews/`. The event stores their SHA-256, tree digest, reviewer, node and round.
Delivery re-reads the file and requires enough current-tree passing reviews: one
for Light/Standard and two distinct reviewers for Strict. Any current-tree fail
vetoes the round.
