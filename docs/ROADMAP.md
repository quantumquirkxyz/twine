# Product completion roadmap

This roadmap turns the agreed product gaps into implementation stages with explicit exit criteria. Stages are ordered because the indexer depends on stable event contracts, and the UI depends on stable API use cases.

## Platform milestones

Twine is evolving from its current Solana inventory vertical into an
open-source, Rust-first runtime and control plane for auditable AI-assisted
trading systems. Each milestone is a public result, not a time estimate.

### Foundation — Auditable Event and Policy Runtime

Define and validate versioned typed event and command contracts, separate agent,
strategy, policy, risk, and execution boundaries, and establish capability
authorization and reproducible audit trails. Backtest and paper modes must use
compatible contracts. Commands outside policy or risk limits must be rejected
and tested. The milestone includes the relevant documentation and ADRs.

### Research — Reproducible Strategy and Backtesting Loop

Provide deterministic data and configuration inputs, strategy interfaces,
replayable experiments, and comparable backtest results without implying
profitability.

### Simulation — Solana Paper-Trading Vertical Slice

Deliver typed agent proposals, policy and risk validation, simulated Solana
execution, reproducible event history, and no live-funds authority.

### Operations — Risk, Authorization and Observability

Harden capabilities, approvals, kill switches, revocation, operational
telemetry, and audit review workflows.

### Connectivity — Extensible Venue and Agent Adapters

Add explicit adapters for additional venues, data sources, models, and external
languages without moving core invariants out of Rust.

### Execution — Controlled Live-Trading Readiness

Define and verify the evidence, controls, approvals, and operational boundaries
required before any controlled live-funds capability is considered. This
milestone does not promise production trading.

## Current implementation status

The platform milestones above describe the target direction. The current
inventory vertical remains the repository's implemented reference system; it is
not evidence that the future agent-assisted trading platform is already
implemented.

| Capability | Status | Remaining gate |
| --- | --- | --- |
| Versioned movement contract and reason-coded stock adjustment | Implemented in the repository; verification pending | CI/validator confirmation and event-payload assertions |
| Confirmed transaction poller, event decoder, cursor, PostgreSQL persistence, Product PDA reconciliation, separate poll/reconciliation health, and singleton advisory lease | Implemented in the repository; verification pending | Live Localnet ingestion, restart/replay tests, cursor-gap recovery, provider-specific account pagination, and large-account-set tests |
| Authenticated movement-history and indexer-status API; decimal-string serialization for u64 inventory values | Implemented in the repository; verification pending | API/database integration tests and end-to-end authorization/revocation checks |
| Wallet-connected web application with catalog and movement pagination | Implemented in the repository; verification pending | Browser build, Localnet transaction E2E, and responsive/accessibility review |
| Signed mutation transaction API | Client-side signing implemented | API relay is intentionally not used; add E2E proof that wallet signs and submits each supported instruction |
| Shared auth/rate-limit state | Implemented with PostgreSQL | Multi-instance load testing and trusted-proxy deployment validation |
| Production operations | Not implemented | Devnet deployment, secret management, observability, backups, load/security tests |

These statuses describe code present on the feature branch, not a release or production-readiness claim. A stage remains open until its acceptance gate is backed by passing automated tests and operator evidence.

## Current inventory vertical workstreams

These workstreams describe completion of the existing inventory reference
system. They are separate from the platform milestones above.

| Stage | Scope | Exit gate |
| --- | --- | --- |
| 1. Domain and on-chain lifecycle | Product updates; explicit stock movement semantics; actor, reason, and external reference; invariant and event tests | Anchor host and validator tests cover authorization, arithmetic, lifecycle, and emitted event payloads |
| 2. Event indexer and history | Confirmed-transaction ingestion; event decoding; PostgreSQL migrations; idempotency; cursor/replay; reconciliation | Integration tests prove replay safety, ordering, duplicate handling, rollback handling, and chain reconciliation |
| 3. Application layer | Authenticated use-case API for supported writes; historical query API; wallet-connected web client; operational reports | End-to-end tests exercise owner and manager workflows against a local validator and disposable database |
| 4. Production readiness | Devnet deployment; program ID/IDL provenance; shared auth/rate-limit state; secrets; observability; backups; load/security tests | Reproducible deployment and rollback runbook; CI and Devnet smoke suite green; explicit operator approval |

## Stage 1 — domain and on-chain lifecycle

- Add an authorized product update instruction for mutable fields; keep SKU immutable because it participates in the Product PDA seed.
- Define a versioned movement contract. Stock adjustments must include an explicit reason and authorized actor. Do not mislabel all stock changes as sales or purchases.
- Keep stock arithmetic checked and reject zero quantity.
- Emit events only after validation and state mutation succeeds.
- Implemented tests cover manager authorization/revocation, outsider rejection, reason direction, external-reference bounds, zero quantity, and insufficient stock. Event payload assertions and arithmetic-overflow validator coverage remain to be completed.
- Update the Anchor IDL consumers and CLI instruction encoding in the same change.

## Stage 2 — indexer and historical read model

- Persist confirmed, successful transactions only; identify events by (cluster, signature, event ordinal).
- Store raw event envelope and normalized movement rows separately so projections can be rebuilt.
- Implemented a durable slot/signature cursor and oldest-first confirmed-history backfill. Add controlled replay tooling, live restart/replay tests, and cursor recovery operations.
- Implemented transaction-scoped persistence, stable event identity, and payload-checked duplicate handling. Process-restart, large-backlog, and out-of-order RPC observation tests remain.
- Expose per-store and per-product movement history with bounded pagination and deterministic ordering.
- Implemented: reconcile Product PDA snapshots against PostgreSQL every 60 seconds, validate PDA derivation, update the current product projection, and record event-versus-account stock mismatches. Polling and reconciliation heartbeats/errors are independent. A PostgreSQL session advisory lease prevents multiple workers from advancing the same cursor; the worker exits if its lease connection is lost.

## Stage 3 — application layer

- Keep wallet signature authentication and live on-chain authorization checks.
- Add mutation endpoints only as transaction-construction/relay flows with explicit wallet signing semantics; never custody user keys in the API.
- Implemented authenticated paginated movement history backed by the projection, lossless decimal-string serialization for u64 product/report values, and UI pagination for catalog and movements. Add API/database integration tests, indexing-lag metadata, and richer audit filters.
- Build a wallet-connected UI for store setup, catalog, stock operations, managers, and reports.
- Include clear transaction states: draft, awaiting signature, submitted, confirmed, failed, and projection pending.
- Add E2E tests for owner and manager roles, revoked access, multi-store isolation, and chain/indexer consistency.

## Stage 4 — production readiness

- Generate and review the deployment keypair and program ID; never commit private keys.
- Deploy to Devnet first, verify program ID, IDL, source revision, and upgrade authority.
- Implemented: persist wallet challenges and rate-limit buckets in PostgreSQL so replay protection and counters are shared across API instances. Production proxy/IP trust and load testing remain.
- Add managed secret rotation, TLS, trusted proxy configuration, least-privilege IAM, database backups, restore drills, structured logs, metrics, alerts, and incident runbooks.
- Test API and indexer under RPC degradation, database unavailability, retries, duplicate events, and load.
- Mainnet deployment and any real-customer data migration require explicit human approval.


## Additional implementation notes

- API product and report fields backed by Rust `u64` values are emitted as decimal strings. This avoids IEEE-754 precision loss in browser JavaScript for values above `Number.MAX_SAFE_INTEGER`.
- The indexer uses a session-level PostgreSQL advisory lease scoped to cluster/program ID and verifies its lease connection before each polling cycle.
- Indexer health requires independent recent polling and reconciliation heartbeats. A successful snapshot cannot clear an event-ingestion error.
- The web client now exposes bounded previous/next pagination for the product catalog and movement history.
- README and architecture/deployment documentation include Mermaid diagrams for system context, write lifecycle, event contract, reconciliation, indexer ownership/health, and deployment topology.

## Non-goals and safety constraints

- No promise of financial or business outcomes.
- No custody of wallet private keys.
- No database write path that bypasses on-chain invariants.
- No automatic Mainnet deployment or program upgrade.
- No unbounded event payloads or personal customer data on-chain.
- No declaration of production readiness based only on compilation or unit tests.

## Final verification matrix

A release candidate is complete only when all applicable checks pass:

- [ ] Rust formatting, workspace tests, and Clippy.
- [ ] Anchor build, host tests, and validator integration tests.
- [ ] Database migration from empty schema and upgrade from previous schema.
- [ ] Indexer replay, duplicate delivery, restart, ordering, and reconciliation tests.
- [ ] API authentication, authorization revocation, pagination, and isolation tests.
- [ ] End-to-end owner and manager flows using a local validator and disposable database.
- [ ] Container build, vulnerability/dependency review, and configuration validation.
- [ ] Devnet smoke test with verified program ID and documented rollback.
- [ ] Operational runbooks, monitoring, backup, and restore evidence.

A checkbox is not considered complete without a linked CI run, test artifact, or documented operator verification.
