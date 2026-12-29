# Twine

Twine is a Rust workspace for Web3 inventory management on Solana. The architecture separates the domain model, Solana integration, command-line client, HTTP API, and Anchor program.

> **Status:** foundational implementation is in place on the feature branch. The Rust workspace and Anchor host tests are validated by CI. The validator-backed Anchor suite is provided for local execution; deployment readiness still requires a real program keypair/ID, production secret storage, and infrastructure hardening.

## Workspace

| Path | Responsibility |
| --- | --- |
| `crates/twine-core` | Chain-agnostic SKU, product, store, inventory, and report domain |
| `crates/twine-chain` | Solana RPC adapter, PDA derivation, and Anchor account decoding |
| `apps/twine-cli` | Clap transaction CLI; `comfy-table` is the sole table renderer |
| `apps/twine-api` | Axum wallet challenge/JWT authentication, live role checks, products, JSON/CSV reports |
| `programs/programs/twine-program` | Standalone Anchor program and validator integration tests |
| `examples/banking_system` | Preserved original Rust banking exercise |

## Core invariants

- SKU values are normalized to uppercase and limited to 32 UTF-8 bytes.
- Product price must be greater than zero and is represented off-chain in integer minor units.
- A Store supports at most 16 managers; the owner cannot also be a manager.
- Product deletion is permitted only when stock is zero.
- Store account allocation is exactly 580 bytes.
- Product PDA derivation uses the normalized SKU's raw UTF-8 bytes.
- Walk-in buyer sentinel is `[0; 32]`.

See [architecture decisions](docs/adr/) for the accepted decisions and [development guide](docs/DEVELOPMENT.md).

## Build and test

From the repository root:

```sh
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -A clippy::pedantic
```

For the standalone Anchor workspace:

```sh
cd programs
yarn install
cargo test --workspace
anchor build
anchor test
```

## Local execution

- CLI usage: [apps/twine-cli/README.md](apps/twine-cli/README.md)
- API configuration and routes: [apps/twine-api/README.md](apps/twine-api/README.md)
- Docker deployment: [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md)

The checked-in program ID is a development placeholder. Generate and deploy a program keypair before sending transactions to a non-local cluster. This repository is not represented as production-ready.
