#!/usr/bin/env bash
set -euo pipefail

profile="deploy/paper/docker-compose.yml"
adapter="crates/twine-core/src/paper.rs"

grep -Fxq '    network_mode: "none"' "$profile"
grep -Fxq '    ports: []' "$profile"
grep -Fxq '    extra_hosts: []' "$profile"
grep -Fq 'image: ${TWINE_PAPER_IMAGE:?' "$profile"
grep -Fq 'TWINE_TRUSTED_AUDIT_DIGEST: ${TWINE_TRUSTED_AUDIT_DIGEST:?' "$profile"
if [[ -n "${TWINE_PAPER_IMAGE:-}" && "$TWINE_PAPER_IMAGE" != *@sha256:* ]]; then
  printf '%s\n' "TWINE_PAPER_IMAGE must be pinned by digest" >&2
  exit 1
fi
if grep -Eq 'TWINE_RPC_URL|wallet|keypair|solana_client|reqwest' "$profile"; then
  printf '%s\n' "paper deployment profile contains a live boundary" >&2
  exit 1
fi
if sed -E 's#//.*##' "$adapter" | grep -Eiq '(rpc|wallet|keypair|credential|network|std::net|tokio::net|reqwest|solana_client)'; then
  printf '%s\n' "paper adapter contains a live boundary" >&2
  exit 1
fi

runtime="${CONTAINER_RUNTIME:-docker}"
if ! command -v "$runtime" >/dev/null 2>&1 || ! "$runtime" info >/dev/null 2>&1; then
  printf '%s\n' "paper runtime egress smoke test: unavailable" >&2
  exit 1
fi
 : "${TWINE_PAPER_IMAGE:?TWINE_PAPER_IMAGE must name the reviewed paper runner image}"
 : "${TWINE_TRUSTED_AUDIT_DIGEST:?TWINE_TRUSTED_AUDIT_DIGEST must identify trusted audit data}"
 [[ "$TWINE_PAPER_IMAGE" == *@sha256:* ]] || {
  printf '%s\n' "TWINE_PAPER_IMAGE must be pinned by digest" >&2
  exit 1
}
export TWINE_PAPER_IMAGE TWINE_TRUSTED_AUDIT_DIGEST
export COMPOSE_PROJECT_NAME=paper-isolation
"$runtime" compose -f "$profile" config >/dev/null
if ! "$runtime" compose -f "$profile" run --rm --no-deps --entrypoint sh paper-runner -c \
    'probe="wget"; command -v "$probe" >/dev/null || probe="busybox wget"; command -v busybox >/dev/null || exit 125; ! $probe -q -T 2 -O /dev/null http://example.com'; then
  printf '%s\n' "paper runner egress smoke test failed" >&2
  exit 1
fi
printf '%s\n' "paper runtime isolation smoke test: pass"

printf '%s\n' "paper deployment isolation profile: pass"
