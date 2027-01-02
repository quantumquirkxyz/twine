#!/usr/bin/env bash
set -euo pipefail

adapter="crates/twine-core/src/paper.rs"

if sed -E 's#//.*##' "$adapter" | grep -Eiq '(rpc|wallet|keypair|credential|network|std::net|tokio::net|reqwest|solana_client)'; then
  printf '%s\n' "paper adapter contains a live boundary" >&2
  exit 1
fi

printf '%s\n' "paper runtime isolation profile: pass (host-process boundary)"
