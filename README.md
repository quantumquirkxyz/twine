# Twine

Twine is a Rust and Solana inventory-management system. Its on-chain Anchor program owns authoritative store, product, authorization, and stock state; the API and event indexer provide query projections without replacing that authority.

> **Project status:** the repository currently contains the on-chain inventory application with Anchor program, Rust domain/chain crates, signing CLI, wallet-connected web client, authenticated HTTP API, and PostgreSQL event indexer. Product-completion work is tracked in [the implementation roadmap](docs/ROADMAP.md). A successful CI build is not equivalent to a production deployment.

## Workspace

| Path | Responsibility |
| --- | --- |
| crates/twine-core | Chain-agnostic SKU, product, store, inventory, and report domain |
| crates/twine-chain | Solana RPC adapter, PDA derivation, and Anchor account decoding |
| apps/twine-cli | Wallet-backed transaction CLI |
| apps/twine-api | Axum wallet challenge/JWT authentication, live inventory, reports, and indexed movement history |
| apps/twine-indexer | Confirmed Solana event poller, event decoder, and PostgreSQL history projection |
| apps/twine-web | Vite/React wallet-connected inventory client |
| programs/programs/twine-program | Anchor program and on-chain invariants |
| examples/banking_system | Preserved original Rust banking exercise |

## Architecture

The intended separation between authoritative state, transaction execution, and query projections is:

```mermaid
flowchart TB
  U[Store owner / manager] --> CLI[Twine CLI]
  U --> UI[Wallet-connected web application]
  CLI --> RPC[Solana RPC]
  UI --> API[Twine HTTP API]
  API --> RPC
  RPC --> P[Anchor program]
  P --> S[(Store PDA)]
  P --> PR[(Product PDAs)]
  P -. emits events .-> IX[Event indexer]
  IX --> DB[(PostgreSQL read projection)]
  API -. historical queries .-> DB
  API -->|current authoritative state| RPC
```

**Authority rule:** Solana accounts remain the source of truth for current ownership, manager authorization, product attributes, and stock. PostgreSQL is a rebuildable read model for event history and search; it must never independently authorize a mutation or silently override on-chain state.


The indexer uses a PostgreSQL advisory lease per cluster/program pair to prevent competing workers from advancing the same cursor. Its poll and reconciliation heartbeats are independent. API inventory quantities and monetary minor-unit values are emitted as decimal strings so JavaScript clients preserve the full on-chain `u64` range.

## Current invariants

- SKU values are normalized to uppercase and limited to 32 UTF-8 bytes.
- Product price is greater than zero and represented off-chain in integer minor units.
- Product names are limited to 64 UTF-8 bytes; the chain-agnostic core and Anchor account contract enforce the same limit.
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
cargo test --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D clippy::correctness -D clippy::suspicious -A clippy::pedantic
```

For the standalone Anchor workspace:

```sh
cd programs
yarn install --frozen-lockfile
yarn tsc --noEmit
cargo test --workspace
anchor build
anchor test
```

## Documentation

- [Engineering audit and modernization plan](docs/AUDIT.md)
- [Contributor guide](CONTRIBUTING.md)
- [Security policy](SECURITY.md)
- [Architecture and data flows](docs/ARCHITECTURE.md)
- [Implementation roadmap and acceptance gates](docs/ROADMAP.md)
- [API reference](docs/API.md)
- [Deployment and production hardening](docs/DEPLOYMENT.md)
- [Development guide](docs/DEVELOPMENT.md)
- [Architecture decision records](docs/adr/)

## Deployment status

The checked-in program ID is a development placeholder and Anchor is configured for Localnet. No Devnet or Mainnet deployment is implied. A real deployment requires a generated program keypair/ID, a reviewed IDL, funded deployment authority, verified program build, secure secret handling, and explicit operator approval. See [deployment requirements](docs/DEPLOYMENT.md).
