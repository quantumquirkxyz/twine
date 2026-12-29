# twine-cli

Clap-based CLI for SKU validation, PDA derivation, and on-chain store/product/stock operations. All tabular output uses `comfy-table`.

## Configuration

- `TWINE_RPC_URL`: Solana RPC URL (default local validator).
- `TWINE_PROGRAM_ID`: deployed program ID (default local development placeholder).
- `TWINE_KEYPAIR`: path to a Solana JSON keypair for transactions.

The same values can be supplied with `--rpc-url`, `--program-id`, and `--keypair`.

## Commands

```sh
twine sku validate "sku-001"
twine pda store <OWNER_PUBKEY>
twine pda product <STORE_PUBKEY> <SKU>

twine store init
twine manager add <STORE_PUBKEY> <MANAGER_PUBKEY>
twine manager remove <STORE_PUBKEY> <MANAGER_PUBKEY>
twine product register <STORE_PUBKEY> <SKU> <NAME> <PRICE_MINOR>
twine product update <STORE_PUBKEY> <SKU> <NAME> <PRICE_MINOR>
twine product delete <STORE_PUBKEY> <SKU>
twine stock add <STORE_PUBKEY> <SKU> <QUANTITY>
twine stock remove <STORE_PUBKEY> <SKU> <QUANTITY>
```

Product updates change the display name and integer-minor-unit price. SKU is immutable because it is part of the Product PDA seed. The update instruction is authorized by the same live on-chain owner/manager check as stock operations.

The wallet keypair is the transaction signer and fee payer. The program enforces owner/manager permissions, SKU, price, and stock invariants. Product prices are integer minor units; the currency and decimal convention must be agreed by the integrating application.

The default program ID is for local development only. Set `TWINE_PROGRAM_ID` to the deployed program ID before interacting with a non-local cluster.
