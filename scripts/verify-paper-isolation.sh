#!/usr/bin/env bash
set -euo pipefail

profile="deploy/paper/docker-compose.yml"
adapter="crates/twine-core/src/paper.rs"

grep -Fxq '    network_mode: "none"' "$profile"
grep -Fxq '    ports: []' "$profile"
grep -Fxq '    extra_hosts: []' "$profile"
grep -Fq 'image: ${TWINE_PAPER_IMAGE:?' "$profile"
grep -Fq 'TWINE_TRUSTED_AUDIT_DIGEST: ${TWINE_TRUSTED_AUDIT_DIGEST:?' "$profile"
if grep -Eq 'TWINE_RPC_URL|wallet|keypair|solana_client|reqwest' "$profile"; then
  printf '%s\n' "paper deployment profile contains a live boundary" >&2
  exit 1
fi
if sed -E 's#//.*##' "$adapter" | grep -Eiq '(rpc|wallet|keypair|credential|network|std::net|tokio::net|reqwest|solana_client)'; then
  printf '%s\n' "paper adapter contains a live boundary" >&2
  exit 1
fi

printf '%s\n' "paper deployment isolation profile: pass"
