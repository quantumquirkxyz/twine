# ADR 0018: Scoped Readiness Evidence Package

- Status: Accepted
- Date: 2027-01-01

## Context

Readiness for a future live capability needs an independently reviewable
evidence package, but a readiness check must not itself grant live-funds
authority. The parent execution-readiness spec requires a deny-by-default
boundary for one strategy, one account, and one venue.

## Decision

`twine_core::readiness` owns a Rust-first readiness evidence package and gate.
The package is scoped to a self-hosted Linux Kubernetes deployment, records
deployment/rollback, key compromise, partial-fill, duplicate-submission,
chain-reorganization, emergency-shutdown, observability, and incident-response
evidence, and binds residual risks to owners and expiries.

The gate requires:

- a non-live scope with a bounded maximum order notional;
- complete evidence and at least one unexpired residual-risk owner;
- two distinct, unexpired approvals with `project_owner` and
  `security_reviewer` roles; and
- a valid package digest.

`release_decision` additionally requires a separate, digest-bound release
approval. Readiness evaluation alone never satisfies the release boundary.

Controlled rehearsals are represented by `RehearsalResult`. The core gate accepts
complete, passing sets for the non-live `paper` and `shadow` modes only. Every
required failure-path category must be present, bounded, and linked to an
evidence identifier; failed or incomplete rehearsals are rejected closed.

Any invalid, incomplete, expired, or tampered input is rejected. The module
does not define a live execution mode, credentials, deployment operation, or
venue command.

## Consequences

Readiness decisions are explicit and reproducible at the core seam. Operators
must provide independently reviewable evidence before a package can pass.
Approval and risk expiry require a fresh decision. A separate approved release
decision remains necessary before any future live capability could be enabled.
