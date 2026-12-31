# ADR 0015: Replayable Backtest Runner Boundary

- Status: Accepted
- Date: 2026-12-31

## Context

The experiment input contract identifies a run but deliberately does not load
data or execute strategy logic. A runner is needed to replay fixed inputs
without allowing stale, unordered, or future data to silently affect results.

## Decision

`twine_core::backtest::BacktestRunner` is the highest seam for deterministic
backtests. It validates the input and binds a supplied `DataSnapshot` to its
declared ID and digest. Bars must be non-empty, bounded, within the experiment
clock, strictly ordered by `(epoch, instrument)`, and unique; a declared cadence
rejects missing bars. Strategies receive a current bar, the fixed randomness
seed, and only the prefix through that bar. Actions execute at the
current integer price and use the input's integer commission and slippage
costs. The versioned result records full reproducibility metadata, provenance,
fills, ordering/leakage checks, resource bounds, and a SHA-256 output identity.
`BacktestResult::equivalent_to` is the strict replay-equivalence rule: both
outputs must validate and match every versioned field, including the canonical
digest. The runner requires and verifies the caller's adapter-fixture digest
before the strategy executes.

The runner accepts only `backtest` mode and never submits venue commands or
introduces live-funds authority.

## Consequences

Replay is deterministic for the same validated input, snapshot, and strategy
behavior. Snapshot changes fail as stale rather than producing a misleading
comparison. A strategy cannot access future bars through the runner API, while
the explicit result checks make audit and comparison evidence inspectable.
