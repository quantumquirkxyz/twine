# syntax=docker/dockerfile:1

FROM rust:1.101-bookworm AS builder
WORKDIR /workspace
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY . .
RUN cargo build --release --locked -p twine-indexer

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10002 --create-home twine-indexer
WORKDIR /app
COPY --from=builder /workspace/target/release/twine-indexer /usr/local/bin/twine-indexer
USER twine-indexer
ENTRYPOINT ["twine-indexer"]
