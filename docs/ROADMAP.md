# Product completion roadmap

This roadmap turns the agreed product gaps into implementation stages with explicit exit criteria. Stages are ordered because the indexer depends on stable event contracts, and the UI depends on stable API use cases.

## Workstreams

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
- Add tests for unauthorized signers, owner/manager permissions, invalid metadata, overflow, insufficient stock, and event payload correctness.
- Update the Anchor IDL consumers and CLI instruction encoding in the same change.

## Stage 2 — indexer and historical read model

- Persist confirmed, successful transactions only; identify events by (cluster, signature, event ordinal).
- Store raw event envelope and normalized movement rows separately so projections can be rebuilt.
- Track a durable slot/signature cursor; support replay from a checkpoint and controlled backfill.
- Make ingestion idempotent and handle duplicate delivery, process restarts, and out-of-order observations.
- Expose per-store and per-product movement history with bounded pagination and deterministic ordering.
- Reconcile current projected stock against Product PDAs; expose lag and mismatch metrics.

## Stage 3 — application layer

- Keep wallet signature authentication and live on-chain authorization checks.
- Add mutation endpoints only as transaction-construction/relay flows with explicit wallet signing semantics; never custody user keys in the API.
- Add historical movement and audit endpoints backed by the projection.
- Build a wallet-connected UI for store setup, catalog, stock operations, managers, and reports.
- Include clear transaction states: draft, awaiting signature, submitted, confirmed, failed, and projection pending.
- Add E2E tests for owner and manager roles, revoked access, multi-store isolation, and chain/indexer consistency.

## Stage 4 — production readiness

- Generate and review the deployment keypair and program ID; never commit private keys.
- Deploy to Devnet first, verify program ID, IDL, source revision, and upgrade authority.
- Replace process-local challenge and rate-limit maps with shared storage before horizontal scaling.
- Add managed secret rotation, TLS, trusted proxy configuration, least-privilege IAM, database backups, restore drills, structured logs, metrics, alerts, and incident runbooks.
- Test API and indexer under RPC degradation, database unavailability, retries, duplicate events, and load.
- Mainnet deployment and any real-customer data migration require explicit human approval.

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
