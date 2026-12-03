# ADR-0045: Stateless HMAC capability tokens, audit hardening, and streaming bundle verification

- Status: accepted (superseded in part by ADR-0110)
- Date: 2026-12-01
- Validation: PASS

## Context

After Gate 6–8 and `ADR-0044`, four local architectural gaps remained in the
audit backlog at the time:
1. `adapters/opencode` did not yet expose `worktree_sync` and `worktree_reconcile.strategy`.
2. `gts-capability` relied solely on local `.goodtime/grants.json` without a stateless token path for remote/multi-host workers.
3. Policy changes did not emit fact events, broad `--reinclude` patterns and crash-left `gc-*` trash lacked automated warnings/cleanup, and Ed25519 key revocation had no local revocation registry.
4. Compressed `.tar.gz` bundle verification extracted the full workspace (up to 8 GiB) to a temporary directory.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Implement all four hardening primitives cleanly across `gts-capability`, `gts-evidence`, `gts-app`, and `adapters/opencode` | Zero-extraction streaming bundle verification, stateless HMAC-SHA256 tokens, full policy/trash/key-revocation auditability, full OpenCode tool parity | Requires maintaining `assess_with_tree` alongside `assess` | Chosen |
| Defer until remote runners or key-rotation PKI are built | Zero short-term code change | Leaves known local audit, disk-overhead, and adapter parity gaps open | Rejected |

## Decision

1. **OpenCode adapter parity**: expose `worktree_sync` and `worktree_reconcile.strategy` in `adapters/opencode/src/tools.ts`.
2. **Stateless capability tokens**: add `StatelessCapabilityAuthority` in `gts-capability` using RFC 2104 HMAC-SHA256 (`gts-tok.v1.<payload_hex>.<mac_hex>`), constant-time verification, key-id rotation, TTL expiration, and token/key revocation.
3. **Audit & hygiene hardening**:
   - Emit `EventBody::PolicyChanged` on `App::set_policy` value changes.
   - Surface broad `--reinclude` pattern warnings and crash-left `gc-*` trash warnings in `App::doctor`, and add `App::cleanup_artifact_trash`.
   - Add `.goodtime/revoked_keys.json` (`App::revoke_public_key`) checked fail-closed during bundle and file signature verification.
4. **Streaming `.tar.gz` verification**: add `stream_verify_archive` in `bundle_archive.rs`, `tree_snapshot_from_files` + `assess_with_tree` in `gts-evidence`, and `verify_bundle_streamed` in `bundle.rs` so workspace files are hashed in a single streaming pass without writing workspace trees to disk.

## Assumptions

- A1: Stateless HMAC secrets (`>= 16` bytes) are provisioned out-of-band to trusted issuers and verifiers.
- A2: Content-addressed `.goodtime/artifacts/` inside a compressed bundle remain small enough to stage for `assess_with_tree` while general workspace files are hashed purely in stream.

## Consequences

- Positive: Compressed bundle verification no longer requires up to 8 GiB of temporary workspace extraction.
- Positive: Policy mutations, key revocations, and leftover trash are explicit and auditable.
- Negative: Remote runners still need transport-level integration to pass `gts-tok.v1` tokens end-to-end.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Stateless HMAC tokens verify across authorities and fail closed on tamper/mismatch/revocation | Unit test | `stateless_hmac_tokens_verify_across_authorities_and_fail_closed` | PASS |
| V-2 | PolicyChanged, broad reinclude warning, trash cleanup, and key revocation work end-to-end | Unit test | `policy_audit_reinclude_warning_trash_cleanup_and_key_revocation` | PASS |
| V-3 | Compressed bundle roundtrip passes via streaming verification without workspace extraction | CLI integration test | `cli_compressed_bundle_roundtrip` | PASS |
| V-4 | OpenCode adapter exposes `worktree_sync` and `worktree_reconcile.strategy` | Adapter test | `adapters/opencode/tests/tools.test.ts` | PASS |

## Revisit triggers

- Remote/containerized execution backends wire `StatelessCapabilityAuthority` into host transport.
- Hardware-backed signing or OCSP/CRL-style remote key distribution replaces `.goodtime/revoked_keys.json`.

## Rollback

Revert `StatelessCapabilityAuthority`, `PolicyChanged`, `cleanup_artifact_trash`,
`revoke_public_key`, `verify_bundle_streamed`, and `worktree_sync` in `tools.ts`.
