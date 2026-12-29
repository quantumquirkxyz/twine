# ADR 0005: Explicit inventory movement semantics

- Status: Proposed
- Date: 2026-12-29

## Context

The current program exposes stock increase/decrease operations and emits a StockChanged event with a walk-in buyer sentinel. This is adequate for simple quantity adjustment but does not distinguish receipt, sale, return, damage, correction, or transfer. A buyer field cannot represent the actor who authorized an adjustment.

## Decision

Model stock changes as explicit inventory movements. Each movement records the authorized actor wallet, a bounded reason code, quantity delta, resulting stock, and optional external reference. The SKU remains immutable because it participates in the Product PDA seed. Product name and price may be updated through a separately authorized instruction and a dedicated event.

Do not put customer PII or unbounded free-form notes on-chain. External references must be bounded and opaque. Customer/supplier entities and purchase/sales orders require separate product decisions before implementation.

## Consequences

- Auditable stock history can distinguish operational causes.
- Event and IDL changes require coordinated updates to CLI, indexer, API, and tests.
- Existing event consumers must be versioned or migrated; event compatibility must be explicit.
- The program's fixed account layout should not change unless an independently justified migration plan exists.
