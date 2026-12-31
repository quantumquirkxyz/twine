# ADR 0014: Deterministic Experiment Input Identity

- Status: Accepted
- Date: 2026-12-31

## Context

Research runs must be comparable without relying on mutable workspace state or
implicit clocks. A backtest or paper experiment needs enough identity to
distinguish a reproducible input from an unavailable or altered one.

## Decision

`twine-core::experiment` defines a versioned `ExperimentInput` contract. It
binds data snapshot, configuration, code revision, and adapter-fixture
identities with an explicit epoch clock, integer cost model, randomness seed,
and sorted named assumptions. A SHA-256 `input_digest` covers every field
except the stored digest. Validation rejects unsupported versions, missing or
oversized identities, invalid clock ranges, duplicate or unordered
assumptions, and digest mismatches.

The contract is limited to backtest and paper inputs. It does not load data,
run strategies, or introduce live-funds authority; replay and leakage/order
gates belong to the subsequent runner ticket.

## Consequences

Equivalent serialized inputs have the same identity and can be verified after
transport. Any change to provenance, seed, costs, assumptions, clock, or
strategy identity requires a new digest. Integer costs avoid floating-point
replay differences. Assumption ordering is canonical and therefore part of the
contract rather than an incidental collection-order choice.
