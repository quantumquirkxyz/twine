# Twine Context

## Purpose

Twine is an open-source, Rust-first runtime and control plane for building,
testing, and deploying auditable AI-assisted trading systems.

The current Solana inventory application is Twine's first domain vertical and
reference implementation for authoritative state, event indexing, policy
enforcement, and auditability.

## Product direction

Twine serves developers, quant researchers, and operators. Its first domain is
crypto and on-chain systems, with Solana as the first adapter and reference
environment rather than a conceptual limit.

The first product milestone is an auditable Solana paper-trading vertical slice.
It follows the platform foundation milestone, which establishes the contracts,
policy boundaries, and audit model:

- typed agent proposals;
- policy and risk validation;
- simulated execution;
- reproducible event history; and
- no live-funds authority.

Twine is a platform for building and validating trading systems, not a
profitability guarantee, a trading signal, or an autonomous fund manager.

## Core vocabulary

- **Agent** — an untrusted component that observes context, produces structured
  proposals, and requests actions.
- **Strategy** — deterministic or model-assisted logic that turns market context
  into a trading hypothesis or proposal.
- **Policy** — rules that determine whether a requested action is allowed.
- **Risk** — pre-execution checks that constrain exposure, size, loss, and other
  operational limits.
- **Authorization** — capability-based permission to perform an action for a
  specific agent, strategy, account, or venue.
- **Execution** — the adapter-controlled process that simulates or submits an
  approved command.
- **Adapter** — an integration boundary for a venue, model, data source, or
  external language.
- **Audit trail** — reproducible records connecting context, proposal, policy,
  risk, authorization, command, execution, and outcome.

## Architectural boundaries

Agents interact with Twine through typed events and structured commands.
Proposals, commands, decisions, outcomes, and rejections are versioned and
correlated for auditability.

Agents never receive direct authority over funds, keys, or execution. Actions
must pass through capability checks, policy, risk, and authorization. High-risk
or irreversible actions may require human approval. Kill switches and
revocation are mandatory safety boundaries.

Rust is the primary implementation ecosystem for the domain, event model,
runtime, simulation, risk, execution, and critical adapters. Python, TypeScript,
and other languages may integrate through explicit APIs, SDKs, bindings, or
external processes without becoming the source of truth for core invariants.

Backtest, paper, and live modes are separate operational modes. The first
milestone has no live-funds authority.

## Source of truth

- Authoritative state belongs to the system that owns the relevant contract.
- Events are the durable explanation of state transitions.
- Projections and indexes are rebuildable and must not silently override
  authoritative state.
- Versioned contracts and ADRs take precedence over explanatory summaries.
- `docs/API.md` owns public contracts.
- `docs/ARCHITECTURE.md` owns detailed system and data-flow explanations.
- `docs/DEVELOPMENT.md` and `docs/DEPLOYMENT.md` own procedures.
- `docs/adr/` owns architectural decisions and their alternatives.

## Documentation map

- [Architecture](docs/ARCHITECTURE.md) — runtime boundaries, flows, adapters,
  and the current inventory vertical.
- [API reference](docs/API.md) — public command, event, and HTTP contracts.
- [Development guide](docs/DEVELOPMENT.md) — local setup, tests, and contributor
  workflow.
- [Deployment guide](docs/DEPLOYMENT.md) — environments, configuration, and
  operational safeguards.
- [Roadmap](docs/ROADMAP.md) — milestone outcomes and acceptance gates.
- [Architecture decision records](docs/adr/) — accepted decisions and rejected
  alternatives.

All durable documentation and decisions are written in English.
