# Twine

Twine is a Rust and Solana inventory-management system. Its on-chain Anchor program owns authoritative store, product, authorization, and stock state; the API and future indexer provide query projections without replacing that authority.

> **Project status:** the repository currently contains the foundational on-chain inventory MVP (Anchor program, Rust domain and chain crates, signing CLI, and read-only HTTP API). Product-completion work is tracked in [the implementation roadmap](docs/ROADMAP.md). A successful CI build is not equivalent to a production deployment.

## Workspace

| Path | Responsibility |
| --- | --- |
| crates/twine-core | Chain-agnostic SKU, product, store, inventory, and report domain |
| crates/twine-chain | Solana RPC adapter, PDA derivation, and Anchor account decoding |
| apps/twine-cli | Wallet-backed transaction CLI |
| apps/twine-api | Axum wallet challenge/JWT authentication and inventory queries |
| programs/programs/twine-program | Anchor program and on-chain invariants |
| examples/banking_system | Preserved original Rust banking exercise |

## Architecture

The intended separation between authoritative state, transaction execution, and query projections is:

```mermaid
flowchart TB
  U[Store owner / manager] --> CLI[Twine CLI]
  U --> UI[Web application - planned]
  CLI --> RPC[Solana RPC]
  UI --> API[Twine HTTP API]
  API --> RPC
  RPC --> P[Anchor program]
  P --> S[(Store PDA)]
  P --> PR[(Product PDAs)]
  P -. emits events .-> IX[Event indexer - planned]
  IX --> DB[(PostgreSQL read projection - planned)]
  API -. historical queries .-> DB
  API -->|current authoritative state| RPC
```

**Authority rule:** Solana accounts remain the source of truth for current ownership, manager authorization, product attributes, and stock. PostgreSQL is a rebuildable read model for event history and search; it must never independently authorize a mutation or silently override on-chain state.

## Current invariants

- SKU values are normalized to uppercase and limited to 32 UTF-8 bytes.
- Product price is greater than zero and represented off-chain in integer minor units.
- A Store supports at most 16 managers; the owner cannot also be a manager.
- Product deletion is permitted only when stock is zero.
- Store account allocation is exactly 580 bytes.
- Product PDA derivation uses normalized SKU UTF-8 bytes.
- Walk-in buyer sentinel is [0; 32].
- New stock adjustments emit versioned `InventoryMovementRecorded` events with signer, signed delta, resulting stock, reason code, and an optional bounded external reference. Legacy stock instructions remain supported and are marked `LegacyUnspecified` in the new event contract.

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
yarn tsc --noEmit
cargo test --workspace
anchor build
anchor test
```

## Documentation

- [Architecture and data flows](docs/ARCHITECTURE.md)
- [Implementation roadmap and acceptance gates](docs/ROADMAP.md)
- [API reference](docs/API.md)
- [Deployment and production hardening](docs/DEPLOYMENT.md)
- [Development guide](docs/DEVELOPMENT.md)
- [Architecture decision records](docs/adr/)

## Deployment status

The checked-in program ID is a development placeholder and Anchor is configured for Localnet. No Devnet or Mainnet deployment is implied. A real deployment requires a generated program keypair/ID, a reviewed IDL, funded deployment authority, verified program build, secure secret handling, and explicit operator approval. See [deployment requirements](docs/DEPLOYMENT.md).
