# twine-api

Axum HTTP service for wallet authentication and live store-role verification.

## Configuration

- `TWINE_API_ADDR`: bind address (default `127.0.0.1:3000`).
- `TWINE_RPC_URL`: Solana RPC URL (default local validator).
- `TWINE_PROGRAM_ID`: deployed program ID (default local development placeholder).
- `JWT_SECRET`: required high-entropy signing secret; load it from a secret manager.

## Routes

- `GET /health`: liveness response.
- `POST /v1/auth/challenge`: issue a single-use, five-minute wallet challenge.
- `POST /v1/auth/verify`: verify the wallet signature and issue a 15-minute JWT.
- `GET /v1/stores/{store}/authorization`: validate JWT identity and re-read the Store account from Solana on every request to determine the current owner/manager role.

Authentication and non-GET requests are limited to 60 requests/minute; GET requests are limited to 300 requests/minute, per connected peer address. Challenge and rate-limit state are currently process-local. A horizontally scaled deployment requires shared storage and coordinated rate limiting.

The API currently exposes the authentication and authorization boundary. Inventory transaction endpoints remain pending Anchor client/IDL integration. The service is not production-ready until TLS termination, proxy trust, secret rotation, shared challenge storage, observability, and integration tests are configured.
