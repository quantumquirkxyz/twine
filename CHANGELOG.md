# Changelog

## Unreleased

- Add a bounded, versioned deterministic experiment-input identity contract for
  backtest and paper research runs.

- Added the `twine-core::contracts::AuditExport` evidence contract with trusted
  digest validation, replay checks, and fail-closed expiry handling.
- Added the `twine-core::contracts::DecisionPipeline` highest-seam API for
  fail-closed policy, risk, capability, authorization, and audit evaluation.
