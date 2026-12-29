# Twine CLI

The CLI derives Store/Product PDAs and submits wallet-signed Anchor instructions. Set `TWINE_RPC_URL`, `TWINE_PROGRAM_ID`, and `TWINE_KEYPAIR`, or pass the corresponding global flags.

## Stock operations

Legacy-compatible commands remain available:

```sh
twine stock add <STORE> <SKU> <QUANTITY>
twine stock remove <STORE> <SKU> <QUANTITY>
```

These commands emit the versioned movement event with reason `LegacyUnspecified`. New integrations should use explicit reason-coded adjustments:

```sh
twine stock adjust <STORE> <SKU> <SIGNED_DELTA> <REASON> [EXTERNAL_REFERENCE]
```

Reasons and allowed directions:

| Reason | Delta |
| --- | --- |
| `purchase`, `return`, `transfer-in` | Positive |
| `sale`, `damage`, `transfer-out` | Negative |
| `correction` | Either non-zero direction |

The optional external reference is limited to 64 UTF-8 bytes. It should be an opaque business reference, not personal data. The on-chain event records schema version, store, SKU, signer wallet, signed delta, resulting stock, reason, and optional reference. The existing `StockChanged` event remains emitted for compatibility.
