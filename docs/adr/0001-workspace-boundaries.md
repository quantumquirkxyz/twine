# ADR 0001: Rust workspace boundaries

- Status: Accepted
- Date: 2026-12-28

## Context

Twine combines a chain-independent inventory domain with a Solana program and off-chain interfaces. Mixing Solana SDK types into the domain model would make business rules harder to test and reuse. The repository also contained a small banking exercise that must remain available.

## Decision

Use a Cargo workspace with distinct packages:

- `twine-core`: domain types and validation; no Solana dependency.
- `twine-chain`: Solana RPC/program integration and chain-specific errors.
- `twine-cli`: command-line interface.
- `twine-api`: HTTP application and authentication boundary.
- `programs/twine-program`: Anchor program, maintained as a separate Anchor workspace and excluded from the root Cargo workspace.
- `examples/banking_system`: preserved, independent Rust example.

Blocking RPC operations must be bridged from async request paths with `spawn_blocking`.

## Consequences

Domain tests can run without a validator. Chain and program integration tests remain separate. The root workspace does not own Anchor's generated workspace configuration.
