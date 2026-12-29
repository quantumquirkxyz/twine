# ADR 0003: API authentication and authorization

- Status: Accepted
- Date: 2026-12-28

## Context

Wallet authentication establishes an off-chain session, but store roles are mutable on-chain. A long-lived JWT must not become a stale authorization grant.

## Decision

- Wallet-based authentication issues a JWT with a 15-minute TTL.
- Store roles and permissions are revalidated against on-chain state for every authenticated request.
- Mutating and authentication routes are rate-limited to 60 requests per minute.
- GET routes are rate-limited to 300 requests per minute.

## Consequences

JWT claims identify the authenticated wallet and session context; they are not the source of truth for store authorization. API handlers must fail closed when role verification cannot be completed.
