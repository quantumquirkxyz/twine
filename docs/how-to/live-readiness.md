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

## Deployment and rollback rehearsal

The deployment record must identify the reviewed source commit, container
image digests, Kubernetes manifests, configuration digest, database migration
version, and target cluster. Secrets are supplied only through the approved
secret manager or Kubernetes Secret integration; they must not appear in
source, images, logs, evidence artifacts, or operator chat. The record must
also identify the secret owner, rotation interval, revocation procedure, and
last rotation timestamp.

Before a readiness decision, the operations owner rehearses and records:

1. deploy the exact reviewed digests into an isolated `paper` or `shadow`
   namespace;
2. verify health, authorization, rate limits, audit output, metrics, and
   alert delivery;
3. inject a failed deployment and confirm the previous known-good digests can
   be restored without widening authority; and
4. revoke credentials, stop workers, and verify that queued and in-flight
   actions cannot become live commands.

Rollback is fail-closed: preserve the evidence and logs, revoke affected
credentials, stop the affected capability, restore the last known-good
configuration, and independently verify the resulting state. A rollback
rehearsal that cannot prove shutdown and authority revocation fails the
readiness package.

## Incident and observability rehearsal

The package must include evidence that dashboards and alerts cover API and
worker health, authorization denials, rate limits, venue/RPC failures, stale
state, duplicate submissions, partial fills, chain reorganizations, secret
access, and shutdown completion. Alert ownership and escalation contacts must
be named.

The incident rehearsal must exercise a key compromise, an integrity mismatch,
and an unresolved operational failure. For each case, record detection time,
containment owner, escalation, credential revocation, rollback or shutdown
result, preserved evidence, and the independent review. Any incident crossing
the approved residual-risk boundary blocks readiness until a new package is
approved.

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

## Decision record

The final review records one of these outcomes against the package digest:

- **Not ready** — required evidence, approvals, rehearsals, or risk ownership
  are missing, failed, expired, or inconsistent.
- **Ready for scoped non-live rehearsal** — all evidence and approvals pass for
  the named strategy, account, venue, deployment, and `paper`/`shadow` mode.
- **Revoked** — a previously accepted package is no longer valid because its
  expiry, evidence, approval, or risk boundary was crossed.

Every decision records the package digest, fixed source commit, scope, mode,
maximum test notional, evidence identifiers, approval identities and expiries,
residual-risk owners and expiries, decision timestamp, decision owner, and
next review date. The decision is reversible and must state its revocation
trigger. There is no `ready for live funds` outcome in this process.
