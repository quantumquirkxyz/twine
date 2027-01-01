# Reproducible Backtesting

Twine backtests are research artifacts, not profitability claims. Run them only
with fixed inputs and retain the resulting identities for comparison.

## 1. Fix the experiment inputs

Create an `ExperimentInput` with:

- the immutable data snapshot ID and digest;
- configuration, code revision, and adapter-fixture digests;
- an explicit epoch clock and randomness seed;
- integer commission, slippage, and fixed costs; and
- sorted named assumptions.

The input's SHA-256 `input_digest` must validate before execution. A changed
input is a new experiment, not a continuation of the old one.

## 2. Run through the backtest seam

Pass the validated input, the matching `DataSnapshot`, the expected
adapter-fixture digest, and a strategy to
`twine_core::BacktestRunner::run`. The runner rejects stale, empty, unordered,
duplicate, incomplete, or out-of-window data before strategy execution.

Strategies see only the current bar and its prefix. They cannot receive future
bars through the runner API. The runner applies integer costs and emits a
versioned `BacktestResult` containing provenance, leakage and ordering checks,
fills, and an output digest.

## 3. Replay and compare

Replay with the same validated input, snapshot, fixture digest, and strategy
revision. Use `BacktestResult::equivalent_to` for strict comparison; it
validates both results and compares every versioned field and digest.

If data is unavailable or altered, keep the run as an explicit failure
(`DataUnavailable`, `StaleSnapshot`, `FixtureMismatch`, or the relevant
validation error). Do not
substitute a different snapshot or infer a result.

## Boundaries

This loop has no live-funds authority. Venue and model integrations remain
adapters, and backtest, paper, and live modes remain separate operational
modes. Costs, leakage controls, and provenance are evidence for reproducibility,
not evidence of future returns.
