# API contract

All request and response bodies use JSON unless a report is explicitly requested as CSV.

## Wallet authentication

1. Send `POST /v1/auth/challenge` with `{"wallet":"<base58-pubkey>"}`.
2. Sign the exact returned `message` bytes with the wallet.
3. Send `POST /v1/auth/verify` with wallet and base58 signature.
4. Use the returned `access_token` as `Authorization: Bearer <token>`.

Challenges are single-use and expire after five minutes. JWTs expire after 15 minutes. The current challenge store is in-memory and process-local.

## Store authorization

The caller's wallet is extracted from the JWT. The API reads the current Store account from the configured Solana RPC and verifies owner/manager membership on every Store-scoped request.

## Products and reports

- `GET /v1/stores/{store}/products` returns the products for a Store, sorted by SKU.
- `GET /v1/stores/{store}/report` returns `product_count`, `total_units`, `total_valuation_minor`, and per-product line values.
- Add `?format=csv` to export the same report as CSV.

All prices and valuations use integer minor currency units. The currency and exponent are deployment-level business configuration and are not inferred by the API.
