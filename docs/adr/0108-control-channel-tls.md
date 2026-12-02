# ADR-0108: TLS and mutual TLS for the control channel

- Status: superseded by ADR-0111
- Date: 2026-12-02
- Validation: PASS

## Context

ADR-0100 introduced a framed TCP control channel with HMAC
challenge-response, versioned grants, ACKs, and reconnects. The transport was
plain TCP and the secret was distributed out of band. That protects message
authenticity but not confidentiality or server identity, and it leaves the
channel open to on-path modification before authentication.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| TLS with a caller-supplied CA, optional client certificates | Confidentiality and server identity without a PKI service dependency | Certificate provisioning and rotation are operational work | Chosen |
| TCP + HMAC only | No certificate infrastructure | No confidentiality or server authentication | Rejected for production |
| Noise protocol | Strong handshake without X.509 | New protocol and tooling | Deferred |
| TLS via a service mesh | Central policy | External dependency | Deferred |

## Decision

1. Add `TlsServerOptions` and `TlsClientOptions` with PEM certificate, key,
   CA, and optional client certificate material.
2. Make `ControlServer::bind` and `NetworkControlClient::attach` take TLS
   options; remove the plaintext constructors.
3. Use rustls 0.23 with the `ring` provider, TLS 1.2/1.3, and a caller-pinned
   root CA. No system trust store is assumed.
4. When `client_ca_pem` is present, require a client certificate (mutual TLS).
   A client certificate and key must be supplied together.
5. Keep the HMAC challenge-response inside TLS, so both transport identity and
   message authentication are checked.
6. Keep read/write timeouts and fail-closed behavior; a failed handshake or
   authentication never marks the runner connected.
7. Test server-auth TLS with mutual authentication and rejection of a client
   without a certificate.

## Assumptions

- A1: The deployment distributes the CA certificate and client credentials
  through an out-of-band channel.
- A2: The server name matches a SAN in the server certificate.
- A3: Certificate rotation is an operator responsibility until automated.

## Consequences

- Positive: The control channel is confidential and the server is
  authenticated.
- Positive: Mutual TLS binds client identity in addition to the HMAC secret.
- Positive: There is exactly one control transport, so plaintext cannot be
  selected by mistake.
- Negative: Certificate provisioning and rotation add operational work.
- Negative: The CA is pinned by the caller; there is no discovery service.
- Negative: TLS does not replace the HMAC grant channel.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | TLS carries versioned grants and reconnects | Integration test | `network_control_pushes_versions_and_reconnects` | PASS |
| V-2 | A client without a certificate is rejected under mTLS | Integration test | `network_control_rejects_a_client_without_a_certificate` | PASS |
| V-3 | Wrong secrets and disconnects still fail closed over TLS | Existing control tests | `network_control_rejects_a_wrong_secret_and_fails_closed`; `network_control_stop_fails_closed` | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- Automated certificate rotation or SPIFFE identities.
- TLS 1.3-only policy or FIPS requirements.
- A service mesh or broker-provided transport.

## Rollback

Remove the TLS options and restore plaintext constructors. The HMAC protocol
and frame format are unchanged.
