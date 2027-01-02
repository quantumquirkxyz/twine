# Deployment

## Local API with Kiri and host processes

Install Kiri 0.4.0 first using the official installer; verify the installer
against the SHA-256 published for the 0.4.0 release. On Ubuntu:

```sh
curl -fsSL https://runkiri.com/install.sh -o /tmp/kiri-install.sh
echo "2fbd8ab5ba85df8b29cae0871fd10ef46c04da79914e6069b91587340e27dacc  /tmp/kiri-install.sh" | sha256sum -c -
bash /tmp/kiri-install.sh
kiri --version
```

1. Copy `.env.example` to `.env`.
2. Set `JWT_SECRET` to a cryptographically random secret of at least 32 bytes and
   set a non-empty `POSTGRES_PASSWORD`.
3. Set `TWINE_RPC_URL` and `TWINE_PROGRAM_ID` for the target Solana cluster.
4. Start PostgreSQL with Kiri:

```bash
kiri run -d --name twine-db \
  -e POSTGRES_DB=twine \
  -e POSTGRES_USER=twine \
  -e POSTGRES_PASSWORD="$POSTGRES_PASSWORD" \
  -p 5432:5432 postgres:16-alpine
```

5. Run the API and indexer as host processes:

```bash
cargo run -p twine-indexer &
cargo run -p twine-api
```

The API listens on host port 3000. Kiri manages only the disposable PostgreSQL service.

## Deployment topology

```mermaid
flowchart TB
  subgraph Edge
    Browser[Wallet browser]
    Ingress[TLS ingress / trusted proxy]
  end
  subgraph Application
    API[Twine API replicas]
    Indexer[Single leased indexer per cluster/program]
  end
  subgraph Data
    DB[(Managed PostgreSQL)]
  end
  subgraph Solana
    RPC[Dedicated Solana RPC]
    Program[Twine Anchor program]
  end
  Browser -->|HTTPS + wallet signatures| Ingress
  Ingress --> API
  API -->|current state and authorization| RPC
  API -->|history, challenges, rate limits| DB
  Indexer -->|confirmed transaction polling and reconciliation| RPC
  Indexer -->|events, cursors, health, advisory lease| DB
  RPC --> Program
```

The API is horizontally scalable with shared PostgreSQL-backed auth/rate-limit state. The indexer is deliberately singleton per cluster/program, enforced by a session advisory lease. PostgreSQL remains a rebuildable read model; the Anchor program and Solana accounts remain authoritative.

### Cursor inspection and recovery

Cursor recovery is an explicit operator action. Stop the indexer before changing a
cursor and record the action in the deployment log. Never delete the cursor row or
silently reset it to zero.

Inspect the current cursor with:

```sql
SELECT cluster, program_id, last_processed_slot, last_signature, updated_at
FROM indexer_cursors
ORDER BY cluster, program_id;
```

If the stored signature is no longer discoverable, preserve the query result and
indexer error as incident evidence. Select a trusted replay boundary from Solana
history, then update `last_processed_slot` and `last_signature` together in one
transaction. Restart the indexer and verify event identity conflicts, cursor
advancement, and reconciliation health.

Do not advance the cursor to a newer signature merely to bypass a missing older
signature; that can permanently skip history.

## Production requirements

- Terminate TLS at a trusted reverse proxy or load balancer.
- Configure trusted proxy addresses before using forwarded client-IP headers. The current API rate limiter uses the socket peer address.
- Store JWT secrets in a managed secret store and define rotation/revocation procedures.
- Keep challenge consumption and rate-limit counters in PostgreSQL so API replicas share replay protection and quotas.
- Monitor RPC latency, request failures, rate-limit responses, and API availability.
- Use a dedicated Solana RPC provider with appropriate availability and rate limits.
- Deploy a program ID and IDL generated from the exact reviewed program source.
- Apply least-privilege network policies and run containers as non-root (the supplied image does).
- Back up operational configuration and document incident response.

The local Kiri and host-process setup is a starting point, not a complete
production security baseline. Kiri-managed services must run with least
privilege and explicit network policy.


## Devnet deployment procedure and release gates

This is an operator runbook, not evidence that a deployment has occurred. The
checked-in program ID is a Localnet placeholder. The manual
`.github/workflows/devnet-smoke.yml` workflow is prepared for Devnet, but remains
disabled until the `devnet` environment has an approved `DEVNET_RPC_URL` secret
and `DEVNET_DEPLOYER_KEYPAIR_B64` secret plus a `DEVNET_PROGRAM_ID` variable.

Before deploying, require passing workspace tests, Clippy, web build, PostgreSQL integration tests, Anchor host tests, and Anchor local-validator tests on the exact release commit. Run a full Localnet scenario covering Store initialization, manager lifecycle, product create/update/delete, reason-coded stock movements, authorization failures, indexed history, and Product PDA reconciliation. Verify the generated IDL and program ID match the binary.

Run from the `programs/` directory using a dedicated deployer keypair stored outside the repository and outside container images:

```sh
solana config set --url https://api.devnet.solana.com
solana config set --keypair ~/.config/solana/twine-devnet-deployer.json
solana balance
mkdir -p target/deploy
solana-keygen new --no-bip39-passphrase -o target/deploy/twine_program-keypair.json
anchor keys sync
anchor build
anchor test
```

Review `declare_id!`, `Anchor.toml`, generated IDL, and program keypair before deployment. Deploy only after an operator explicitly approves the exact commit and program ID:

```sh
anchor deploy --provider.cluster devnet --provider.wallet ~/.config/solana/twine-devnet-deployer.json
solana program show <PROGRAM_ID>
```

Capture source commit, program ID, deployment slot, binary hash, IDL hash, and migration version in the release record. Do not commit keypairs or secrets. IDL publication or upgrade-authority changes are separate reviewed operations.

The workflow is intentionally limited to Devnet and requires the exact reviewed
commit as a manual input. It performs `anchor build`, deploys with the protected
environment wallet, runs `scripts/devnet-smoke.sh`, and stores the generated IDL
and binary as evidence. It does not perform rollback automatically: rollback
must be an explicitly reviewed redeploy of the previously approved binary and
must record the resulting slot and program hash.

### Runtime configuration

Configure secrets through the deployment environment or a secret manager, never by committing `.env`:

- `TWINE_RPC_URL`: trusted Devnet RPC URL.
- `TWINE_PROGRAM_ID`: verified deployed program ID.
- `TWINE_CLUSTER=devnet`.
- `TWINE_INDEXER_START_SLOT`: program deployment slot for bounded initial backfill.
- `TWINE_INDEXER_MAX_SIGNATURES_PER_CYCLE`: maximum number of oldest, contiguous
  signatures committed by one polling cycle (default `1000`, maximum `10000`).
  Discovery still validates the complete range before truncating processing, so
  this limit must never be applied to the newest signatures during discovery.
- `TWINE_INDEXER_MAX_RECONCILIATION_ACCOUNTS`: maximum Product accounts accepted
  from one reconciliation snapshot (default `10000`, maximum `100000`). A larger
  snapshot fails closed and leaves the existing projection unchanged.
- `DATABASE_URL` and `POSTGRES_PASSWORD`: private PostgreSQL credentials.
- `JWT_SECRET`: random secret of at least 32 bytes.
- `TWINE_WEB_ORIGIN`: exact HTTPS browser origin.
- `VITE_SOLANA_RPC_URL`, `VITE_TWINE_PROGRAM_ID`, and `VITE_TWINE_API_URL`: browser build-time values.

The indexer enforces one active poller per (cluster, program ID) with a PostgreSQL session advisory lease and exits if its lease connection is lost. Reconciliation currently uses a full filtered `getProgramAccounts` response. Validate that the RPC provider supports this response size before onboarding large stores. The API rate limiter uses the direct TCP peer IP; expose it only behind a trusted ingress configured to prevent direct untrusted access.

### Devnet release checklist

- [ ] Exact reviewed commit recorded; generated binary and IDL come from that commit.
- [ ] `declare_id!`, `Anchor.toml`, IDL, and `solana program show` report the same program ID.
- [ ] `TWINE_CLUSTER=devnet`, RPC, program ID, and indexer start slot are verified.
- [ ] No keypair, `.env`, token, or secret is present in the repository, image, artifact, or logs.
- [ ] Database migrations and schema version are validated before API/indexer startup.
- [ ] Operator, approver, timestamp, slot, binary hash, IDL hash, and migration version are recorded.
- [ ] Devnet smoke covers program access, authorization failure, indexed history, and reconciliation.
- [ ] Exactly one indexer owns the cluster/program lease.
- [ ] Rollback owner and approver are named; ambiguous remote state is reconciled before retry.
- [ ] The workflow used is the protected Devnet workflow, never Localnet CI or a generic release workflow.

### Mainnet gate

Mainnet deployment remains out of scope until separate release approval, independent security review, upgrade-authority policy, operational on-call plan, backup/restore drill, load test, and Devnet soak period are complete. Never share private keys in chat or add them to the repository.
