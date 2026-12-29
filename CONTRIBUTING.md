# Contributing to Twine

Thank you for considering a contribution. Twine is a Rust-first, event-driven inventory project with a Solana/Anchor authority layer, API, indexer, and wallet-connected client.

## Before opening a pull request

1. Open or locate an issue describing the bug or proposed change.
2. Check the architecture and domain invariants in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/adr](docs/adr/), and [docs/AUDIT.md](docs/AUDIT.md).
3. Keep changes scoped. Avoid introducing infrastructure dependencies into `twine-core` unless the domain requires them.
4. Never commit wallet keypairs, seed phrases, RPC credentials, JWT secrets, or real customer data.
5. For on-chain changes, explain account-layout, PDA, instruction, event, and IDL compatibility.

## Local verification

From the repository root:

```sh
cargo fmt --all -- --check
cargo test --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D clippy::correctness -D clippy::suspicious -A clippy::pedantic
```

For the Anchor workspace:

```sh
cd programs
corepack enable
yarn install --frozen-lockfile
yarn tsc --noEmit
cargo test --workspace --locked
anchor build
anchor test
```

For the web client:

```sh
cd apps/twine-web
npm ci
npm run build
```

PostgreSQL integration tests require a disposable database supplied through `DATABASE_URL`. Never point tests at a production database.

## Engineering expectations

- Preserve the rule that Solana is authoritative for current inventory and authorization.
- Use checked arithmetic and avoid floating-point currency or inventory quantities.
- Keep event schemas versioned; do not silently reorder Borsh enum variants or fields.
- Make indexer ingestion idempotent and cursor advancement atomic with durable event persistence.
- Bound external input, RPC response processing, and memory usage.
- Add regression tests for every correctness or security fix.
- Update the README, API/architecture docs, ADRs, and changelog when behavior or contracts change.
- Do not mark a stage complete without test or operator evidence.

## Pull request checklist

- [ ] The change has a clear problem statement and scope.
- [ ] Tests cover normal, boundary, and failure cases.
- [ ] Formatting, tests, and relevant Clippy checks pass.
- [ ] API/event/IDL compatibility is documented.
- [ ] No secrets or generated build artifacts are committed.
- [ ] Documentation and examples match the implementation.
- [ ] Operational impact and rollback considerations are described when relevant.

All contributions are subject to the repository's MIT license.
