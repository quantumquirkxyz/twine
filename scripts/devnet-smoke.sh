#!/usr/bin/env bash
set -euo pipefail

: "${TWINE_RPC_URL:?TWINE_RPC_URL is required}"
: "${TWINE_PROGRAM_ID:?TWINE_PROGRAM_ID is required}"
: "${TWINE_EXPECTED_COMMIT:?TWINE_EXPECTED_COMMIT is required}"

case "${TWINE_RPC_URL}" in
  https://api.devnet.solana.com|https://*.devnet.rpcpool.com|https://*.helius.devnet.rpcpool.com) ;;
  *) echo "Refusing non-Devnet RPC URL: ${TWINE_RPC_URL}" >&2; exit 2 ;;
esac

test "${TWINE_CLUSTER:-devnet}" = devnet || {
  echo "TWINE_CLUSTER must be devnet" >&2
  exit 2
}

actual_commit="$(git rev-parse HEAD)"
test "${actual_commit}" = "${TWINE_EXPECTED_COMMIT}" || {
  echo "Commit mismatch: expected ${TWINE_EXPECTED_COMMIT}, got ${actual_commit}" >&2
  exit 1
}

solana config set --url "${TWINE_RPC_URL}" >/dev/null
solana program show "${TWINE_PROGRAM_ID}" --url "${TWINE_RPC_URL}"
solana slot --url "${TWINE_RPC_URL}"

test -f programs/target/idl/twine_program.json || {
  echo "Generated IDL missing: run anchor build first" >&2
  exit 1
}

echo "Devnet smoke preflight passed"
echo "commit=${actual_commit}"
echo "program_id=${TWINE_PROGRAM_ID}"
echo "idl_sha256=$(sha256sum programs/target/idl/twine_program.json | awk '{print $1}')"
