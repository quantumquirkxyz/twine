# Twine Anchor program

This is a standalone Anchor workspace, excluded from the root Cargo workspace.

## Toolchain

Install compatible Solana and Anchor CLI versions. From the `programs/` directory:

```sh
yarn install
anchor build
anchor test
```

The Anchor test suite starts a local validator and checks Store initialization, owner exclusion, duplicate and maximum manager handling, SKU/price validation, product creation, stock bounds, and deletion only at zero stock.

## Program invariants

- Store PDA seeds: `[b"store", owner_pubkey]`.
- Product PDA seeds: `[b"product", store_pubkey, normalized_sku_utf8]`.
- Store allocation: exactly 580 bytes, including the Anchor discriminator.
- SKU: already trimmed, uppercase, non-empty, at most 32 UTF-8 bytes.
- Product name: trimmed and at most 64 UTF-8 bytes.
- Product price: strictly positive.
- Manager capacity: 16; owner cannot be a manager.
- Product deletion: stock must be zero.
- Walk-in buyer sentinel: `[0; 32]`.

The program ID is a local development placeholder. Before deployment, generate or select the deployment keypair and update `declare_id!`, `programs/Anchor.toml`, and the generated IDL consistently.
