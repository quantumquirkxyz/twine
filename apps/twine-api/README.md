# twine-api

Axum HTTP service for wallet authentication, live role authorization, product listing, and inventory reporting.

## Configuration

- `TWINE_API_ADDR`: bind address (default `127.0.0.1:3000`).
- `TWINE_RPC_URL`: Solana RPC URL (default local validator).
- `TWINE_PROGRAM_ID`: deployed program ID (default local development placeholder).
- `JWT_SECRET`: required high-entropy secret of at least 32 bytes.

## Routes

- `GET /health`: liveness response.
- `POST /v1/auth/challenge`: issue a single-use, five-minute wallet challenge.
- `POST /v1/auth/verify`: verify the wallet signature and issue a 15-minute JWT.
- `GET /v1/stores/{store}/authorization`: re-read the Store account and determine the caller's current owner/manager role.
- `GET /v1/stores/{store}/products`: list Store products in deterministic SKU order, with `limit` and `offset` pagination.
- `GET /v1/stores/{store}/report`: return inventory totals and a page of per-product valuation as JSON.
- `GET /v1/stores/{store}/report?format=csv`: export the same report page as CSV.

Pagination defaults to 100 records and accepts limits from 1 through 500. Report totals are calculated across the full inventory before product rows are paginated.

All Store-scoped routes require a bearer JWT and revalidate roles against on-chain account state for every request. JWT claims establish identity only; they are not role grants.

Authentication and non-GET requests are limited to 60 requests/minute; GET requests are limited to 300 requests/minute per peer address. Challenge and rate-limit state are process-local. A horizontally scaled deployment requires shared storage and coordinated rate limiting.

The API provides read/report endpoints. Wallet-signed transaction submission remains a client responsibility through the CLI or a future unsigned-transaction API.
