# Paper scenario isolation

The paper scenario is intentionally isolated at two boundaries:

1. `twine_core::SolanaPaperAdapter` accepts only an already evaluated
   `ExecutionMode::Paper` proposal. It has no wallet, credential, RPC client,
   live-adapter selector, or network dependency.
2. A deployment that runs paper scenarios must use a separate Kiri-managed
   process with `--network none`, read-only storage, dropped capabilities, no
   live credentials, and only fixture data plus a trusted audit digest.

The checked-in isolation script launches the reviewed runner through Kiri and
probes that outbound access is denied, then verifies the Rust adapter boundary.
`crates/twine-core/tests/paper_adapter.rs::paper_scenario_replays_audit_export_and_rejects_tampering`
proves the end-to-end scenario: the evaluated proposal is simulated, its audit
export is serialized and replayed, and tampering is rejected. The
`paper_adapter_has_no_live_network_or_credential_boundary` test proves the
adapter remains a zero-state keyless boundary.

This is a deployment requirement, not an authorization to deploy live trading.
The Kiri command must not set `TWINE_RPC_URL`, access a wallet/keypair, or share
credentials with a live adapter. Live authority requires a separate deployment,
configuration, and readiness decision as described in ADR 0008.
