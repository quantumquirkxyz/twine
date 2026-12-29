# Twine indexer

This directory contains the initial PostgreSQL projection schema for the planned event indexer. It is not yet a running indexer service.

## Schema

Apply migrations in lexical order using a migration runner. The first migration provides:

- transaction identity and execution metadata;
- immutable, uniquely identified program event records;
- durable per-program ingestion cursors;
- a rebuildable product projection;
- indexes for store, product, and actor movement-history queries.

The event identity is (cluster, signature, event_ordinal). Consumers must insert transaction metadata and events in one database transaction. Duplicate delivery must be treated as a successful no-op only after verifying that the existing identity has the same payload.

## Required ingestion behavior

1. Subscribe or poll for transactions involving the configured program ID.
2. Fetch and verify transaction metadata; ignore failed transactions.
3. Decode only events emitted by the configured program ID.
4. Preserve slot, signature, event ordinal, raw payload, and schema version.
5. Insert event rows idempotently and advance the cursor atomically.
6. Update projections in the same transaction as event insertion.
7. Reconcile projected product stock against on-chain Product accounts.
8. Expose indexing lag and reconciliation mismatches as health signals.

The indexer must not submit inventory mutations and must not be used as an authorization source. Solana accounts remain authoritative.

## Status

The migration is a schema foundation only. The poller/subscriber, decoder, migration runner, replay engine, API integration, and end-to-end tests remain required before Stage 2 can be considered complete.
