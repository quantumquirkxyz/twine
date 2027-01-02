#!/usr/bin/env bash
set -euo pipefail

# Run the Rust gate locally with the same disposable PostgreSQL contract as CI.
# An explicitly supplied DATABASE_URL is never replaced.

container_name="twine-gate-postgres-${USER:-user}-$$"
started_container=0

cleanup() {
  if [[ "$started_container" -eq 1 ]]; then
    kiri rm -f "$container_name" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

if [[ -z "${DATABASE_URL:-}" ]]; then
  command -v kiri >/dev/null 2>&1 || {
    echo "ERROR: DATABASE_URL is unset and kiri is unavailable." >&2
    echo "Install Kiri or export DATABASE_URL for a disposable PostgreSQL database." >&2
    exit 2
  }

  DATABASE_URL="postgres://twine:twine@localhost:5432/twine"
  kiri run -d --name "$container_name" \
    -e POSTGRES_USER=twine \
    -e POSTGRES_PASSWORD=twine \
    -e POSTGRES_DB=twine \
    -p 127.0.0.1:5432:5432 \
    postgres:16-alpine >/dev/null
  started_container=1

  for attempt in $(seq 1 30); do
    if kiri exec "$container_name" pg_isready -U twine -d twine >/dev/null 2>&1; then
      break
    fi
    if [[ "$attempt" -eq 30 ]]; then
      echo "ERROR: PostgreSQL did not become ready after 60 seconds." >&2
      exit 1
    fi
    sleep 2
  done
fi

export DATABASE_URL
echo "Running gate-ci Rust tests with DATABASE_URL configured."
cargo test --workspace --all-targets --locked
