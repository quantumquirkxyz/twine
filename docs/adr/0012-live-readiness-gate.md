# ADR 0012: Controlled Live-Trading Readiness Gate

- Status: Accepted
- Date: 2026-12-29

## Context

Closing an issue or passing a software test must not implicitly authorize live
funds. Live readiness requires operational, security, and accountable-owner
evidence.

## Decision

Live authority is gated by an independently reviewed evidence package covering
deployment, rollback, approval roles and quorum, residual-risk ownership and
expiry, key compromise, partial fills, duplicate submissions, chain
reorganizations, emergency shutdown, observability, and incident response.

No implementation ticket, test result, or milestone closure enables live
authority by itself.

## Consequences

The deployment target, authority scope, approvers, rollback evidence, and
residual-risk owners must be explicit before Execution is ticket-ready.
