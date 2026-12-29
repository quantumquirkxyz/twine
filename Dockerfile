# syntax=docker/dockerfile:1

FROM rust:1.82-bookworm AS builder
WORKDIR /workspace
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY . .
RUN cargo build --release -p twine-api

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home twine
WORKDIR /app
COPY --from=builder /workspace/target/release/twine-api /usr/local/bin/twine-api
USER twine
ENV TWINE_API_ADDR=0.0.0.0:3000
EXPOSE 3000
ENTRYPOINT ["twine-api"]
