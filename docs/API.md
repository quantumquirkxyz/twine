# API contract

All request and response bodies use JSON unless a report is explicitly requested as CSV.

## Readiness evidence contract

`twine_core::readiness::ReadinessEvidencePackage` is a deny-by-default,
paper-only readiness record. It contains one bounded strategy/account/venue
scope, linked independently reviewed evidence for every rehearsal category,
named residual-risk owners, and approvals from the named project owner and
security reviewer. Approval records bind to the package digest and expire.
`ReadinessGate` never enables live-funds execution.
`ReadinessGate::release_decision` also requires a separate digest-bound release
approval after readiness evaluation succeeds.

## External adapter contract

The versioned adapter boundary uses `ApiVersion { major, minor }` and accepts
minor versions only within the advertised range for the same major version.
Requests carry a non-empty `idempotency_key`, an explicit timeout at the
transport boundary, and a bounded `RetryPolicy`; adapters validate these fields
and negotiate compatibility before executing a command. Credentials are
transport-only opaque values and are never serialized or included in audit
records.

Capabilities are explicit. A capability mismatch is returned as the stable
`capability_mismatch` wire error, while unsupported versions use
`unsupported_version`. Other stable wire error codes include `invalid_request`,
`invalid_retry_policy`, `conflict`, `rate_limited`, and `unavailable`.
Retryability is part of the error contract: only transient rate-limit and
availability failures may be retried, and retries preserve the idempotency key.
Clients record the API version, idempotency key, outcome, HTTP status when an
HTTP response exists, attempt count, and duration in redacted audit metadata.
Provider failure audits include an RPC request ID when an RPC request was sent;
preflight compatibility and capability failures have no RPC request ID.

The `twine-ethereum` reference adapter exposes bounded, read-only Sepolia
market-data reads as `{ instrument, value_minor, observed_block }`. `value_minor`
is the validated integer result of an injected contract read at the recorded
block; the adapter never
interprets it as an order or submits a transaction.
Provider failures retain the RPC method, stable failure code, request ID, and
configured timeout in `FailureAudit`. The adapter reports market-data support
and explicitly reports `supports_live_funds: false`; there is no signer,
credential-custody, or transaction-submission path.

## Foundation command/event contracts

The Rust `twine-core::contracts` module defines the versioned control-plane
envelope used by proposals and downstream decisions. A command includes
`schema_version`, `command_id`, `correlation_id`, account/venue/mode scope,
command digest, input snapshot digest, nonce, expiry, and a typed payload.
Proposals and decisions preserve the proposal, decision, command, and
correlation identifiers for audit reconstruction. Contract consumers must
negotiate a supported schema range and use the stable rejection code rather
than display text.

Before execution, a consumer validates the envelope against the current time,
snapshot and command digests, nonce history, revocation state, capability,
authorization, policy, and risk decisions. Policy and risk evidence is bound to
the command, input snapshot, scope, and correlation; an approved decision must
carry allowed evidence. Any mismatch or denial fails closed. Accepted execution
events are also checked against the submitted quantity and limit price: fills
cannot exceed the requested quantity, buys cannot exceed their limit, and sells
cannot fall below theirs.

Use `DecisionPipeline` at the highest seam: provide the negotiated schema range,
validation context, and nonce registry once, then call `evaluate` with a command
and its proposal/decision identifiers. The resulting `PipelineEvaluation`
retains the exact proposal and decision pair; `audit_event` derives the matching
accepted or rejected root event, preventing callers from pairing a decision with
an unrelated audit event.

Use `AuditExport::new` to package that proposal, decision, and ordered audit
events into one deterministic evidence record. `AuditExport::validate` requires
the trusted digest retained by the audit store in addition to the embedded
digest; it checks schema and identity bindings, nonce reservation, expiry, and
the event chain by replaying the retained records. Duplicate event IDs,
reordered or tampered records, stale evidence, and digest mismatches fail
closed. The embedded digest alone is only a corruption check, not authenticated
tamper evidence. Persistence, access control, retention, trusted-anchor
storage, and redaction remain responsibilities of the consuming audit store.

Production consumers must inject a `NonceStore` implementation backed by their
durable, shared transaction store through `NonceRegistry::with_store`. The
provided in-memory store is intended for tests and single-process fixtures only;
it is not a restart- or multi-instance replay boundary. A production
`NonceStore::register` implementation must atomically check and reserve the
`(account, venue, nonce)` tuple in the same durable transaction; a separate
check-then-write implementation is not a valid replay boundary.

The initial contract supports only `backtest` and `paper` modes. It does not
grant live-funds authority or represent a live execution command.

The foundation boundary is intentionally split into these non-authoritative
roles:

| Boundary | Responsibility | Authority |
| --- | --- | --- |
| Agent | Produce a typed proposal from observed context | No funds, keys, or execution access |
| Strategy | Turn market context into a deterministic or model-assisted proposal | No policy or execution authority |
| Policy and risk | Evaluate the requested command against rules and exposure limits | May allow or reject, never execute |
| Authorization | Check scoped capabilities and revocation state | May authorize a previously approved command, never widen scope |
| Execution adapter | Simulate an approved paper/backtest command | No live-funds authority in this contract |
| Audit store | Retain correlated proposals, decisions, commands, events, and outcomes | Authoritative for retained evidence only |

Backtest and paper consumers use the same envelope and correlation fields, but
their execution adapters remain separate operational paths. A live mode cannot
be selected by deserializing or editing this contract; it requires a later,
independently approved contract.

## Capability lifecycle and operational controls

`twine_core::CapabilityLifecycle` is the stateful operational seam for
risk-bearing actions. Callers issue a bounded `CapabilityGrant`, register an
action with an expiry and optional `ApprovalRequirement`, then call
`authorize` immediately before handing an already-approved command to an
adapter. Delegation cannot widen the parent grant's identity, action, or
expiry. Duplicate approvers, expired approvals, disallowed roles, and unmet
quorum fail closed with stable `LifecycleReason` values.

`revoke` invalidates a grant for subsequent authorization attempts. A
`global`, account, or venue kill switch causes all matching authorization
attempts—including retries—to fail closed. `LifecycleEvent` is an ordered,
reason-coded operational stream for issuance, delegation, approval, revocation,
stop, authorization, and rejection. The in-memory registry is a deterministic
fixture; production consumers must persist these transitions atomically in
their authoritative audit store.

`LifecycleAuditExport` packages lifecycle events into a deterministic,
tamper-evident export bound to an export ID and a SHA-256 digest. Consumers
should retain the export digest in their audit store and pass it to
`LifecycleAuditExport::validate` as the trusted digest; a digest mismatch,
schema-version mismatch, empty event list, or tampered record fails closed.
`LifecycleAuditExport::redacted` creates a separately digested export with
operator-controlled identifiers replaced by salted deterministic tokens.
Event persistence, access control, and durable retention remain responsibilities
of the consuming audit store.

## Deterministic experiment inputs

The Rust `twine_core::experiment::ExperimentInput` contract identifies a
research run with a data snapshot digest, configuration digest, code revision,
adapter-fixture digest, explicit epoch clock, randomness seed, integer cost
model, and sorted named assumptions. `ExperimentInput::new` computes the
`input_digest` over every input field except the stored digest; consumers use
`ExperimentInput::from_json_str` to enforce the bounded JSON input size before
deserialization, then call `validate` to verify the schema, identities, clock
ordering, canonical assumptions, and digest.

Invalid versions, missing or oversized identities, invalid clocks, duplicate or
unordered assumptions, and changed inputs return typed
`ExperimentInputError` states. The contract records identity only: data loading,
strategy execution, leakage/order gates, and result production belong to the
backtest runner. The contract's mode is limited to the existing `backtest` and
`paper` enum variants, so it introduces no live-funds authority.

## Replayable backtest runner

`twine_core::backtest::BacktestRunner` is the highest-seam runner for
`ExecutionMode::Backtest`. It verifies the experiment input, binds a supplied
`DataSnapshot` to its snapshot ID, digest, and required cadence, rejects empty, stale, out-of-clock,
out-of-order, duplicate, zero-price, and over-limit bars, then calls a `Strategy`
once per bar. A strategy receives only the current bar, the fixed randomness
seed, and the prefix ending at that bar; future bars are never exposed through
the runner. The required cadence rejects missing bars. Callers with an adapter
fixture digest as an argument to `run`; the digest is checked against experiment
provenance before execution.

Each action is filled at the current bar's integer price and receives the
experiment's integer commission, slippage, and fixed costs. `BacktestResult`
Version 2 of `BacktestResult` contains the experiment and `strategy_id`, input
and snapshot identities,
embedded clock/seed/cost/assumption/provenance metadata, fills, explicit
ordering/leakage checks, and a deterministic output digest. An unavailable
snapshot is represented by `DataSnapshot::unavailable` and fails with
`BacktestError::DataUnavailable`; oversized snapshots fail with
`ResourceLimitExceeded`. `BacktestResult::equivalent_to` is the replay
equivalence rule:
both results must validate and every versioned field, including the canonical
output digest, must match exactly. Snapshots, actions, and fills have explicit
resource bounds. The `Strategy` trait receives domain data only; venue and
model-provider adapters remain outside the strategy runner. The runner does not
submit venue commands or grant live-funds authority.

## Solana paper execution adapter

`twine_core::SolanaPaperAdapter` is a keyless, deterministic adapter for the
`solana-paper` venue. It accepts only an already evaluated `PipelineEvaluation`
whose scope is `ExecutionMode::Paper`, revalidates the proposal and decision,
checks the supplied `SOL/USDC` quote against the order limit, and returns a
simulated `ExecutionOutcome` plus a validated two-event `AuditExport`.

`PaperExecution::equivalent_to` is the replay-equivalence rule for paper
executions. It validates both trusted audit exports at the same replay point
before requiring exact equality of the simulated fill and audit evidence.

The caller supplies the audit store's trusted export digest and the current
revocation state; the adapter binds the export to that external digest and fails
closed when revoked. The adapter itself has no wallet, RPC client, credential,
or live-adapter selection path. Non-paper scopes, mismatched venues, malformed
proposals or decisions, zero quotes, and limit-price violations fail closed.

## Wallet authentication

1. Send `POST /v1/auth/challenge` with `{"wallet":"<base58-pubkey>"}`.
2. Sign the exact returned `message` bytes with the wallet.
3. Send `POST /v1/auth/verify` with wallet and base58 signature.
4. Use the returned `access_token` as `Authorization: Bearer <token>`.

Challenges are persisted in PostgreSQL, single-use, and expire after five minutes. JWTs expire after 15 minutes. Challenge consumption and rate-limit counters are shared across API instances.

## Store authorization

The caller's wallet is extracted from the JWT. The API reads the current Store account from the configured Solana RPC, verifies its Anchor discriminator and owner-derived PDA, and checks owner/manager membership on every Store-scoped request.

## Products and reports

- `GET /v1/stores/{store}/products` returns products sorted by SKU in a page envelope with `total`, `limit`, `offset`, and `items`.
- `GET /v1/stores/{store}/products?limit=50&offset=100` retrieves a page. The default limit is 100; valid limits are 1 through 500.
- `GET /v1/stores/{store}/report` returns `product_count`, `total_units`, `total_valuation_minor`, and a page of per-product line values.
- Add `?format=csv` to export the report page as CSV. CSV begins with a metadata comment containing the full-report totals and page window, followed by the product rows.

Report totals are computed over the complete Store inventory before pagination. Product rows are deterministically ordered by SKU. All u64 inventory quantities, prices, and valuations are serialized as base-10 decimal strings to preserve the full u64 range in JavaScript clients; product_count and pagination metadata remain JSON integers. All prices and valuations use integer minor currency units; currency and exponent are deployment-level business configuration.

## Inventory movement history

- `GET /v1/stores/{store}/movements` returns confirmed, indexed events for a Store.
- Add `?sku=SKU-1` to filter by normalized SKU.
- Pagination uses `limit` (default 100, range 1–500) and `offset`.
- Each row includes transaction signature, event ordinal, slot, event type, schema version, actor when known, signed quantity delta, resulting stock, reason code, optional external reference, and decoded payload.
- History is an eventually consistent projection. It can lag Solana confirmation; current stock and authorization continue to come from Solana accounts.
- The endpoint is restricted to the Store owner and currently authorized managers. A revoked manager loses access because role checks are performed against current chain state.

The API requires `DATABASE_URL` and `TWINE_CLUSTER` to query the matching indexer projection. It applies the shared SQL migrations at startup.

## Indexer status

- `GET /v1/stores/{store}/indexing-status` returns the last confirmed Product PDA snapshot slot, last indexed transaction slot, estimated slot lag, and the count of mismatches between the latest movement event stock and reconciled on-chain Product stock.
- This endpoint is Store-authenticated. `healthy` is true only when both the confirmed-history polling heartbeat and Product-account reconciliation heartbeat are recent (within 120 seconds) and neither stage has a recorded error. A missing status row means the indexer has not completed its first reconciliation yet.

## Authentication and shared limits

Wallet challenges are persisted in PostgreSQL, expire after five minutes, and are consumed atomically after signature verification. The JWT lifetime is 15 minutes. Challenge replay protection and rate-limit counters are shared across API instances through the database.

Rate limits are 300 GET requests and 60 non-GET requests per client IP per fixed 60-second window, reset from the first request in that window. The API uses the direct TCP peer address. When deployed behind a reverse proxy, configure network-level client-IP handling at the trusted edge; the API does not trust arbitrary `X-Forwarded-For` values. Configure `TWINE_WEB_ORIGIN` to the exact browser origin allowed by CORS.
