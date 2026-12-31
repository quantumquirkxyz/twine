# ADR 0008: Hard Paper and Live Execution Isolation

- Status: Accepted
- Date: 2026-12-29

## Context

Paper trading must be safe even when an agent, configuration, or adapter is
incorrect. A negative unit test alone cannot prevent live network access.

## Decision

Paper mode uses an explicit paper execution capability, deny-by-default live
capabilities, adapter allowlists, and deployment/network isolation. Paper mode
cannot select or reach a live adapter. Live authority requires a separate
approved deployment configuration and readiness decision.

## Consequences

Tests must prove command-level rejection and deployment-level isolation. No
paper-trading ticket can enable live funds.

The deployment isolation evidence includes the checked-in paper profile,
`scripts/verify-paper-isolation.sh`, and its runtime egress smoke test. The
profile is required to use `network_mode: "none"`, publish no ports, add no
host mappings, and receive no live credentials.
