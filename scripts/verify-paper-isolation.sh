#!/usr/bin/env bash
set -euo pipefail

adapter="crates/twine-core/src/paper.rs"
: "${TWINE_PAPER_IMAGE:?TWINE_PAPER_IMAGE must name the reviewed paper runner image}"
: "${TWINE_TRUSTED_AUDIT_DIGEST:?TWINE_TRUSTED_AUDIT_DIGEST must identify trusted audit data}"
[[ "$TWINE_PAPER_IMAGE" == *@sha256:* ]] || {
  printf '%s\n' "TWINE_PAPER_IMAGE must be pinned by digest" >&2
  exit 1
}

command -v kiri >/dev/null 2>&1 || {
  printf '%s\n' "kiri runtime is required" >&2
  exit 1
}

if sed -E 's#//.*##' "$adapter" | grep -Eiq '(rpc|wallet|keypair|credential|network|std::net|tokio::net|reqwest|solana_client)'; then
  printf '%s\n' "paper adapter contains a live boundary" >&2
  exit 1
fi

name="twine-paper-isolation-$$"
cleanup() { kiri rm -f "$name" >/dev/null 2>&1 || true; }
trap cleanup EXIT

kiri run -d --name "$name" --network none --read-only \
  --cap-drop ALL --security-opt no-new-privileges \
  -e TWINE_EXECUTION_MODE=paper \
  -e "TWINE_TRUSTED_AUDIT_DIGEST=$TWINE_TRUSTED_AUDIT_DIGEST" \
  "$TWINE_PAPER_IMAGE" sleep 30 >/dev/null

inspect_json="$(kiri inspect "$name")"
INSPECT_JSON="$inspect_json" python3 - <<'PY'
import json
import os

config = json.loads(os.environ["INSPECT_JSON"])[0]
host = config["HostConfig"]
assert host["NetworkMode"] == "none"
assert host["ReadonlyRootfs"] is True
assert host["CapDrop"] == ["ALL"]
assert "no-new-privileges" in host["SecurityOpt"]
assert host["Binds"] in (None, [])
assert config["Mounts"] in (None, [])
assert host["PortBindings"] in (None, {})
for value in config["Config"]["Env"]:
    assert not any(token in value.upper() for token in ("RPC_URL", "WALLET", "KEYPAIR", "PRIVATE_KEY"))
PY

kiri exec "$name" sh -c \
  'if command -v wget >/dev/null; then probe="wget -q -T 2 -O /dev/null"; elif command -v busybox >/dev/null; then probe="busybox wget -q -T 2 -O /dev/null"; else echo "network probe unavailable" >&2; exit 1; fi; ! sh -c "$probe http://example.com"'

printf '%s\n' "paper runtime isolation profile: pass (Kiri network boundary)"
