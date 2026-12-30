# ADR 0009: Command Integrity and TOCTOU Protection

- Status: Accepted
- Date: 2026-12-29

## Context

An approval can become unsafe if the command, market snapshot, account state, or
authorization changes between decision and execution.

## Decision

Executable commands carry an immutable command digest, input snapshot identity,
correlation identifier, account and venue binding, nonce or monotonic execution
identity, and expiry. Policy and risk decisions are valid only for that exact
binding and are rechecked at execution.

## Consequences

Stale decisions, changed snapshots, duplicate nonces, mismatched digests, and
expired approvals fail closed. Replay and concurrent execution tests are
mandatory.
