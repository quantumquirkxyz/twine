# ADR 0007: Agent Authority and Capability Lifecycle

- Status: Accepted
- Date: 2026-12-29

## Context

AI agents are untrusted proposal-generating components. Direct authority over
funds, keys, or venue execution would make policy, auditability, and revocation
unreliable.

## Decision

Twine uses deny-by-default capabilities scoped to agent, strategy, account,
venue, action set, and expiry. Delegation is explicit. The execution boundary
checks capability validity and revocation immediately before every command.

## Consequences

Capability issuance, expiry, delegation, revocation propagation, replay
protection, and account/venue binding are part of the auditable contract.
Agents remain replaceable and cannot bypass the control plane.

## Rejected alternatives

- Direct agent-to-venue execution: rejected because it bypasses policy and
  audit boundaries.
- Unscoped account-wide permissions: rejected because revocation and blast-radius
  control are inadequate.
