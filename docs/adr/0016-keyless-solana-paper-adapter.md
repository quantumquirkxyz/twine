# ADR 0016: Keyless Solana Paper Adapter

- Status: Accepted
- Date: 2026-12-31

## Context

The Simulation milestone needs a demonstrable Solana paper execution seam, but
paper mode must never acquire live-funds authority or accidentally select a
live adapter.

## Decision

Implement `twine_core::SolanaPaperAdapter` as a keyless, deterministic adapter
that consumes an already evaluated paper `PipelineEvaluation`. It revalidates
the proposal and decision, applies a supplied integer quote to the typed order,
and emits a simulated fill and validated audit export. It has no wallet,
credentials, RPC client, or live-adapter selection path.

## Consequences

Paper execution remains usable in isolated tests and local simulations without
network access. The adapter rejects non-paper scopes, malformed evidence,
unknown instruments, unavailable prices, and limit-price violations. A later
live adapter, if ever approved, must be a separate implementation and pass the
live-readiness gate; it cannot be selected through this seam.
