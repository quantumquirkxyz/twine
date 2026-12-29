# ADR 0002: Inventory domain invariants

- Status: Accepted
- Date: 2026-12-28

## Context

Inventory identifiers and stock transitions must be deterministic across the CLI, API, and on-chain program.

## Decision

- SKU values are trimmed, uppercased, and limited to 32 UTF-8 bytes.
- Product PDA derivation uses the raw normalized SKU bytes as its seed input.
- Product price must be strictly greater than zero. Monetary amounts are represented off-chain as integer minor units; conversion and currency semantics must be explicit at API boundaries.
- Product deletion is permitted only when stock is zero.
- The walk-in buyer sentinel is the all-zero 32-byte address (`[0; 32]`).
- A store supports at most 16 managers; the owner cannot also be stored as a manager.
- Store account allocation is fixed at 580 bytes.

## Consequences

The domain crate enforces SKU, price, manager, and stock invariants independently of Solana. PDA derivation and account serialization remain chain/program concerns and must be tested against the Anchor implementation.
