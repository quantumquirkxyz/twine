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
        matches!(self, AdapterError::RateLimited { .. } | AdapterError::Unavailable)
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
    fn supported_versions(&self) -> VersionRange;
    fn submit(
        &self,
        request: AdapterRequest,
        credentials: Option<&Credentials>,
    ) -> Result<AdapterResponse, AdapterError>;
}

#[cfg(test)]
mod tests {
    use super::*;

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
                command: crate::contracts::Command::SubmitOrder(
                    crate::contracts::SubmitOrder {
                        instrument: "INSTR".to_owned(),
                        side: crate::contracts::OrderSide::Buy,
                        quantity: 1,
                        limit_price_minor: None,
                    },
                ),
            },
        };
        assert_eq!(request.retry_policy.max_attempts, 3);
    }
}
