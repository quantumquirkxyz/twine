# Paper scenario isolation

The paper scenario is intentionally isolated at two boundaries:

1. `twine_core::SolanaPaperAdapter` accepts only an already evaluated
   `ExecutionMode::Paper` proposal. It has no wallet, credential, RPC client,
   live-adapter selector, or network dependency.
2. A deployment that runs paper scenarios must use a separate runtime with no
   network namespace, no published ports, no host-gateway mapping, and no live
   credentials. The paper runtime may receive fixture data and a trusted audit
   digest only.

The Docker deployment profile in `deploy/paper/docker-compose.yml` is the concrete
network-isolation boundary. The checked-in contract test
`crates/twine-core/tests/paper_adapter.rs::paper_scenario_replays_audit_export_and_rejects_tampering`
proves the end-to-end scenario: the evaluated proposal is simulated, its audit
export is serialized and replayed, and tampering is rejected. The
`paper_adapter_has_no_live_network_or_credential_boundary` test proves the
adapter remains a zero-state keyless boundary.

This is a deployment requirement, not an authorization to deploy live trading.
Any future paper runner must preserve the following profile:

```yaml
services:
  paper-runner:
    image: ${TWINE_PAPER_IMAGE:?Set TWINE_PAPER_IMAGE to a reviewed paper-runner image@sha256:digest}
    network_mode: "none"
    read_only: true
    cap_drop: ["ALL"]
    security_opt: ["no-new-privileges:true"]
    ports: []
    extra_hosts: []
    environment:
      TWINE_EXECUTION_MODE: paper
      TWINE_TRUSTED_AUDIT_DIGEST: ${TWINE_TRUSTED_AUDIT_DIGEST:?Set a store-trusted audit digest}
```

The profile must not set `TWINE_RPC_URL`, mount a wallet/keypair, or share a
network with a live adapter. Live authority requires a separate deployment,
configuration, and readiness decision as described in ADR 0008.
