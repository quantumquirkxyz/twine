# ADR 0010: Risk and Audit Evidence Contract

- Status: Accepted
- Date: 2026-12-29

## Context

Risk and audit claims are not testable without explicit definitions for
exposure, stale data, ordering, retention, and evidence integrity.

## Decision

Risk contracts define exposure aggregation, slippage, leverage, loss limits,
stale-data behavior, concurrency reservations, and rejection reasons. Audit
records provide trusted ordering, tamper evidence, access control, retention,
redaction, export integrity, and replay completeness.

Lifecycle rejection reasons are part of the versioned operational contract.
Concurrency exhaustion is reported as `concurrency_limit_denied`, distinct from
exposure exhaustion, so operators and audit consumers can distinguish capacity
failures from risk-limit failures without inferring from state.

## Consequences

Every decision and execution outcome can be reviewed and reproduced. Any
undefined risk input is an explicit rejection or a documented non-executable
state, not an implicit default.
