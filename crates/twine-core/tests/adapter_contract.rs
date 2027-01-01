use twine_core::{
    negotiate_api_version, Adapter, AdapterError, ApiVersion, Credentials, IdempotencyKey,
    PaperAdapter, VersionRange,
};

#[test]
fn incompatible_major_version_is_rejected_with_supported_range() {
    let supported = VersionRange {
        minimum: ApiVersion { major: 1, minor: 0 },
        maximum: ApiVersion { major: 1, minor: 4 },
    };

    let error = negotiate_api_version(ApiVersion { major: 2, minor: 0 }, supported)
        .expect_err("major version changes require an explicit compatibility contract");

    assert_eq!(
        error,
        twine_core::CompatibilityError::UnsupportedVersion {
            requested: ApiVersion { major: 2, minor: 0 },
            supported,
        }
    );
}

#[test]
fn idempotency_conflicts_preserve_the_client_key() {
    let key = IdempotencyKey("order-42".to_owned());
    let error = AdapterError::Conflict {
        idempotency_key: key.clone(),
    };

    assert_eq!(
        error,
        AdapterError::Conflict {
            idempotency_key: key
        }
    );
}

#[test]
fn credentials_never_leak_through_debug_evidence() {
    let credentials = Credentials::new("do-not-log".to_owned());

    assert!(!format!("{credentials:?}").contains("do-not-log"));
}

fn paper_request() -> twine_core::AdapterRequest {
    twine_core::AdapterRequest {
        api_version: ApiVersion::CURRENT,
        idempotency_key: IdempotencyKey("order-paper-1".to_owned()),
        retry_policy: twine_core::RetryPolicy::NO_RETRY,
        command: twine_core::CommandEnvelope {
            schema_version: 1,
            command_id: "cmd-paper-1".to_owned(),
            correlation_id: "corr-paper-1".to_owned(),
            scope: twine_core::CommandScope {
                agent_id: "agent".to_owned(),
                strategy_id: "strategy".to_owned(),
                account: "account".to_owned(),
                venue: "venue".to_owned(),
                mode: twine_core::ExecutionMode::Paper,
                snapshot_id: "snap".to_owned(),
            },
            command_digest: "digest".to_owned(),
            input_snapshot_digest: "snap-digest".to_owned(),
            nonce: 1,
            expires_at_epoch_seconds: u64::MAX,
            command: twine_core::Command::SubmitOrder(twine_core::SubmitOrder {
                instrument: "INSTR".to_owned(),
                side: twine_core::OrderSide::Buy,
                quantity: 1,
                limit_price_minor: None,
            }),
        },
    }
}

#[test]
fn paper_adapter_reports_current_versions() {
    let adapter = PaperAdapter::new();
    assert_eq!(
        adapter.capabilities(),
        twine_core::AdapterCapabilities::PAPER_ONLY
    );
    assert!(adapter.supported_versions().supports(ApiVersion::CURRENT));
    assert!(!adapter
        .supported_versions()
        .supports(ApiVersion { major: 2, minor: 0 }));
}

#[test]
fn paper_adapter_accepts_valid_request_and_emits_command_accepted() {
    let adapter = PaperAdapter::new();
    let response = adapter
        .submit(paper_request(), None)
        .expect("paper adapter must accept a valid paper-mode request");

    assert_eq!(response.api_version, ApiVersion::CURRENT);
    assert_eq!(
        response.event,
        twine_core::Event::CommandAccepted {
            schema_version: 1,
            command_id: "cmd-paper-1".to_owned(),
            correlation_id: "corr-paper-1".to_owned(),
        }
    );
}

#[test]
fn paper_adapter_rejects_unsupported_major_version() {
    let adapter = PaperAdapter::new();
    let mut request = paper_request();
    request.api_version = ApiVersion { major: 2, minor: 0 };

    let error = adapter
        .submit(request, None)
        .expect_err("paper adapter must reject unsupported major versions");

    assert_eq!(
        error,
        AdapterError::UnsupportedVersion {
            requested: ApiVersion { major: 2, minor: 0 },
            supported: VersionRange::CURRENT,
        }
    );
}

#[test]
fn paper_adapter_has_no_live_network_or_credential_boundary() {
    let adapter = PaperAdapter::new();
    let response = adapter
        .submit(paper_request(), None)
        .expect("paper adapter works without credentials");

    let _ = response;
    // The paper adapter is a zero-state, keyless seam.
}
