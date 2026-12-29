# Twine Web

Vite/React wallet-connected client for the Twine Solana inventory program.

## Environment

- `VITE_SOLANA_RPC_URL` — Solana JSON-RPC endpoint (default Localnet).
- `VITE_TWINE_PROGRAM_ID` — deployed program ID (defaults to the repository's Localnet placeholder).
- `VITE_TWINE_API_URL` — Twine API origin (default `http://127.0.0.1:3000`).

## Run

```sh
npm install
npm run dev
npm run build
```

The client supports Phantom wallet connection, signed-message API authentication, Store PDA initialization, product registration/update/deletion, manager add/remove, reason-coded stock adjustments, inventory reports, and movement history. Transactions are constructed client-side and signed by the connected wallet; the API never receives private keys. JWTs remain in React memory and are not persisted to browser storage.

The client currently implements a direct browser instruction encoder for the checked-in Anchor instruction contract. Keep its discriminators, account order, Borsh argument encoding, and movement-reason enum mapping synchronized with the Anchor program and ADR 0006. Use a program ID deployed to the selected cluster before submitting transactions.
