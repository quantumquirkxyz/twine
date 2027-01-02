#!/usr/bin/env bash
set -euo pipefail

container_name="${TWINE_CI_POSTGRES_NAME:-twine-local-ci-postgres}"
database_url="${DATABASE_URL:-postgres://twine:twine@127.0.0.1:55432/twine}"
container_port="${TWINE_CI_POSTGRES_PORT:-55432}"

cleanup() {
  kiri rm -f "$container_name" >/dev/null 2>&1 || true
}
trap cleanup EXIT

if ! kiri ps --format '{{.Names}}' | grep -Fxq "$container_name"; then
  kiri run -d --name "$container_name" \
    -e POSTGRES_USER=twine \
    -e POSTGRES_PASSWORD=twine \
    -e POSTGRES_DB=twine \
    -p "${container_port}:5432" \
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
cargo fmt --all -- --check
cargo test --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- \
  -D clippy::correctness -D clippy::suspicious -A clippy::pedantic
