# ADR-0113: OpenCode zero-config install and version/signing policy

- Status: accepted (installer prerequisite superseded by ADR-0116; adapter path and review agent superseded by ADR-0117)
- Date: 2026-12-03
- Validation: PASS

## Context

ADR-0112 installed the OpenCode adapter, but users still had to edit
`opencode.jsonc` manually. The adapter package version also drifted from the
workspace version, and the release installers were not signed.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Add `gts opencode install` with a safe JSONC merge | One command registers the adapter and review agent | JSON comments are not preserved (backup is written) | Chosen |
| Tell users to edit the config manually | No code | Poor onboarding and easy misconfiguration | Rejected |
| Auto-edit the config silently from the shell installer | One less command | Unsafe, especially outside a project root | Rejected |
| Require cosign by default in the installer | Signature verification by default | cosign must be installed | Chosen |

## Decision

1. Add `gts opencode install [--config] [--adapter] [--binary] [--dry-run]`.
2. Parse JSONC with `json5`, merge the plugin and `review` agent, preserve
   unrelated keys, and write `opencode.jsonc.bak` before replacing the file.
3. Install the adapter at `~/.agents/skills/goodtime-spec/opencode`; ADR-0117 later moved it to `$PREFIX/share/goodtime-spec/opencode`; commands
   use the installed adapter by default and fall back to a source checkout.
4. Require `cosign` for installer archive verification by default; ADR-0116 later
   auto-provisions a pinned cosign when it is absent;
   `GTS_ALLOW_CHECKSUM_ONLY=1` is the explicit checksum-only fallback.
5. Sign `install.sh` and `install.ps1` alongside archives, and test that the
   adapter version equals the workspace version.
6. Keep macOS notarization and Windows code signing as external release work.

## Assumptions

- A1: OpenCode reads project-level `opencode.jsonc`/`opencode.json`.
- A2: A JSONC parse/serialize round trip is acceptable because the original is
  backed up.
- A3: Users who cannot install cosign can opt into checksum-only explicitly.

## Consequences

- Positive: One command wires the adapter, review agent, binary, and workspace.
- Positive: Existing plugins/agents are preserved; a backup exists.
- Positive: Adapter and workspace versions cannot drift silently.
- Negative: Comments in `opencode.jsonc` are lost on rewrite.
- Negative: cosign is a prerequisite for the default installer.
- Negative: Code signing certificates remain outside the repository.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Install merges without duplicating the plugin | Unit test | `updates_the_existing_plugin_without_duplicating_it` | PASS |
| V-2 | Existing keys and the review agent are preserved | Unit test | `preserves_existing_config_and_adds_plugin_and_review_agent` | PASS |
| V-3 | Adapter and workspace versions match | Python test | `test_release_versions` | PASS |
| V-4 | Installers are signed with the archives | Release workflow inspection | `sigstore_release.py` includes `.sh`/`.ps1` | PASS |

## Revisit triggers

- A JSONC-preserving editor is adopted.
- OpenCode changes its config schema or plugin discovery.
- Code-signing certificates are available.
- cosign becomes unavailable or a different verifier is adopted.

## Rollback

Remove the `opencode` subcommand and adapter merge module, restore manual
configuration, and make the installer checksum-only again.
