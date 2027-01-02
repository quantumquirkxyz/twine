# Controlled live-trading readiness

This runbook defines the evidence boundary for a future live capability. It is
not a deployment instruction and it cannot grant live-funds authority.

## Readiness scope

The normative scope and gate contract are defined in
[ADR 0018](../adr/0018-scoped-readiness-evidence-package.md). In short, every
package covers one strategy, one account, and one venue in an isolated
 self-hosted Linux Kubernetes deployment, and remains `paper` or `shadow`.

## Authority and approval boundary

Readiness is an evidence decision, not an execution permission. The following
roles are required before a package can pass:

| Role | Authority | Required evidence |
| --- | --- | --- |
| Project owner | Owns the bounded strategy/account/venue scope and residual risks | Approval bound to the package digest and expiry |
| Security reviewer | Independently reviews security, secrets, access, and incident controls | Distinct approval bound to the package digest and expiry |
| Operations owner | Executes deployment, rollback, and shutdown rehearsals | Named owner in each rehearsal record |

The project owner and security reviewer must be distinct people. Approvals do
not transfer authority to an agent, adapter, deployer key, or venue account.
Any approval, risk, or package expiry invalidates the decision and requires a
fresh review. Revocation is immediate when a key is compromised, shutdown
fails, evidence integrity changes, or an incident exceeds the approved
residual-risk boundary.

The package's maximum order notional is a test boundary only. It is not a
live-funds limit and cannot be used to authorize a live command.

## Evidence and rehearsals

Before review, operators must link independently reviewed, digest-bound evidence
for each required failure-path rehearsal listed in ADR 0018. Each rehearsal
must pass, identify its evidence artifact, and match the package's non-live
mode. Failed, missing, mixed-mode, expired, or tampered evidence is rejected
closed.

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
