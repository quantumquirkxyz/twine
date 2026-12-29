# ADR 0006: Versioned inventory movement events

- Status: Accepted for the current development branch
- Date: 2026-12-29

## Context

The original `StockChanged` event does not identify the signer or the business reason for a stock change. Its `buyer` field is populated with the walk-in sentinel for both stock increases and decreases, so it cannot be treated as the actor or as a reliable sales/customer identity.

Changing the original event fields would break existing event decoders. Expanding Store or Product account layouts would also create an unnecessary account migration.

## Decision

Add the `InventoryMovementRecorded` event without changing account layouts or the existing `StockChanged` event. New clients should use `adjust_stock`, which validates a signed, non-zero delta, a reason code, and an optional external reference. Existing increase/decrease instructions remain callable and emit the new event with `LegacyUnspecified` for compatibility.

Event schema version 1 fields, in Borsh order:

1. `schema_version: u8` (currently 1)
2. `store: Pubkey`
3. `sku: String`
4. `actor: Pubkey` (the authorized transaction signer)
5. `delta: i128` (signed stock change)
6. `resulting_stock: u64`
7. `reason: InventoryMovementReason`
8. `external_reference: Option<String>`

The enum variant order is part of the wire contract:

| Borsh discriminant | Variant |
| ---: | --- |
| 0 | LegacyUnspecified |
| 1 | Purchase |
| 2 | Sale |
| 3 | Return |
| 4 | Damage |
| 5 | TransferIn |
| 6 | TransferOut |
| 7 | Correction |

Direction constraints are enforced by the program: Purchase, Return, and TransferIn require a positive delta; Sale, Damage, and TransferOut require a negative delta; Correction permits either direction. Zero is always rejected. The external reference is optional, non-empty when present, and limited to 64 UTF-8 bytes.

## Consequences

- Indexers can attribute each new movement to the actual authorized signer.
- Existing `StockChanged` consumers remain compatible.
- Legacy instructions produce an explicit `LegacyUnspecified` reason; downstream systems must not infer a purchase or sale from their sign alone.
- The event decoder must reject unsupported schema versions and preserve the raw payload.
- External references are opaque business identifiers and must not contain personal data.
- The `i64` instruction delta intentionally bounds a single explicit adjustment; the resulting stock remains a checked `u64`.
