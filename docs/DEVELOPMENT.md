# Development guide

## Rust workspace

From the repository root:

```sh
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -A clippy::pedantic
```

## Anchor program

Install the Solana CLI and Anchor CLI versions compatible with Anchor 0.31.1. Then:

```sh
cd programs
anchor build
anchor test
```

The root Cargo workspace deliberately excludes the Anchor workspace.

## Local validator

Start a local Solana validator in another terminal:

```sh
solana-test-validator
```

Set the CLI environment variables:

```sh
export TWINE_RPC_URL=http://127.0.0.1:8899
export TWINE_PROGRAM_ID=Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b
export TWINE_KEYPAIR=~/.config/solana/id.json
```

The checked-in program ID is a development placeholder. Generate and deploy a program keypair before expecting transactions to succeed.
