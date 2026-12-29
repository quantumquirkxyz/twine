# ADR 0004: Event-sourced inventory history as a rebuildable projection

- Status: Proposed
- Date: 2026-12-29

## Context

The Anchor program currently stores authoritative Store and Product account state and emits events for selected changes. The repository does not provide a durable queryable movement history. Scanning logs ad hoc from API requests would couple user-facing latency to RPC history availability and would not provide durable replay checkpoints.

## Decision

Introduce a dedicated indexer and PostgreSQL read model. Solana remains authoritative for current balances, product state, and authorization. The database stores immutable observed event records and rebuildable projections. Event ingestion is at-least-once and must be idempotent using cluster, transaction signature, and event ordinal. The indexer accepts only successful confirmed transactions from the configured program ID and records slot and block time when available.

The projection must expose its processed cursor and reconciliation status. Replays must be deterministic and safe after process restart. A database value must never authorize or execute an on-chain mutation.

## Consequences

- Historical queries become independent of RPC archival availability after indexing.
- PostgreSQL adds an operational dependency requiring migrations, backups, monitoring, and restore tests.
- Event schemas need explicit versioning and backward-compatible decoding.
- Reconciliation and replay are first-class capabilities, not optional maintenance tasks.
