# Evidence model

## Observations

A test observation records the exact argv, exit code, output hash, bound test
file hash, scenario hash, commit and workspace tree digest. Only review,
operator, or meta actors may write observations.

Red evidence is mandatory before a code node starts. It must match the current
verifier and test file.

## Freshness

The tree digest covers tracked and untracked-not-ignored files in a git worktree,
or a deterministic walk outside git. Runtime state, review reports, build output,
and common caches are excluded. Any included content change makes observations
and semantic evidence stale.

## Semantic evidence

Code runs require a mutation report whose requirements match the event and whose
mutant ids are unique. Killed mutants pass directly. Surviving mutants need a
latest `equivalent` or `accepted` review event; `test_gap` and `unknown` keep
R16 red. `no_tests` and `other` cannot be reviewed away. Reviews are append-only
events bound to provider, mutant, tree digest, reason, and reviewer. A stale
provider or unknown mutant rejects review.

Docs runs require an owner/reason exemption bound to the current tree.

## Review

Review reports must live outside the evidence scope, for example under
`reviews/`. The event stores their SHA-256 and delivery re-reads the file.
