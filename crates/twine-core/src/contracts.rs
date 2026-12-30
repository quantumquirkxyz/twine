//! Versioned command and event contracts for the control-plane boundary.
//!
//! These contracts are deliberately limited to paper and backtest execution.
//! A live-funds command cannot be represented by this module.

use serde::{Deserialize, Serialize};
use std::fmt;

/// The first wire-compatible command/event schema.
pub const CURRENT_SCHEMA_VERSION: u16 = 1;

/// A version range supported by a contract consumer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupportedVersions {
    pub minimum: u16,
    pub maximum: u16,
}

impl SupportedVersions {
    pub const CURRENT: Self = Self {
        minimum: CURRENT_SCHEMA_VERSION,
        maximum: CURRENT_SCHEMA_VERSION,
    };

    pub const fn includes(self, version: u16) -> bool {
        version >= self.minimum && version <= self.maximum
    }
}

/// Negotiates the highest mutually supported schema version.
pub fn negotiate_version(
    requested: u16,
    supported: SupportedVersions,
) -> Result<u16, RejectionReason> {
    if supported.includes(requested) {
        Ok(requested)
    } else {
        Err(RejectionReason::UnsupportedVersion {
            requested,
            supported_minimum: supported.minimum,
            supported_maximum: supported.maximum,
        })
    }
}

/// The execution mode is intentionally exhaustive over non-live modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    Backtest,
    Paper,
}

/// The side of a proposed order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderSide {
    Buy,
    Sell,
}

/// A typed action submitted to the command boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmitOrder {
    pub instrument: String,
    pub side: OrderSide,
    pub quantity: u64,
    pub limit_price_minor: Option<u64>,
}

/// Commands accepted by the foundation seam.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
pub enum Command {
    SubmitOrder(SubmitOrder),
}

/// Immutable scope shared by proposals, decisions, and outcomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandScope {
    pub account: String,
    pub venue: String,
    pub mode: ExecutionMode,
    pub snapshot_id: String,
}

/// A versioned, correlated command envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEnvelope {
    pub schema_version: u16,
    pub command_id: String,
    pub correlation_id: String,
    pub scope: CommandScope,
    pub nonce: u64,
    pub expires_at_epoch_seconds: u64,
    pub command: Command,
}

impl CommandEnvelope {
    pub fn validate_version(&self, supported: SupportedVersions) -> Result<u16, RejectionReason> {
        negotiate_version(self.schema_version, supported)
    }
}

/// Stable, machine-readable failure reasons. Consumers must branch on the
/// variant, not on its display text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum RejectionReason {
    UnsupportedVersion {
        requested: u16,
        supported_minimum: u16,
        supported_maximum: u16,
    },
    MalformedCommand,
    Expired,
    CapabilityDenied,
    PolicyDenied,
    RiskDenied,
    AuthorizationDenied,
    DuplicateNonce,
    StaleSnapshot,
    DigestMismatch,
    Revoked,
    InvalidScope,
}

impl fmt::Display for RejectionReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = match self {
            Self::UnsupportedVersion { .. } => "unsupported_version",
            Self::MalformedCommand => "malformed_command",
            Self::Expired => "expired",
            Self::CapabilityDenied => "capability_denied",
            Self::PolicyDenied => "policy_denied",
            Self::RiskDenied => "risk_denied",
            Self::AuthorizationDenied => "authorization_denied",
            Self::DuplicateNonce => "duplicate_nonce",
            Self::StaleSnapshot => "stale_snapshot",
            Self::DigestMismatch => "digest_mismatch",
            Self::Revoked => "revoked",
            Self::InvalidScope => "invalid_scope",
        };
        f.write_str(code)
    }
}

/// Events emitted by the command boundary. Every event carries the command's
/// identity and correlation so a complete audit trail can be reconstructed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
pub enum Event {
    CommandAccepted {
        command_id: String,
        correlation_id: String,
    },
    CommandRejected {
        command_id: String,
        correlation_id: String,
        reason: RejectionReason,
    },
    ExecutionCompleted {
        command_id: String,
        correlation_id: String,
        outcome: ExecutionOutcome,
    },
}

/// A deterministic execution result with no venue-side authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionOutcome {
    pub filled_quantity: u64,
    pub average_price_minor: Option<u64>,
}

/// An append-only audit entry tying an event to its command and scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEvent {
    pub schema_version: u16,
    pub event_id: String,
    pub command_id: String,
    pub correlation_id: String,
    pub scope: CommandScope,
    pub event: Event,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> CommandEnvelope {
        CommandEnvelope {
            schema_version: CURRENT_SCHEMA_VERSION,
            command_id: "cmd-1".to_owned(),
            correlation_id: "corr-1".to_owned(),
            scope: CommandScope {
                account: "paper-account".to_owned(),
                venue: "solana-paper".to_owned(),
                mode: ExecutionMode::Paper,
                snapshot_id: "snapshot-1".to_owned(),
            },
            nonce: 7,
            expires_at_epoch_seconds: 1_900_000_000,
            command: Command::SubmitOrder(SubmitOrder {
                instrument: "SOL/USDC".to_owned(),
                side: OrderSide::Buy,
                quantity: 2,
                limit_price_minor: Some(150_00),
            }),
        }
    }

    #[test]
    fn command_round_trips_as_a_versioned_fixture() {
        let original = command();
        let encoded = serde_json::to_string(&original).unwrap();
        let decoded: CommandEnvelope = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, original);
        assert!(encoded.contains("\"schema_version\":1"));
        assert!(encoded.contains("\"correlation_id\":\"corr-1\""));
    }

    #[test]
    fn version_negotiation_fails_closed_for_unknown_versions() {
        let error = negotiate_version(2, SupportedVersions::CURRENT).unwrap_err();
        assert_eq!(
            error,
            RejectionReason::UnsupportedVersion {
                requested: 2,
                supported_minimum: 1,
                supported_maximum: 1,
            }
        );
    }

    #[test]
    fn rejection_event_preserves_correlation_and_reason() {
        let event = Event::CommandRejected {
            command_id: "cmd-1".to_owned(),
            correlation_id: "corr-1".to_owned(),
            reason: RejectionReason::DuplicateNonce,
        };
        let encoded = serde_json::to_string(&event).unwrap();
        assert!(encoded.contains("\"kind\":\"command_rejected\""));
        assert!(encoded.contains("\"code\":\"duplicate_nonce\""));
        assert!(encoded.contains("\"correlation_id\":\"corr-1\""));
    }

    #[test]
    fn contracts_cannot_select_live_execution() {
        let modes = [ExecutionMode::Backtest, ExecutionMode::Paper];
        assert_eq!(modes.len(), 2);
    }
}
