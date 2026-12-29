# Twine indexer

The `twine-indexer` binary polls Solana's confirmed transaction history for the configured program ID and maintains an append-only PostgreSQL event projection.

## Runtime

Required environment:

- `DATABASE_URL`: PostgreSQL connection string.
- `TWINE_RPC_URL`: Solana JSON-RPC endpoint.
- `TWINE_PROGRAM_ID`: deployed program address (defaults to the checked-in Localnet placeholder).
- `TWINE_CLUSTER`: projection namespace such as `localnet`, `devnet`, or `mainnet-beta`.

Optional:

- `TWINE_INDEXER_START_SLOT`: initial backfill boundary when no cursor exists (default `0`, meaning all available history).
- `TWINE_INDEXER_POLL_INTERVAL_MS`: polling interval, minimum 250 ms (default `2000`).
- `RUST_LOG`: tracing filter.

At startup the service applies embedded SQL migrations. It scans signature pages backwards until it reaches the persisted signature cursor, then processes the unindexed range oldest-first. A missing cursor signature causes a hard error rather than silently skipping a possible gap. Failed transactions are recorded in `indexed_transactions` with `success = false`, produce no event rows, and advance the cursor atomically so the poller does not retry them forever.

Each successful transaction, its decoded events, and the cursor advancement are committed in one PostgreSQL transaction. Duplicate event delivery is idempotent only when the existing event identity has the same JSON payload; a conflicting payload stops ingestion. The process acquires a PostgreSQL session-level advisory lease scoped to (cluster, program ID). Only one worker can advance that cursor or reconcile that projection at a time. Runtime cursor, event, projection, and health writes use the lease-owning connection; if that connection is lost, the worker exits rather than continuing without ownership. A competing replica exits with an explicit lease-held error and can be restarted by the orchestrator.

## Event decoding

The decoder verifies that a `Program data:` log line was emitted while the configured program ID is the active invocation. It tracks event ordinal across all data logs emitted by that program, preserves raw event fields in JSONB, and decodes the known Anchor event discriminators:

- `StoreInitialized`
- `ManagerChanged`
- `ProductRegistered`
- `ProductUpdated`
- `StockChanged`
- `InventoryMovementRecorded` schema version 1
- `ProductDeleted`

Unsupported movement schema versions, malformed recognized events, and unknown event discriminators stop the current cycle without advancing the cursor. CPI logs remain ignored unless they belong to the configured program.

The `InventoryMovementRecorded` wire layout and reason enum discriminants are specified in [ADR 0006](../../docs/adr/0006-versioned-inventory-movement-events.md).

## Local execution

```sh
DATABASE_URL=postgres://twine:twine@localhost:5432/twine \
TWINE_RPC_URL=http://127.0.0.1:8899 \
TWINE_PROGRAM_ID=Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b \
TWINE_CLUSTER=localnet \
cargo run -p twine-indexer
```

The current service provides confirmed event ingestion and a rebuildable history table. Confirmed Product PDA snapshots are now reconciled into `product_projection` every 60 seconds, with event-versus-account stock mismatches recorded in `indexer_health`. The API exposes this operational state to authorized Store users. Polling and reconciliation have independent timestamps and error states; a successful reconciliation cannot hide a stalled event poller, and vice versa. The indexer uses the lease-owning PostgreSQL session for runtime state reads/writes and fails closed on lease loss. Standard `getProgramAccounts` is still a full filtered snapshot request; provider-specific pagination and large-account-set load tests remain completion gates. Incomplete snapshots never prune existing projections.
