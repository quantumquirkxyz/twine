# ADR 0014: Audit Export Integrity Anchor

- Status: Accepted
- Date: 2026-12-31

## Context

An audit export can be serialized and transported independently from the
system that produced it. A digest embedded in the same mutable payload detects
accidental corruption but cannot establish that an editor did not change the
payload and recompute the digest.

## Decision

`AuditExport` includes a deterministic embedded digest for corruption
detection, but validation also requires the caller to supply the trusted
external digest or integrity anchor obtained from the audit store or an
authenticated transport. The embedded digest alone is not treated as
tamper-evident. Approved exports also fail closed after their decision expiry;
historical replay must not be used as an execution authorization.

## Consequences

Consumers must preserve and authenticate the trusted digest alongside the
export. Local serialization and replay remain deterministic, while audit-store
access control, retention, signatures/HMACs, and key management remain outside
the core contract.
