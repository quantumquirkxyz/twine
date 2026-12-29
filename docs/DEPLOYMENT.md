# Deployment

## Local API with Docker

1. Copy `.env.example` to `.env`.
2. Set `JWT_SECRET` to a cryptographically random secret of at least 32 bytes.
3. Set `TWINE_RPC_URL` and `TWINE_PROGRAM_ID` for the target Solana cluster.
4. Run:

```sh
docker compose up --build
```

The API listens on port 3000 inside the container. The default compose mapping exposes it on host port 3000; override `TWINE_API_PORT` if needed.

## Production requirements

- Terminate TLS at a trusted reverse proxy or load balancer.
- Configure trusted proxy addresses before using forwarded client-IP headers. The current API rate limiter uses the socket peer address.
- Store JWT secrets in a managed secret store and define rotation/revocation procedures.
- Replace process-local challenge and rate-limit maps with shared storage when running multiple replicas.
- Monitor RPC latency, request failures, rate-limit responses, and API availability.
- Use a dedicated Solana RPC provider with appropriate availability and rate limits.
- Deploy a program ID and IDL generated from the exact reviewed program source.
- Apply least-privilege network policies and run containers as non-root (the supplied image does).
- Back up operational configuration and document incident response.

The supplied container configuration is a starting point, not a complete production security baseline.
