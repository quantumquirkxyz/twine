# ADR 0011: Adapter Contracts and Version Negotiation

- Status: Accepted
- Date: 2026-12-29

## Context

Twine must support additional venues, data sources, models, and external
languages without moving core invariants out of Rust.

## Decision

Adapters implement versioned typed contracts with explicit capabilities,
compatibility negotiation, malformed-response validation, fill validation,
idempotency, credential isolation, timeout, retry, and failure semantics.
External clients integrate through these contracts; policy and risk remain
authoritative in the Rust runtime.

## Consequences

The first additional venue and external client must be selected before the
Connectivity milestone becomes independently claimable. Provider-specific
behavior remains behind adapter contract tests.
