# API contract

All request and response bodies use JSON unless a report is explicitly requested as CSV.

## Wallet authentication

1. Send `POST /v1/auth/challenge` with `{"wallet":"<base58-pubkey>"}`.
2. Sign the exact returned `message` bytes with the wallet.
3. Send `POST /v1/auth/verify` with wallet and base58 signature.
4. Use the returned `access_token` as `Authorization: Bearer <token>`.

Challenges are single-use and expire after five minutes. JWTs expire after 15 minutes. The current challenge store is in-memory and process-local.

## Store authorization

The caller's wallet is extracted from the JWT. The API reads the current Store account from the configured Solana RPC, verifies its Anchor discriminator and owner-derived PDA, and checks owner/manager membership on every Store-scoped request.

## Products and reports

- `GET /v1/stores/{store}/products` returns products sorted by SKU in a page envelope with `total`, `limit`, `offset`, and `items`.
- `GET /v1/stores/{store}/products?limit=50&offset=100` retrieves a page. The default limit is 100; valid limits are 1 through 500.
- `GET /v1/stores/{store}/report` returns `product_count`, `total_units`, `total_valuation_minor`, and a page of per-product line values.
- Add `?format=csv` to export the report page as CSV. CSV begins with a metadata comment containing the full-report totals and page window, followed by the product rows.

Report totals are computed over the complete Store inventory before pagination. Product rows are deterministically ordered by SKU. All prices and valuations use integer minor currency units; currency and exponent are deployment-level business configuration.
