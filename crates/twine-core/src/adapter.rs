//! Versioned adapter and external-client compatibility contracts.
//!
//! This module defines a transport-neutral seam. It does not contain a live
//! transport, signer, or credential store; callers provide those separately.

use crate::contracts::{CommandEnvelope, Event};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Stable major/minor compatibility advertised by an adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiVersion {
    pub major: u16,
    pub minor: u16,
}

impl ApiVersion {
    pub const CURRENT: Self = Self { major: 1, minor: 0 };
}

/// A client/adapter compatibility range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionRange {
    pub minimum: ApiVersion,
    pub maximum: ApiVersion,
}

/// Capabilities advertised by an adapter implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterCapabilities {
    pub supports_paper: bool,
    pub supports_backtest: bool,
    pub supports_live_funds: bool,
}

impl AdapterCapabilities {
    pub const PAPER_ONLY: Self = Self {
        supports_paper: true,
        supports_backtest: false,
        supports_live_funds: false,
    };
}

impl VersionRange {
    pub const CURRENT: Self = Self {
        minimum: ApiVersion::CURRENT,
        maximum: ApiVersion::CURRENT,
    };

    pub const fn supports(self, version: ApiVersion) -> bool {
        version.major == self.minimum.major
            && version.minor >= self.minimum.minor
            && version.minor <= self.maximum.minor
    }
}

/// Negotiates a compatible version, rejecting major-version mismatches.
pub fn negotiate_api_version(
    requested: ApiVersion,
    supported: VersionRange,
) -> Result<ApiVersion, CompatibilityError> {
    if supported.supports(requested) {
        Ok(requested)
    } else {
        Err(CompatibilityError::UnsupportedVersion {
            requested,
            supported,
        })
    }
}

/// Retry behavior for transport failures. Commands remain idempotent by key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetryPolicy {
    pub max_attempts: u16,
    pub backoff_millis: u64,
}

impl RetryPolicy {
    pub const MAX_ATTEMPTS: u16 = 100;
    pub const MAX_BACKOFF_MILLIS: u64 = 60_000;
    pub const NO_RETRY: Self = Self {
        max_attempts: 1,
        backoff_millis: 0,
    };
}

/// Explicit idempotency identity supplied by the external client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdempotencyKey(pub String);

/// Credentials are opaque to the contract and must never be serialized.
///
/// Transport layers may call [`Credentials::token`] to place the value in an
/// authorization header; callers must not log or JSON-serialize it.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    token: String,
}

impl Credentials {
    pub fn new(token: String) -> Self {
        Self { token }
    }

    /// Returns the raw bearer value for transport-layer use only.
    pub fn token(&self) -> &str {
        &self.token
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Credentials { token: [REDACTED] }")
    }
}

/// Request/response envelope for an external adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterRequest {
    pub api_version: ApiVersion,
    pub idempotency_key: IdempotencyKey,
    pub retry_policy: RetryPolicy,
    pub command: CommandEnvelope,
}

impl AdapterRequest {
    pub fn validate(&self, supported: VersionRange) -> Result<(), AdapterError> {
        if self.idempotency_key.0.trim().is_empty() {
            return Err(AdapterError::InvalidRequest {
                code: "missing_idempotency_key".to_owned(),
                message: "idempotency key must not be empty".to_owned(),
            });
        }
        if self.retry_policy.max_attempts == 0
            || self.retry_policy.max_attempts > RetryPolicy::MAX_ATTEMPTS
            || self.retry_policy.backoff_millis > RetryPolicy::MAX_BACKOFF_MILLIS
        {
            return Err(AdapterError::InvalidRequest {
                code: "invalid_retry_policy".to_owned(),
                message: "retry policy is outside the supported bounds".to_owned(),
            });
        }
        negotiate_api_version(self.api_version, supported)
            .map(|_| ())
            .map_err(
                |CompatibilityError::UnsupportedVersion {
                     requested,
                     supported,
                 }| AdapterError::UnsupportedVersion {
                    requested,
                    supported,
                },
            )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterResponse {
    pub api_version: ApiVersion,
    pub event: Event,
}

/// Adapter errors are safe to expose to clients and suitable for audit logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdapterError {
    InvalidRequest {
        code: String,
        message: String,
    },
    CapabilityMismatch {
        capability: String,
    },
    UnsupportedVersion {
        requested: ApiVersion,
        supported: VersionRange,
    },
    Unauthorized,
    NotFound,
    Conflict {
        idempotency_key: IdempotencyKey,
    },
    /// Transport may retry after `retry_after_millis`.
    RateLimited {
        retry_after_millis: u64,
    },
    /// Transport may retry the request.
    Unavailable,
}

impl AdapterError {
    /// Returns true when the error describes a transient condition that a
    /// client may retry, subject to its [`RetryPolicy`].
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            AdapterError::RateLimited { .. } | AdapterError::Unavailable
        )
    }
}

impl fmt::Display for AdapterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for AdapterError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompatibilityError {
    UnsupportedVersion {
        requested: ApiVersion,
        supported: VersionRange,
    },
}

/// The narrow adapter seam implemented by paper/backtest adapters.
pub trait Adapter {
    fn capabilities(&self) -> AdapterCapabilities;
    fn supported_versions(&self) -> VersionRange;
    fn submit(
        &self,
        request: AdapterRequest,
        credentials: Option<&Credentials>,
    ) -> Result<AdapterResponse, AdapterError>;
}

/// HTTP methods used by the external client contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpMethod {
    Post,
    Get,
}

/// Endpoint mapping for the adapter submit operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdapterEndpoint {
    pub method: HttpMethod,
    pub path: &'static str,
}

/// The submit endpoint advertised by version 1 of the contract.
pub const SUBMIT_ENDPOINT: AdapterEndpoint = AdapterEndpoint {
    method: HttpMethod::Post,
    path: "/v1/adapters/submit",
};

/// JSON wire error envelope returned to external clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireError {
    pub error: String,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_millis: Option<u64>,
}

impl WireError {
    pub fn from_adapter_error(error: &AdapterError) -> Self {
        match error {
            AdapterError::InvalidRequest { code, message } => WireError {
                error: message.clone(),
                code: code.clone(),
                retry_after_millis: None,
            },
            AdapterError::CapabilityMismatch { capability } => WireError {
                error: format!("unsupported capability: {capability}"),
                code: "capability_mismatch".to_owned(),
                retry_after_millis: None,
            },
            AdapterError::UnsupportedVersion { .. } => WireError {
                error: "unsupported API version".to_owned(),
                code: "unsupported_version".to_owned(),
                retry_after_millis: None,
            },
            AdapterError::Unauthorized => WireError {
                error: "unauthorized".to_owned(),
                code: "unauthorized".to_owned(),
                retry_after_millis: None,
            },
            AdapterError::NotFound => WireError {
                error: "not found".to_owned(),
                code: "not_found".to_owned(),
                retry_after_millis: None,
            },
            AdapterError::Conflict { .. } => WireError {
                error: "conflict".to_owned(),
                code: "conflict".to_owned(),
                retry_after_millis: None,
            },
            AdapterError::RateLimited { retry_after_millis } => WireError {
                error: "rate limited".to_owned(),
                code: "rate_limited".to_owned(),
                retry_after_millis: Some(*retry_after_millis),
            },
            AdapterError::Unavailable => WireError {
                error: "service unavailable".to_owned(),
                code: "unavailable".to_owned(),
                retry_after_millis: None,
            },
        }
    }
}

/// Contract-level content negotiation for the HTTP/JSON client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentNegotiation {
    pub accept: &'static str,
    pub content_type: &'static str,
    pub api_version_header: &'static str,
}

impl ContentNegotiation {
    pub const V1: Self = Self {
        accept: "application/json",
        content_type: "application/json",
        api_version_header: "X-Twine-Api-Version",
    };
}

/// Minimal transport client interface implemented by callers.
pub trait HttpClient {
    fn submit_json(
        &self,
        endpoint: AdapterEndpoint,
        body: &[u8],
        credentials: Option<&Credentials>,
    ) -> Result<Vec<u8>, AdapterError>;
}

/// A paper implementation of the [`Adapter`] seam for local verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaperAdapter;

impl PaperAdapter {
    pub const fn new() -> Self {
        Self
    }
}

impl Default for PaperAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl Adapter for PaperAdapter {
    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities::PAPER_ONLY
    }

    fn supported_versions(&self) -> VersionRange {
        VersionRange::CURRENT
    }

    fn submit(
        &self,
        request: AdapterRequest,
        _credentials: Option<&Credentials>,
    ) -> Result<AdapterResponse, AdapterError> {
        request.validate(self.supported_versions())?;

        let event = Event::CommandAccepted {
            schema_version: request.command.schema_version,
            command_id: request.command.command_id.clone(),
            correlation_id: request.command.correlation_id.clone(),
        };

        Ok(AdapterResponse {
            api_version: request.api_version,
            event,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_command() -> CommandEnvelope {
        CommandEnvelope {
            schema_version: 1,
            command_id: "command-1".to_owned(),
            correlation_id: "correlation-1".to_owned(),
            scope: crate::contracts::CommandScope {
                agent_id: "agent".to_owned(),
                strategy_id: "strategy".to_owned(),
                account: "account".to_owned(),
                venue: "venue".to_owned(),
                mode: crate::contracts::ExecutionMode::Paper,
                snapshot_id: "snapshot".to_owned(),
            },
            command_digest: "digest".to_owned(),
            input_snapshot_digest: "snapshot-digest".to_owned(),
            nonce: 1,
            expires_at_epoch_seconds: u64::MAX,
            command: crate::contracts::Command::SubmitOrder(crate::contracts::SubmitOrder {
                instrument: "INSTR".to_owned(),
                side: crate::contracts::OrderSide::Buy,
                quantity: 1,
                limit_price_minor: None,
            }),
        }
    }

    #[test]
    fn negotiates_minor_versions_within_same_major() {
        let supported = VersionRange {
            minimum: ApiVersion { major: 1, minor: 0 },
            maximum: ApiVersion { major: 1, minor: 2 },
        };
        assert_eq!(
            negotiate_api_version(ApiVersion { major: 1, minor: 1 }, supported),
            Ok(ApiVersion { major: 1, minor: 1 })
        );
        assert!(negotiate_api_version(ApiVersion { major: 2, minor: 0 }, supported).is_err());
    }

    #[test]
    fn credentials_debug_output_is_redacted() {
        let credentials = Credentials::new("secret".to_owned());
        let debug = format!("{credentials:?}");
        assert!(!debug.contains("secret"));
        assert!(debug.contains("REDACTED"));
    }

    #[test]
    fn retry_policy_defaults_to_single_attempt() {
        assert_eq!(RetryPolicy::NO_RETRY.max_attempts, 1);
    }

    #[test]
    fn rate_limited_and_unavailable_are_retryable() {
        assert!(AdapterError::RateLimited {
            retry_after_millis: 100,
        }
        .is_retryable());
        assert!(AdapterError::Unavailable.is_retryable());
        assert!(!AdapterError::Unauthorized.is_retryable());
        assert!(!AdapterError::NotFound.is_retryable());
    }

    #[test]
    fn request_validation_rejects_missing_identity_and_retry_budget() {
        let mut request = AdapterRequest {
            api_version: ApiVersion::CURRENT,
            idempotency_key: IdempotencyKey(String::new()),
            retry_policy: RetryPolicy::NO_RETRY,
            command: test_command(),
        };
        assert!(matches!(
            request.validate(VersionRange::CURRENT),
            Err(AdapterError::InvalidRequest {
                code,
                ..
            }) if code == "missing_idempotency_key"
        ));

        request.idempotency_key = IdempotencyKey("request-1".to_owned());
        request.retry_policy.max_attempts = 0;
        assert!(matches!(
            request.validate(VersionRange::CURRENT),
            Err(AdapterError::InvalidRequest {
                code,
                ..
            }) if code == "invalid_retry_policy"
        ));

        request.retry_policy.max_attempts = RetryPolicy::MAX_ATTEMPTS + 1;
        assert!(matches!(
            request.validate(VersionRange::CURRENT),
            Err(AdapterError::InvalidRequest {
                code,
                ..
            }) if code == "invalid_retry_policy"
        ));

        request.retry_policy.max_attempts = RetryPolicy::MAX_ATTEMPTS;
        request.retry_policy.backoff_millis = RetryPolicy::MAX_BACKOFF_MILLIS + 1;
        assert!(matches!(
            request.validate(VersionRange::CURRENT),
            Err(AdapterError::InvalidRequest {
                code,
                ..
            }) if code == "invalid_retry_policy"
        ));
    }

    #[test]
    fn capability_mismatch_has_stable_wire_code() {
        let wire = WireError::from_adapter_error(&AdapterError::CapabilityMismatch {
            capability: "market_data".to_owned(),
        });
        assert_eq!(wire.code, "capability_mismatch");
        assert_eq!(wire.error, "unsupported capability: market_data");
    }

    #[test]
    fn adapter_request_carries_retry_policy() {
        let request = AdapterRequest {
            api_version: ApiVersion::CURRENT,
            idempotency_key: IdempotencyKey("order-1".to_owned()),
            retry_policy: RetryPolicy {
                max_attempts: 3,
                backoff_millis: 100,
            },
            command: CommandEnvelope {
                schema_version: 1,
                command_id: "cmd-1".to_owned(),
                correlation_id: "corr-1".to_owned(),
                scope: crate::contracts::CommandScope {
                    agent_id: "agent".to_owned(),
                    strategy_id: "strategy".to_owned(),
                    account: "account".to_owned(),
                    venue: "venue".to_owned(),
                    mode: crate::contracts::ExecutionMode::Paper,
                    snapshot_id: "snap".to_owned(),
                },
                command_digest: "digest".to_owned(),
                input_snapshot_digest: "snap-digest".to_owned(),
                nonce: 1,
                expires_at_epoch_seconds: u64::MAX,
                command: crate::contracts::Command::SubmitOrder(crate::contracts::SubmitOrder {
                    instrument: "INSTR".to_owned(),
                    side: crate::contracts::OrderSide::Buy,
                    quantity: 1,
                    limit_price_minor: None,
                }),
            },
        };
        assert_eq!(request.retry_policy.max_attempts, 3);
    }

    #[test]
    fn submit_endpoint_is_post_to_v1_adapters_submit() {
        assert_eq!(SUBMIT_ENDPOINT.method, HttpMethod::Post);
        assert_eq!(SUBMIT_ENDPOINT.path, "/v1/adapters/submit");
    }

    #[test]
    fn wire_error_from_adapter_error_preserves_retry_after() {
        let rate_limited = AdapterError::RateLimited {
            retry_after_millis: 500,
        };
        let wire = WireError::from_adapter_error(&rate_limited);
        assert_eq!(wire.code, "rate_limited");
        assert_eq!(wire.retry_after_millis, Some(500));

        let unauthorized = WireError::from_adapter_error(&AdapterError::Unauthorized);
        assert_eq!(unauthorized.code, "unauthorized");
        assert_eq!(unauthorized.retry_after_millis, None);
    }

    #[test]
    fn content_negotiation_v1_uses_json() {
        assert_eq!(ContentNegotiation::V1.accept, "application/json");
        assert_eq!(ContentNegotiation::V1.content_type, "application/json");
        assert_eq!(
            ContentNegotiation::V1.api_version_header,
            "X-Twine-Api-Version"
        );
    }
}
