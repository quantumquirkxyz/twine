# Devnet preparation — 2027-01-01

Trace ID: `swarm-20270101-devnet-prep-003`

The repository is prepared for an operator-approved Devnet smoke run, without
embedding credentials or performing deployment. Added:

- `.github/workflows/devnet-smoke.yml`
- `scripts/devnet-smoke.sh`
- Devnet placeholders in `.env.example`
- a Devnet release checklist in `docs/DEPLOYMENT.md`

Validation passed: `bash -n scripts/devnet-smoke.sh` and `git diff --check`.

Required operator inputs remain `DEVNET_RPC_URL`, `DEVNET_DEPLOYER_KEYPAIR_B64`,
and the non-secret `DEVNET_PROGRAM_ID`, configured in the protected `devnet`
environment. Mainnet remains denied.
