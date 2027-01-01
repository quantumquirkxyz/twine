# ADR 0017: Ethereum Sepolia Read-Only Adapter

- Status: Accepted
- Date: 2027-01-01

## Context

Connectivity needs an independently testable second-chain reference without
adding a signing or live-funds path. Ethereum Sepolia provides a public test
network whose JSON-RPC read methods are sufficient to demonstrate the adapter
boundary.

## Decision

Add `twine-ethereum` as a read-only JSON-RPC adapter. It supports chain ID,
latest block, native balance, and `eth_call` reads through an injected
transport. The adapter validates JSON-RPC version, request identity, result
shape, quantities, chain identity, RPC errors, and transport timeouts.

The transport is injected so tests do not require network access. The crate
does not expose transaction submission, signing, credentials, or private-key
types. Its capability report explicitly sets `supports_live_funds` to false.

The `examples/python_client` package is the external HTTP/JSON client reference.
It preserves API version and idempotency identity, applies a caller timeout,
maps wire failures to safe typed errors, and records redacted audit entries.
Read requests negotiate the supported major/minor API range and the
`market_data` capability before any RPC call. Unsupported versions and
capabilities fail closed. Every provider or response-shape failure records the
RPC method, stable failure code, request ID, and timeout in `FailureAudit`.

## Consequences

Provider-specific reads remain behind a small, deterministic seam and can be
tested with fixtures. A future live adapter would be a separate approved
implementation; this adapter cannot be used to submit funds-moving operations.

## Alternatives

- Extend the Solana adapter: rejected because it would couple the reference
  contract to one venue.
- Add transaction submission: rejected because this ticket must remain
  read-only and cannot introduce live-funds authority.
