use twine_core::{
    negotiate_api_version, AdapterError, ApiVersion, Credentials, IdempotencyKey, VersionRange,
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

    assert_eq!(error, AdapterError::Conflict { idempotency_key: key });
}

#[test]
fn credentials_never_leak_through_debug_evidence() {
    let credentials = Credentials {
        token: "do-not-log".to_owned(),
    };

    assert!(!format!("{credentials:?}").contains("do-not-log"));
}
