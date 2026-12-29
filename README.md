# Twine

Twine is a Rust workspace for Web3 inventory management on Solana. The target architecture separates the domain model, chain integration, command-line interface, and HTTP API.

> **Implementation status:** workspace migration is in progress. The original banking exercise is preserved under `examples/banking_system/`. The inventory, Solana program, API, authentication, and deployment layers are being introduced incrementally; do not treat this branch as production-ready.

## Workspace

| Path | Responsibility |
| --- | --- |
| `crates/twine-core` | Chain-agnostic inventory domain and validation |
| `crates/twine-chain` | Solana RPC and program integration |
| `apps/twine-cli` | Command-line interface |
| `apps/twine-api` | HTTP API and authentication boundary |
| `programs/twine-program` | Anchor on-chain program (separate Anchor workspace) |
| `examples/banking_system` | Preserved original Rust banking exercise |

## Requirements

- Rust toolchain compatible with the workspace MSRV (1.82 or newer).
- Solana and Anchor toolchains for the on-chain program and validator workflows.

## Build

```sh
cargo check --workspace
cargo test --workspace
```

The Anchor program is managed separately from the root Cargo workspace and will have its own build/test instructions when its implementation is added.

## Project status

This repository is under active architectural migration. Features are documented as implemented only after code and corresponding tests are present. Chain-dependent tests require a configured Solana test validator and are not implied by a successful workspace build.
