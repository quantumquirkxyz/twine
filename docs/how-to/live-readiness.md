# Controlled live-trading readiness

This runbook defines the evidence boundary for a future live capability. It is
not a deployment instruction and it cannot grant live-funds authority.

## Readiness scope

Every package must describe exactly one strategy, one account, and one venue in
an isolated self-hosted Linux container deployment on Kubernetes. The mode must
remain `paper` or `shadow`; live execution, custody, and mainnet activation are
out of scope.

## Evidence and rehearsals

Before review, operators must link independently reviewed, digest-bound evidence
for deployment and rollback, key compromise, partial fill, duplicate submission,
chain reorganization, emergency shutdown, observability, and incident response.
Each rehearsal must pass, identify its evidence artifact, and use the same
non-live mode. Failed, missing, mixed-mode, expired, or tampered evidence is
rejected closed.

## Approval and release boundary

The package requires two distinct, unexpired approvals: the named project owner
and an independent security reviewer. Approvals bind to the package digest and
must have a bounded expiry. Every residual risk needs a named owner and an
expiry. A readiness pass is only a scoped, reversible decision; it does not
enable live capability.

Any future live implementation or release requires a separate approved change,
independent review, and fail-closed release decision. Revoke or roll back when a
key compromise, failed shutdown, integrity mismatch, or unresolved incident
crosses the approved risk boundary.
