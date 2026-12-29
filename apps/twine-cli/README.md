# twine-cli

The CLI currently provides domain SKU validation and deterministic PDA inspection.

## Usage

```sh
cargo run -p twine-cli -- sku validate "sku-001"
cargo run -p twine-cli -- pda store <OWNER_PUBKEY>
cargo run -p twine-cli -- pda product <STORE_PUBKEY> <SKU>
```

Set `TWINE_PROGRAM_ID` or pass `--program-id` to target a deployed program. The checked-in ID is a local development placeholder.

The transaction commands for store creation, product registration, stock adjustments, and manager administration are not yet implemented. They will be added with the generated Anchor client/IDL integration; the current commands do not submit transactions.
