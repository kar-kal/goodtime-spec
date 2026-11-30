# Dependency security

Last audit: 2026-11-30.

## Current result

- `@opencode/plugin`: upgraded from 2.4.2 to 2.4.3.
- Non-forced `npm audit fix` plus the final overrides: 35 net package removals and moderate audit findings reduced from 24 to 21.
- Explicit overrides keep `gcp-metadata` at 8.1.4 and resolve `gaxios` to the compatible patched 7.3.1; no package-version downgrade is retained.
- Remaining findings: 21 moderate package entries from two upstream advisories, 0 high, 0 critical.
- All remaining findings propagate through the upstream `@opencode/util` npm toolchain; none currently has an npm-reported fix.

No `overrides` are used for `glob` or `minimatch`. Their latest major versions are
outside the versions pinned by OpenCode and have not been validated against the
plugin runtime.

## Reproduce

```bash
npm ci
npm audit
npm run typecheck
npm test
npm run test:live
```

`npm test` includes a dependency-policy regression that keeps the manifest,
lockfile, installed plugin, minimum patched version, and approved transitive
`gaxios`/`gcp-metadata` resolutions synchronized.

## Risk acceptance and revisit triggers

The remaining transitive moderate advisories are accepted for the local reference
adapter until upstream OpenCode publishes compatible fixes. Re-run the audit and
typecheck/unit/live suite when any of the following occurs:

- `@opencode/plugin` or `@opencode/util` is upgraded.
- npm reports a high or critical finding.
- A fix or new moderate advisory affects `gaxios`, `gcp-metadata`, `glob`, `minimatch`, or the npm CLI dependency chain.
- The adapter is published or exposed to untrusted workspaces.
