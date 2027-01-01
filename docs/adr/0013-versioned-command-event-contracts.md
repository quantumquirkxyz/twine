# ADR 0013: Versioned Command and Event Contracts

- Status: Accepted
- Date: 2026-12-29

## Context

The foundation runtime needs a stable Rust seam between untrusted proposals and
policy, risk, authorization, and execution components. The seam must preserve
correlation and scope for audit replay without granting an agent direct access
to funds or live venue adapters.

## Decision

`twine-core::contracts` defines versioned command and event envelopes. Commands
carry a command ID, correlation ID, account/venue/mode scope, input snapshot
digest, immutable command digest, nonce, expiry, and typed payload. Proposal and
decision records retain the full correlation chain. Events are independently
versioned. Consumers negotiate an explicit supported schema range and reject
unknown versions with a stable rejection taxonomy.

Capability lifecycle is deny-by-default: a command is validated against
capability, policy, risk, revocation, nonce, expiry, snapshot, and digest
evidence immediately before execution. Any failed check returns a stable
rejection and cannot produce an accepted execution event.

The first contract exposes only `backtest` and `paper` execution modes. Live
execution is not representable by this contract and requires a later,
independently approved seam.

The public `DecisionPipeline` entry point receives the supported schema range,
validation context, and nonce registry once for an evaluation. Its
`PipelineEvaluation` retains the proposal/decision pair, and `audit_event`
derives the matching accepted or rejected root event from that decision.

## Consequences

Contract consumers can serialize and replay deterministic fixtures without
parsing display text. Rejection handling is machine-readable and can be audited.
The command digest and input snapshot digest provide command-integrity and
TOCTOU evidence; risk and policy decisions remain explicit inputs to the
pre-execution boundary.
Future schema versions require explicit negotiation; adding a new variant or
field must preserve compatibility rules and update contract fixtures.

## Rejected alternatives

- **Direct agent-to-adapter execution:** rejected because an untrusted agent
  would be able to bypass capability, policy, risk, and authorization checks.
- **Unversioned JSON commands and events:** rejected because consumers could not
  negotiate compatibility or reliably replay historical evidence after schema
  changes.
- **Separate paper and backtest envelopes:** rejected because it would duplicate
  the audit and validation contract; the shared envelope preserves compatible
  evidence while the mode and adapter boundaries prevent live-funds authority.
