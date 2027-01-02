<style>
  @keyframes twine-logo-float {
    0%, 100% { transform: translateY(0) rotate(0deg); }
    50% { transform: translateY(-6px) rotate(3deg); }
  }

  .twine-brand {
    align-items: center;
    display: flex;
    gap: 14px;
    justify-content: center;
  }

  .twine-brand img {
    animation: twine-logo-float 3s ease-in-out infinite;
    height: 96px;
    width: 96px;
  }

  .twine-brand strong {
    font-size: 2rem;
  }
</style>

<div class="twine-brand">
  <img src="assets/Logo%20-%20twine.png" alt="twine logo">
  <strong>twine</strong>
</div>

<p align="center">
  Auditable infrastructure for researching, testing, and deploying trading systems.
</p>

Twine's Rust core includes a versioned deterministic experiment-input contract
for reproducible backtest and paper research identities. It records provenance,
clock, seed, integer costs, assumptions, and a digest without granting
live-funds authority.

The `twine-core::backtest::BacktestRunner` executes only validated
`ExecutionMode::Backtest` inputs. It binds a bounded, ordered data snapshot,
exposes only the current-bar prefix to a strategy, and returns versioned fills
with reproducibility metadata, leakage/order checks, and a deterministic digest.
`BacktestResult::equivalent_to` is the strict replay-equivalence rule: both
outputs must validate and match every versioned field, including the canonical
output digest. It never submits venue commands or grants live-funds authority.

Twine is an open-source, Rust-first runtime and control plane for building,
testing, and deploying auditable AI-assisted trading systems.

Adapter integrations negotiate version and capability contracts before
execution, retain bounded failure-audit metadata, and keep live-funds authority
out of the external client boundary.

The current Solana inventory application is Twine's first domain vertical and
reference implementation for authoritative state, event indexing, policy
enforcement, and auditability. Solana is the first adapter and reference
environment, not the conceptual limit of the platform.

> **Project status:** the repository currently contains the first Solana domain vertical with an Anchor program, Rust domain/chain crates, signing CLI, wallet-connected web client, authenticated HTTP API, and PostgreSQL event indexer. The first product milestone is an auditable Solana paper-trading vertical slice with no live-funds authority; the platform foundation milestone comes first. A successful CI build is not equivalent to a production deployment.

## Platform promise

Twine helps developers and researchers **research, test, and deploy auditable
trading systems**. Agents are untrusted components: they propose structured
actions, while policy, risk, capability, and authorization boundaries decide
whether those actions can execute.

Foundation audit exports retain the proposal, decision, and ordered event chain.
Consumers must verify each export against a trusted digest or integrity anchor;
the digest embedded in an export detects accidental corruption but is not itself
an authenticated tamper boundary.

The first platform milestone is [Foundation — Auditable Event and Policy
Runtime](docs/ROADMAP.md). The first product milestone is the later
[Simulation — Solana Paper-Trading Vertical Slice](docs/ROADMAP.md), followed by
operations, venue and agent connectivity, and controlled live-trading
readiness.

The Rust core also exposes a deny-by-default readiness evidence gate. It
requires linked rehearsal evidence, named owner and security-reviewer
approvals, bounded expiry, residual-risk ownership, and digest integrity; it
does not enable live-funds execution.

## Workspace

| Path | Responsibility |
| --- | --- |
| crates/twine-core | Chain-agnostic SKU, product, store, inventory, and report domain |
| crates/twine-chain | Solana RPC adapter, PDA derivation, and Anchor account decoding |
| crates/twine-ethereum | Read-only Ethereum Sepolia JSON-RPC and market-data reference adapter |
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

The foundation control-plane seam is defined by
[`twine-core::contracts`](docs/API.md#foundation-commandevent-contracts).
`DecisionPipeline` is the highest-level entry point for evaluating a typed
proposal, and `PipelineEvaluation::audit_event` derives the corresponding
accepted or rejected root event.
Versioned proposals, decisions, commands, and events carry correlation,
account/venue scope, immutable command and input-snapshot digests, nonce, and
expiry. Capability, policy, risk, authorization, revocation, and integrity
checks fail closed before execution. The initial contract supports paper and
backtest only; it grants no live-funds authority.

The [`twine_core::SolanaPaperAdapter`](docs/API.md#solana-paper-execution-adapter)
is the keyless paper execution seam for the `solana-paper` venue: it revalidates
an already evaluated paper proposal, simulates a bounded fill against a supplied
quote, and emits an audit export bound to a store-trusted digest. It has no
wallet, RPC client, credential, or live-adapter selection path.

Paper scenario deployment must use the isolated profile and verification gate
described in [`docs/how-to/paper-isolation.md`](docs/how-to/paper-isolation.md).
The profile has no network namespace, published ports, host mappings, or live
credentials; it is not live-trading authorization.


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

The `examples/python_client` directory contains a dependency-free external
client for the versioned adapter HTTP/JSON contract.

- [Repository context](CONTEXT.md)
- [Engineering audit and modernization plan](docs/AUDIT.md)
- [Contributor guide](CONTRIBUTING.md)
- [Security policy](SECURITY.md)
- [Architecture and data flows](docs/ARCHITECTURE.md)
- [Implementation roadmap and acceptance gates](docs/ROADMAP.md)
- [Paper scenario isolation](docs/how-to/paper-isolation.md)
- [API reference](docs/API.md)
- [Deployment and production hardening](docs/DEPLOYMENT.md)
- [Development guide](docs/DEVELOPMENT.md)
- [Architecture decision records](docs/adr/)

## Deployment status

The checked-in program ID is a development placeholder and Anchor is configured for Localnet. No Devnet or Mainnet deployment is implied. A real deployment requires a generated program keypair/ID, a reviewed IDL, funded deployment authority, verified program build, secure secret handling, and explicit operator approval. See [deployment requirements](docs/DEPLOYMENT.md).
