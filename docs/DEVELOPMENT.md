# Development guide

## Rust workspace

From the repository root:

```sh
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -A clippy::pedantic
cargo test --manifest-path examples/banking_system/Cargo.toml
```

## Anchor program

Install the Solana CLI and Anchor CLI 0.32.2 and Solana CLI 2.3.0. Then:

```sh
cd programs
yarn install
cargo test --workspace
anchor build
anchor test
```

The root Cargo workspace deliberately excludes the independent Anchor workspace. Anchor's workspace root is `programs/`, and its program crate lives under `programs/programs/twine-program/`.

## Local validator

Anchor CLI manages the local validator for `anchor test`. To run one manually, use another terminal:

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
