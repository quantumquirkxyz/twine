# Changelog

## Unreleased

- Add a deny-by-default, paper-only readiness evidence package with linked
  rehearsal evidence, named approvals, expiry, residual-risk ownership, and
  package-integrity validation.
- Add a bounded, versioned deterministic experiment-input identity contract for
  backtest and paper research runs.
- Add a read-only Ethereum Sepolia market-data adapter reference and Python
  external client contract tests.
- Strengthen adapter compatibility and capability negotiation, and audit
  Ethereum response-shape and numeric conversion failures.
- Add a replayable backtest runner with bounded snapshots/actions/results,
  explicit ordering, leakage, cadence, and reproducibility checks.
- Document the strict validated replay-equivalence contract
  (`BacktestResult::equivalent_to`) for comparing replay outputs.
- Record `strategy_id` in backtest results and distinguish unavailable snapshots
  from oversized snapshot resource-limit failures; bump the result schema to
  version 2.
- Add a keyless `twine_core::SolanaPaperAdapter` for the `solana-paper` venue:
  it revalidates an evaluated paper proposal, simulates a bounded fill against a
  supplied quote, and emits an audit export bound to a store-trusted digest and
  current revocation state, with no wallet, RPC client, credential, or
  live-adapter selection path.

- Added the `twine-core::contracts::AuditExport` evidence contract with trusted
  digest validation, replay checks, and fail-closed expiry handling.
- Added the `twine-core::contracts::DecisionPipeline` highest-seam API for
  fail-closed policy, risk, capability, authorization, and audit evaluation.
- Add `twine_core::CapabilityLifecycle` for scoped capability issuance,
  constrained delegation, expiry, revocation with cascading delegation
  invalidation, approval quorum and independent review, kill switches, replay
  protection, risk-limit controls (exposure, concurrency, slippage, leverage,
  loss limits), and tamper-evident `LifecycleAuditExport`. No live-funds
  authority is introduced.
