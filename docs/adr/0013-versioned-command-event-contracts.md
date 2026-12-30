# ADR 0013: Versioned Command and Event Contracts

- Status: Accepted
- Date: 2026-12-30

## Context

The foundation runtime needs a stable Rust seam between untrusted proposals and
policy, risk, authorization, and execution components. The seam must preserve
correlation and scope for audit replay without granting an agent direct access
to funds or live venue adapters.

## Decision

`twine-core::contracts` defines versioned command and event envelopes. Commands
carry a command ID, correlation ID, account/venue/mode scope, snapshot identity,
nonce, expiry, and typed payload. Events retain command and correlation IDs.
Consumers negotiate an explicit supported schema range and reject unknown
versions with a stable rejection taxonomy.

The first contract exposes only `backtest` and `paper` execution modes. Live
execution is not representable by this contract and requires a later,
independently approved seam.

## Consequences

Contract consumers can serialize and replay deterministic fixtures without
parsing display text. Rejection handling is machine-readable and can be audited.
Future schema versions require explicit negotiation; adding a new variant or
field must preserve compatibility rules and update contract fixtures.
