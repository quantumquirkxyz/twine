# Engineering audit and modernization plan

**Repository:** `quantumquirkxyz/twine`  
**Audit baseline:** PR #8, branch `feat/twine-product-completion`  
**Review date:** 2026-12-29  
**Scope:** source inspection of the Rust workspace, Anchor program, API, indexer, web client, Kiri container configuration, migrations, documentation, and GitHub Actions.

> This is a static repository review. It is not a claim that the application was compiled, tested, fuzzed, penetration-tested, deployed, or verified against a live Solana cluster in this review session. Findings that require runtime evidence remain open until CI or reproducible operator evidence is available.

## Execution tracking

The staged implementation is tracked in GitHub issues so each phase has explicit roles, scope, acceptance criteria, and verification evidence:

1. [Phase 0 — stabilize PR #8 and establish reproducible verification](https://github.com/quantumquirkxyz/twine/issues/9)
2. [Phase 1 — Rust core quality, contracts, and test engineering](https://github.com/quantumquirkxyz/twine/issues/10)
3. [Phase 2 — indexer reliability, replay, and analytical data interfaces](https://github.com/quantumquirkxyz/twine/issues/11)
4. [Phase 3 — developer experience, SDK, Python, and agent adapters](https://github.com/quantumquirkxyz/twine/issues/12)
5. [Phase 4 — production engineering, observability, security, and release provenance](https://github.com/quantumquirkxyz/twine/issues/13)

Phases are sequential. A phase is not complete until its acceptance criteria have reproducible evidence; issue creation or documentation alone does not count as implementation.

## Executive assessment

Twine has a credible multi-component foundation: a Rust domain crate, Solana adapter, CLI, Anchor program, Axum API, PostgreSQL event projection, indexer, wallet-connected React client, Kiri container packaging, and architecture decision records. The most important design decision is already explicit and should remain non-negotiable: Solana accounts are authoritative for current state and authorization; PostgreSQL is a rebuildable read model.

The repository is not yet a general-purpose data, finance, blockchain, or agent framework. Its strongest and most defensible identity is a **Rust-first, event-driven, verifiable inventory and state-projection system**. General-purpose integrations should be built as optional adapters and examples around stable domain/event contracts rather than by adding unrelated dependencies to the core.

## Maturity snapshot

| Area | Assessment | Main reason |
| --- | --- | --- |
| Rust workspace boundaries | Good foundation | Core, chain, CLI, API, and indexer are separate packages |
| On-chain invariants | Good foundation; deeper tests needed | Checked arithmetic, role checks, PDA seeds, bounded events |
| API security | Partial | Wallet challenge/JWT and current on-chain role checks exist |
| Indexer correctness | Partial | Cursor, decoder, persistence, lease, and reconciliation exist; scale/recovery evidence is incomplete |
| Data model | Partial | Immutable events and projections exist; replay tooling needs strengthening |
| Web client | Functional baseline | Wallet flows exist; E2E, accessibility, and large-data behavior need testing |
| CI/CD | Needs hardening | CI previously wrote generated changes; validator workflow regenerated lockfiles |
| Operations | Early stage | Kiri container and health endpoints exist; observability and backup/restore remain |
| Documentation | Good baseline | Core docs and ADRs exist; contributor/security/release guides remain |

## Findings

Severity is relative to the current development-stage repository, not a deployed production environment.

### P1 — correctness and integrity

1. **Product account integrity — partially fixed in this branch.** The shared chain decoder enforces the fixed 161-byte Product account layout, bounds Borsh SKU/name lengths before allocation, and exposes domain/PDA validation. The API invokes validation on product and report reads; the indexer checks normalized SKU and the derived PDA bump. Tests cover malformed bump/domain data and oversized account/string inputs. The chain-agnostic core exports and enforces the 64-byte product-name contract. Remaining work: property/fuzz tests, cross-adapter golden fixtures, and continued verification that every adapter checks account ownership and PDA constraints.

2. **Indexer start-slot boundary — fixed in this branch.** Initial backfill now treats `TWINE_INDEXER_START_SLOT` as inclusive and has a unit test proving that transactions at the configured slot are not skipped. Add an integration test with multiple signatures sharing the boundary slot and document the operator contract.

3. **Indexing and reconciliation are not proven at scale.** Signature discovery accumulates the full unprocessed backlog in memory before processing. Product reconciliation fetches the complete filtered `getProgramAccounts` result in one RPC response, and the API fetches all Store products before applying pagination in memory. Introduce bounded batches, provider capability checks, explicit maximums, and documented large-store behavior.

4. **CI must be a read-only verifier.** The previous `ci.yml` requested `contents: write`, generated lockfiles, formatted files, and committed/pushed changes from the workflow. This makes verification mutate its own input. The workflow has now been changed to read-only permissions, committed lockfiles, explicit formatting checks, separate Rust/web/container jobs, and no bot commits. The standalone banking example has no committed lockfile, so its test command intentionally does not use `--locked`.

5. **Duplicate Anchor workflows create redundant and divergent execution paths.** The branch contained both `anchor-integration.yml` and `anchor-validator.yml`, with different Node versions and dependency resolution. The duplicate has been removed and the remaining validator workflow no longer regenerates the Anchor lockfile.

### P2 — resilience, security, and operability

6. **RPC ingestion needs bounded retry policy and observable backpressure — partially implemented.** The indexer now retries connection/timeout failures and HTTP 429/5xx responses with a bounded exponential delay and a retry budget. Non-retryable HTTP responses and JSON-RPC application errors fail immediately. Still required: true jitter, classification of temporarily unavailable transaction history, bounded concurrency/per-cycle budgets, explicit quarantine handling for unsupported event versions, and tests for retry behavior. Do not advance the cursor past an event that failed durable processing.

7. **Cursor recovery needs an operator-safe procedure.** Document how to inspect the stored signature, restart from a known slot, replay idempotently, and verify reconciliation. Any cursor rewind must be an explicit operator action with an audit record; never silently reset a missing cursor.

8. **Projection reconciliation needs stronger invariants.** Current stock comparison is useful but insufficient to establish complete projection correctness. Add tests and metrics for missing products, stale products, duplicate identities, event/account disagreement, unsupported event versions, and snapshot slot ordering. Treat reconciliation snapshots as point-in-time observations, not as an atomic view across every account unless the RPC provider guarantees it.

9. **API pagination is not a resource bound on chain reads.** Product listing and reports retrieve all Product accounts before slicing a page. Introduce provider-aware account pagination or an indexed search projection with an explicit freshness indicator. Preserve the rule that writes and authorization always use current on-chain state.

10. **Database migrations are applied by both API and indexer at startup.** This is convenient locally but couples application startup to schema mutation and complicates rolling deployments. Move production migrations to a dedicated one-shot release step; retain an explicit local-development convenience path if desired.

11. **Rate limiting behind an ingress requires deployment discipline.** The API uses the direct socket peer rather than trusting arbitrary forwarded headers. Behind a reverse proxy, this can aggregate users under the proxy IP. Add trusted-proxy support only with explicit trusted CIDRs and network restrictions, or enforce per-client limits at the ingress.

12. **Container and runtime health are incomplete.** API has a healthcheck; the indexer has no dedicated health endpoint or container healthcheck. Add process liveness, dependency readiness, last-success timestamps, and alertable metrics without making a transient RPC outage cause uncontrolled restart loops.

13. **Authentication should adopt a documented SIWS-style domain binding.** Current challenges are wallet-bound, expiring, and single-use. Consider a structured message containing domain, URI, chain/cluster, nonce, issued-at, and expiration, with strict verification and compatibility tests. Maintain single-use consumption under concurrency.

14. **Dependency and workflow supply-chain controls are not evidenced.** Add Dependabot/Renovate, `cargo audit` or `cargo deny`, npm dependency review, action SHA pinning, SBOM generation, image scanning, and least-privilege workflow permissions. Establish a documented exception process for advisories.

15. **The web transaction lifecycle needs end-to-end coverage.** Validate disconnected wallet, unsupported message signing, rejected signatures, expired sessions, pending projection, RPC timeout, failed confirmation, manager revocation, and multiple Store selection. Add keyboard/accessibility and responsive checks.

### P3 — maintainability and developer experience

16. **Cross-language instruction/event contracts are handwritten in multiple places.** Anchor instruction names, discriminators, Borsh layouts, reason discriminants, and TypeScript encoders must remain synchronized. Prefer generated IDL-derived clients and a versioned event contract with compatibility fixtures. Until generation is adopted, add golden byte fixtures shared across Rust and TypeScript.

17. **Error types and module structure should be more expressive.** Keep domain errors in `twine-core`; isolate RPC transport and account decoding in `twine-chain`; split large API and indexer binaries into config, handlers/use cases, persistence, RPC, and event modules. Avoid a premature microservice split.

18. **The Rust quality bar should be explicit and enforceable.** Keep `unsafe_code = "forbid"`; add rustdoc examples, doctests, property tests for numeric invariants, fuzz targets for Borsh/account decoders, and a declared/tested MSRV. Do not claim the current `rust-version` is the actual MSRV until it is exercised in CI.

19. **The CLI needs a stable automation interface.** Add global JSON output, deterministic exit codes, structured errors, configuration precedence, command examples, and non-interactive behavior. Keep secret material out of arguments and logs where practical.

20. **Docs need contributor and release workflows.** Add CONTRIBUTING, SECURITY, CODE_OF_CONDUCT, changelog/release policy, configuration reference, threat model, and incident/restore runbooks. Each documented command should be tested in CI or clearly marked operator-only.

## Modernization target

### Product positioning

Twine should become a modular Rust toolkit for verifiable, event-driven state management, demonstrated through an on-chain inventory application. Its differentiators should be Rust domain modeling with explicit invariants and lossless numeric handling; verifiable state transitions anchored to Solana/Anchor; versioned, replayable event contracts and rebuildable projections; strong auditability and deterministic exports; and clear adapters for data pipelines and automation.

Do not describe Twine as a generic financial engine, blockchain framework, or agent platform until those integrations exist and have independent tests.

### Target architecture

```mermaid
flowchart TB
  subgraph Interfaces
    CLI[CLI / JSON automation]
    WEB[Wallet web client]
    SDK[Optional Rust SDK]
    MCP[Optional read-only agent adapter]
  end
  subgraph Application
    API[Axum API]
    USE[Application use cases]
  end
  subgraph Domain
    CORE[twine-core: invariants and value objects]
    CONTRACTS[Versioned event and API contracts]
  end
  subgraph Adapters
    CHAIN[Solana / Anchor adapter]
    INDEXER[Bounded event ingestion and replay]
    DB[(PostgreSQL projections)]
    EXPORT[JSONL / CSV / optional Parquet]
  end
  CLI --> USE
  WEB --> API
  SDK --> USE
  MCP --> API
  API --> USE
  USE --> CORE
  CHAIN --> CORE
  INDEXER --> CONTRACTS
  INDEXER --> DB
  CHAIN --> CONTRACTS
  API --> CHAIN
  API --> DB
  DB --> EXPORT
```

The diagram describes a target boundary, not a claim that all these components exist today. SDK, MCP, and Parquet adapters are proposed optional work.

## Delivery plan

### Phase 0 — stabilize the current PR

- [x] Remove write permissions and automatic commits from the main CI workflow.
- [x] Verify formatting instead of rewriting source during CI.
- [x] Use committed workspace and Anchor lockfiles in their relevant jobs.
- [x] Separate Rust, web, and container checks.
- [x] Remove the duplicate Anchor validator workflow.
- [ ] Validate the new workflow on GitHub and resolve actual failing jobs. Formatting and wallet web checks have passed on the latest reviewed commit; the Rust workspace test exposed and led to a correction of an API CSV fixture type mismatch. The rerun is pending.
- [ ] Confirm the Anchor validator job runs successfully with its pinned toolchain and committed lockfile; the latest run is still in progress.
- [x] Include the configured start slot in initial backfill and add a boundary unit test.
- [x] Validate Product PDA/bump and domain constraints in the shared chain decoder, API reads, and indexer.
- [ ] Add a Localnet end-to-end test covering owner, manager, revocation, product updates, movements, indexing, and reconciliation.

### Phase 1 — Rust correctness and API contracts

- Introduce validated account types and shared decoding errors.
- Add property tests for stock arithmetic, valuation overflow, SKU normalization, and movement direction.
- Add fuzz targets for Store/Product account decoders and event Borsh decoding.
- Define versioned API/event schemas and golden fixtures.
- Generate TypeScript instruction clients from the Anchor IDL.
- Split API and indexer modules while keeping deployment topology simple.

**Exit criteria:** malformed input is rejected consistently; cross-language fixtures match; unit, property, fuzz smoke, and integration tests pass.

### Phase 2 — indexer reliability and scale

- Process signature history in bounded batches with explicit RPC budgets.
- Implement cursor replay/backfill tooling and safe recovery procedures.
- [x] Add an initial bounded retry/backoff policy for transient transport and HTTP 429/5xx failures.
- [ ] Complete retry classification/tests, add per-cycle budgets and bounded concurrency, and quarantine unsupported event versions.
- Support provider-aware account snapshot pagination or document a hard supported limit.
- Add projection repair and deterministic reconciliation reports.
- Add metrics for cursor lag, poll duration, RPC errors, decode failures, replay counts, lease status, reconciliation age, and mismatches.

**Exit criteria:** restart, duplicate delivery, backlog, provider outage, cursor recovery, and reconciliation tests pass without skipped or double-counted events.

### Phase 3 — developer experience and integration surfaces

- Add CLI JSON output and stable automation contracts.
- Publish a small Rust SDK for supported domain and API types.
- Add JSONL/CSV exports first; add optional Arrow/Parquet only when a real analytics use case and benchmarks justify the dependency.
- Provide examples for a Python data-science consumer, blockchain event consumer, and finance/audit reporting pipeline.
- Add an optional read-only MCP/agent adapter. Any write operation must require explicit wallet authorization and user confirmation; the agent must never receive custody of private keys.

**Exit criteria:** external consumers can integrate without depending on internal modules or duplicating serialization rules.

### Phase 4 — production operations and release engineering

- Separate database migration execution from API/indexer startup.
- Add health/readiness semantics and structured metrics/tracing.
- Add backup/restore drills, secret rotation, trusted ingress, and incident runbooks.
- Add SBOM, dependency scanning, container scanning, and release provenance.
- Run load and security tests; complete Devnet soak and rollback rehearsal.

**Exit criteria:** a tagged release is reproducible from a commit, has verifiable artifacts and documented operational evidence, and requires explicit operator approval for deployment or upgrade.

## Suggested agent review lanes

Use independent reviewers with non-overlapping deliverables, then require a lead integrator to reconcile conflicts:

1. **Rust/domain reviewer:** invariants, API design, errors, tests, MSRV.
2. **Solana/Anchor reviewer:** PDA/account validation, instruction contracts, IDL, event compatibility.
3. **Indexer/data reviewer:** pagination, replay, idempotency, consistency, reconciliation.
4. **API/security reviewer:** SIWS, JWT, authorization, rate limits, input bounds, threat model.
5. **DevOps/CI reviewer:** workflows, containers, dependency provenance, deployment, observability.
6. **DX/documentation reviewer:** README, examples, CLI ergonomics, contribution and release documentation.
7. **Integration lead:** issue dependencies, architecture decisions, regression gates, and final acceptance.

Reviewers should return evidence, file/line references, severity, reproduction steps, and a proposed fix. Do not accept generic recommendations without repository-specific evidence.

## Release gate

A release is not ready merely because a build succeeds. Require:

- [ ] Formatting, Clippy, unit, property, and doctests.
- [ ] Anchor build, host tests, and Localnet validator tests.
- [ ] PostgreSQL migration and integration tests.
- [ ] Indexer replay, duplicate, ordering, restart, and cursor recovery tests.
- [ ] API authentication, authorization revocation, rate-limit, and Store-isolation tests.
- [ ] Web build, accessibility checks, and owner/manager browser E2E.
- [ ] Container build, SBOM, vulnerability scan, and configuration validation.
- [ ] Devnet smoke test, program/IDL provenance, and rollback rehearsal.
- [ ] Backup/restore evidence, monitoring, alerting, and operational runbooks.

No Devnet/Mainnet deployment, program upgrade, key custody change, or mainnet data migration is authorized by this audit.
