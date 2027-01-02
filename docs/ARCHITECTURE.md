# Architecture

## Deterministic experiment boundary

The `twine-core::experiment` module is the input boundary for backtest and
paper research runs. It binds provenance, clocks, seeds, integer costs, and
canonical assumptions without loading data or executing strategies. Runners
 remain responsible for replay, leakage, and ordering gates.

`twine_core::backtest::BacktestRunner` is the highest seam for this execution.
It validates bounded snapshots, rejects stale, invalid, out-of-clock,
out-of-order, duplicate, and incomplete-cadence bars, and gives strategies only
the current prefix. Results retain strategy identity, provenance, clock, seed,
costs, assumptions, and explicit leakage/order checks. Unavailable snapshots and
resource-limit violations remain distinct fail-closed errors.
`BacktestResult::equivalent_to` is the strict
replay-equivalence rule: both outputs must validate and match every versioned
field, including the canonical digest. The runner is backtest-only and has no
venue-command or live-funds authority.

## System context

Twine is an inventory system whose write authority is a Solana Anchor program. Wallet signatures authorize transactions. The HTTP API authenticates wallet ownership for read access and resolves current store roles against chain state. The indexer polls confirmed transactions for the configured program ID and maintains a query-optimized, rebuildable projection.

```mermaid
flowchart LR
  subgraph Clients
    C[CLI]
    W[Wallet-connected web UI]
  end
  subgraph Services
    A[Axum API]
    I[Confirmed-event indexer]
  end
  subgraph Solana
    R[RPC]
    P[Twine Anchor program]
    ST[(Store PDA)]
    PD[(Product PDA set)]
    P --> ST
    P --> PD
  end
  subgraph Read_model
    Q[(PostgreSQL)]
  end
  C -->|signed instructions| R
  W --> A
  A -->|wallet role and current state| R
  R --> P
  P -->|committed logs| I
  I -->|idempotent projection| Q
  A -->|historical read queries| Q
```

## Write lifecycle

```mermaid
sequenceDiagram
  autonumber
  actor M as Owner / manager
  participant C as CLI or UI
  participant R as Solana RPC
  participant P as Anchor program
  participant I as Indexer
  participant D as PostgreSQL

  M->>C: Request stock or catalog change
  C->>C: Validate input and derive PDAs
  C->>R: Submit wallet-signed transaction
  R->>P: Execute instruction
  P->>P: Verify signer, role, account seeds and invariants
  P->>P: Commit account state and emit event
  P-->>R: Transaction result
  R-->>C: Signature / confirmation
  R-->>I: Confirmed transaction history via RPC
  I->>I: Decode, deduplicate and order event
  I->>D: Upsert event and update projection
  D-->>I: Commit
```

## Inventory movement event contract

New integrations should use the reason-coded `adjust_stock` instruction. It emits a versioned `InventoryMovementRecorded` event while legacy `increase_stock` and `decrease_stock` instructions continue emitting the original `StockChanged` event and an additional movement event tagged `LegacyUnspecified`.

```mermaid
sequenceDiagram
  actor A as Authorized owner / manager
  participant C as CLI / wallet client
  participant P as Anchor program
  participant E as Event stream
  A->>C: Choose signed delta, reason, optional reference
  C->>P: Wallet-signed adjust_stock
  P->>P: Validate signer, direction, reference, and stock bounds
  P->>P: Apply checked stock delta
  P-->>E: InventoryMovementRecorded v1
  P-->>C: Transaction result
```

Reason/direction constraints are enforced on-chain: purchase, return, and transfer-in require a positive delta; sale, damage, and transfer-out require a negative delta; correction permits either non-zero direction. External references are optional and limited to 64 UTF-8 bytes. They must not contain personal data.

## Reconciliation lifecycle

```mermaid
flowchart TD
  RPC[Confirmed Solana RPC] --> GPA[getProgramAccounts: Product discriminator]
  GPA --> Decode[Decode Product account data]
  Decode --> PDA[Verify Store/SKU PDA derivation]
  PDA -->|valid snapshot| Upsert[Upsert product_projection]
  Upsert --> Compare[Compare latest movement stock with on-chain stock]
  Compare --> Health[(indexer_health)]
  Health --> API[Authenticated indexing-status API]
```

The indexer performs a full Product-account snapshot every 60 seconds. This currently assumes the configured RPC provider can return the full filtered account set in one `getProgramAccounts` response. Providers that impose result-size limits require pagination or a dedicated account scan before large inventories are supported.

## Trust boundaries and consistency

1. **Wallet boundary:** a challenge must be fresh, single-use, bound to the wallet, and verified against the exact signed message.
2. **On-chain boundary:** only the program can mutate authoritative state. Every instruction validates signer authority, PDA relationships, and domain invariants.
3. **Indexer boundary:** chain events are untrusted input until program ID, signature, transaction status, slot, and event decoding are validated.
4. **Projection boundary:** event ingestion is at-least-once. Enforce a unique event identity using cluster, signature, and event ordinal; make projection updates idempotent.
5. **Reconciliation:** projection cursors and materialized stock must be checked against on-chain accounts. A discrepancy is observable and repairable by replay; it is never resolved by writing stale projection values back to chain.

## Inventory event envelope

The versioned movement event carries enough context to explain a stock mutation without embedding sensitive personal data:

- schema version and event kind;
- store and product identity (normalized SKU and/or PDA);
- authorized actor wallet;
- signed quantity delta and resulting stock;
- reason code and optional bounded external reference;
- transaction signature and event ordinal, supplied by the indexer rather than trusted as caller-provided program data.

Buyer/customer identity should be modeled only when product requirements and the privacy model justify it. The existing walk-in sentinel is not a substitute for a general actor field.


## Indexer ownership and health

```mermaid
sequenceDiagram
  participant A as Indexer A
  participant B as Indexer B
  participant DB as PostgreSQL
  A->>DB: Acquire session advisory lease
  DB-->>A: Granted
  B->>DB: Try same cluster/program lease
  DB-->>B: Denied
  loop Poll interval
    A->>DB: Verify lease session is alive
    A->>DB: Commit events and cursor atomically
    A->>DB: Update indexing heartbeat
  end
  A->>DB: Reconcile Product snapshot
  A->>DB: Update reconciliation heartbeat
  Note over DB: API health requires both recent heartbeats and no stage errors
```

The indexer lease is keyed by cluster and program ID. Polling and reconciliation health are tracked independently so success in one subsystem cannot clear an error in the other. The worker fails closed if its lease connection is lost.

## Platform target: auditable agent-assisted trading

The inventory vertical above is the current reference implementation. The
target platform adds an explicit control-plane boundary rather than granting
agents direct access to wallets, funds, or venue execution:

```mermaid
flowchart LR
  A[Untrusted agent] -->|typed proposal| C[Command boundary]
  C --> P[Policy]
  P --> R[Risk]
  R --> Z[Capability and authorization]
  Z --> E[Paper or venue adapter]
  E --> O[Execution outcome]
  C --> T[(Audit trail)]
  P --> T
  R --> T
  Z --> T
  E --> T
  O --> T
```

### Authority and time binding

Every executable command must be bound to an immutable command digest,
correlation identifier, account and venue scope, an input snapshot identity, a
nonce or monotonic execution identity, and an expiry. Policy and risk decisions
must verify the same binding immediately before execution. A stale decision,
changed snapshot, duplicate nonce, or mismatched digest is rejected.

Capabilities are deny-by-default and scoped to an agent, strategy, account,
venue, action set, and expiry. Delegation is explicit. Revocation is checked at
the execution boundary and propagates before a subsequent command can execute.

### Foundation command/event seam

The Rust `twine-core::contracts` module is the typed boundary between untrusted
proposals and policy, risk, authorization, and execution. Proposals and
decisions are versioned and correlated with commands, events, and outcomes.
Each command and decision carries immutable command and input-snapshot digests,
account/venue scope, nonce, and expiry. The boundary validates capability,
policy, risk, authorization, revocation, snapshot, digest, and expiry evidence
before an accepted event can be emitted. Failure returns a stable rejection
reason and fails closed. Paper and backtest are the only representable modes;
live-funds authority is outside this seam.

`DecisionPipeline` is the highest-seam orchestration API. It retains the exact
proposal and decision produced by one evaluation, while
`PipelineEvaluation::audit_event` derives the matching root audit event so an
accepted or rejected event cannot be paired with an unrelated decision.

### Paper/live separation

Paper mode cannot select or reach a live adapter. Live capability is absent by
default, requires an independently approved deployment configuration, and is
isolated by adapter allowlists and network boundaries. Paper-mode tests must
prove both command-level rejection and deployment-level isolation. No planning
or implementation issue enables live-funds authority by itself.

The concrete keyless paper execution seam is
[`twine_core::SolanaPaperAdapter`](API.md#solana-paper-execution-adapter):
it consumes an already evaluated paper `PipelineEvaluation`, revalidates the
proposal and decision against a store-trusted audit digest and current
revocation state, simulates a bounded fill, and emits a two-event audit export.
It has no wallet, RPC client, credential, or live-adapter selection path.

### Risk and audit contract

Risk checks must define exposure aggregation, stale-data handling, slippage,
leverage, loss, concurrency reservations, and rejection behavior before a live
scope is considered. Audit records must provide trusted ordering, tamper
evidence, access control, retention, redaction, export integrity, and replay
completeness. An export's embedded digest is only a corruption check; consumers
must bind it to a trusted external digest or integrity anchor before treating
the export as tamper-evident.

Adapters must validate returned fills, enforce idempotency, isolate credentials,
and define timeout and retry semantics. External clients and venues integrate
through versioned contracts; core policy and risk invariants remain in Rust.

### Readiness gate

Live-trading readiness is a separate, independently reviewed decision. Its
evidence package must include deployment and rollback rehearsals, approval
roles and quorum, residual-risk owners and expiry, key-compromise handling,
partial-fill and duplicate-submission behavior, chain reorganization handling,
emergency shutdown, observability, and incident procedures. Passing a test or
closing an issue is not itself approval to enable live authority.

`twine_core::readiness::ReadinessGate` requires each rehearsal category to be
linked to independently reviewed evidence, binds approvals to the package
digest and named project owner, and rejects tampered packages. This contract
records readiness only; it has no live execution mode.

## Deployment topology

A production deployment should separate the API, indexer, and database operationally. Use a managed PostgreSQL service with migrations and backups, shared challenge/rate-limit storage for multiple API replicas, a dedicated RPC provider, TLS termination, secret management, structured logs, metrics, and alerting. Localnet remains the default developer environment until a real program ID and deployment process are approved.

## Adapter compatibility boundary

`twine_core::adapter` is the transport-neutral compatibility contract for
paper/backtest adapters. API version negotiation is major-version strict and
minor-version ranged. The HTTP/JSON seam uses `POST /v1/adapters/submit`,
`application/json`, and the `X-Twine-Api-Version` header; `WireError` maps
retryable rate-limit and unavailable responses without exposing credentials.
`PaperAdapter` advertises paper-only capabilities and never grants live-funds
authority. External transports implement `HttpClient` and remain responsible
for placing opaque `Credentials` in an authorization header.
The Ethereum reference adapter is read-only and returns explicit market-data
records bound to an observed block.
