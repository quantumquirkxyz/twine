#!/usr/bin/env bash
set -euo pipefail

container_name="${TWINE_CI_POSTGRES_NAME:-twine-local-ci-postgres}"
container_port="${TWINE_CI_POSTGRES_PORT:-55432}"
database_url="postgres://twine:twine@127.0.0.1:${container_port}/twine"
created_container=0

if [[ -n "${DATABASE_URL:-}" && "$DATABASE_URL" != "$database_url" ]]; then
  echo "DATABASE_URL must be unset or point to this disposable database: $database_url" >&2
  exit 2
fi

cleanup() {
  if [[ "$created_container" -eq 1 ]]; then
    kiri rm -f "$container_name" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

if ! kiri ps --format '{{.Names}}' | grep -Fxq "$container_name"; then
  created_container=1
  kiri run -d --name "$container_name" \
    -e POSTGRES_USER=twine \
    -e POSTGRES_PASSWORD=twine \
    -e POSTGRES_DB=twine \
    -p "127.0.0.1:${container_port}:5432" \
    postgres:16-alpine >/dev/null
fi

for attempt in $(seq 1 30); do
  if kiri exec "$container_name" pg_isready -U twine -d twine >/dev/null 2>&1; then
    break
  fi
  test "$attempt" -lt 30 || {
    echo "PostgreSQL did not become ready" >&2
    exit 1
  }
  sleep 2
done

export DATABASE_URL="$database_url"
export TWINE_PAPER_IMAGE="${TWINE_PAPER_IMAGE:-alpine:3.21@sha256:bc21487101ae47172509130ee1092cc273a831968d64b617776d1f69c81e42ab}"
export TWINE_TRUSTED_AUDIT_DIGEST="${TWINE_TRUSTED_AUDIT_DIGEST:-local-ci-fixture-digest}"
cargo fmt --all -- --check
cargo test --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- \
  -D clippy::correctness -D clippy::suspicious -A clippy::pedantic
cargo test --manifest-path programs/Cargo.toml --workspace --locked
cargo test --manifest-path examples/banking_system/Cargo.toml
scripts/verify-paper-isolation.sh

if [[ -d apps/twine-web ]]; then
  npm ci --prefix apps/twine-web --no-audit --no-fund
  npm run build --prefix apps/twine-web
fi
