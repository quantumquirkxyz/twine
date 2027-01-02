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

## Local API and indexer processes

Install and verify Kiri 0.4.0 as described in
[`DEPLOYMENT.md`](DEPLOYMENT.md#local-api-with-kiri-and-host-processes) before
starting disposable services.

Set `JWT_SECRET` (at least 32 random bytes) and `POSTGRES_PASSWORD`, start a Solana local validator with the Twine program deployed, then run:

```sh
cargo run -p twine-indexer &
cargo run -p twine-api
```

Start PostgreSQL with Kiri, then run the indexer and API as host processes. The indexer and API apply the same versioned SQL migrations. Configure `TWINE_RPC_URL`, `TWINE_PROGRAM_ID`, `TWINE_CLUSTER`, and optionally `TWINE_INDEXER_START_SLOT` in the environment. The checked-in program address is only a Localnet placeholder; deploy the program locally before sending transactions.

The indexer currently reconciles the full filtered Product PDA set every 60 seconds and records event-versus-account stock mismatches. It is a single-active-instance service: cursor and event writes are transactional and replay-safe, but multi-instance leader election and provider-specific pagination for large account sets remain unimplemented.

## Shared API state

The API and indexer share the PostgreSQL migration set. Wallet challenges are stored with expiry and atomic consumption; rate-limit counters are stored in `api_rate_limits` and shared across API replicas. The current rate limiter uses the direct TCP peer IP and deliberately does not trust arbitrary forwarded headers. If deploying behind a reverse proxy, configure a trusted network edge and ensure the API is not directly reachable from untrusted clients.

## Local CI gate

Run the Rust gate with the same disposable PostgreSQL setup used by GitHub CI:

```bash
scripts/run-gate-ci.sh
```

The script starts and removes a disposable Kiri-managed PostgreSQL container
when `DATABASE_URL` is unset. To use an existing disposable database, export
`DATABASE_URL` before running it. Do not point it at a production database.

