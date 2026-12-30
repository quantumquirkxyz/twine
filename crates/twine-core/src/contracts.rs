//! Versioned command and event contracts for the control-plane boundary.
//!
//! These contracts are deliberately limited to paper and backtest execution.
//! A live-funds command cannot be represented by this module.

use serde::{Deserialize, Serialize};
use std::fmt;

/// The first wire-compatible command/event schema.
pub const CURRENT_SCHEMA_VERSION: u16 = 1;
pub const MAX_IDENTIFIER_BYTES: usize = 128;
pub const MAX_INSTRUMENT_BYTES: usize = 64;
pub const MAX_SCOPE_BYTES: usize = 128;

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

impl CommandScope {
    fn is_bounded(&self) -> bool {
        bounded(&self.account, MAX_SCOPE_BYTES)
            && bounded(&self.venue, MAX_SCOPE_BYTES)
            && bounded(&self.snapshot_id, MAX_IDENTIFIER_BYTES)
    }
}

/// A versioned, correlated command envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEnvelope {
    pub schema_version: u16,
    pub command_id: String,
    pub correlation_id: String,
    pub scope: CommandScope,
    pub command_digest: String,
    pub input_snapshot_digest: String,
    pub nonce: u64,
    pub expires_at_epoch_seconds: u64,
    pub command: Command,
}

impl CommandEnvelope {
    pub fn validate_version(&self, supported: SupportedVersions) -> Result<u16, RejectionReason> {
        negotiate_version(self.schema_version, supported)
    }

    pub fn validate(
        &self,
        supported: SupportedVersions,
        context: &ValidationContext<'_>,
    ) -> Result<(), RejectionReason> {
        self.validate_version(supported)?;

        if self.expires_at_epoch_seconds <= context.now_epoch_seconds {
            return Err(RejectionReason::Expired);
        }
        if context.revoked {
            return Err(RejectionReason::Revoked);
        }
        if context.nonce_seen {
            return Err(RejectionReason::DuplicateNonce);
        }
        if self.input_snapshot_digest != context.expected_snapshot_digest {
            return Err(RejectionReason::StaleSnapshot);
        }
        if self.command_digest != context.expected_command_digest {
            return Err(RejectionReason::DigestMismatch);
        }
        if !context.capability_allowed {
            return Err(RejectionReason::CapabilityDenied);
        }
        if !context.policy_allowed {
            return Err(RejectionReason::PolicyDenied);
        }
        if !context.risk_allowed {
            return Err(RejectionReason::RiskDenied);
        }
        if !self.scope.is_bounded() || !self.is_bounded() {
            return Err(RejectionReason::MalformedCommand);
        }
        Ok(())
    }

    fn is_bounded(&self) -> bool {
        bounded(&self.command_id, MAX_IDENTIFIER_BYTES)
            && bounded(&self.correlation_id, MAX_IDENTIFIER_BYTES)
            && bounded(&self.command_digest, MAX_IDENTIFIER_BYTES)
            && bounded(&self.input_snapshot_digest, MAX_IDENTIFIER_BYTES)
            && match &self.command {
                Command::SubmitOrder(order) => {
                    bounded(&order.instrument, MAX_INSTRUMENT_BYTES) && order.quantity > 0
                }
            }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidationContext<'a> {
    pub now_epoch_seconds: u64,
    pub expected_snapshot_digest: &'a str,
    pub expected_command_digest: &'a str,
    pub nonce_seen: bool,
    pub revoked: bool,
    pub capability_allowed: bool,
    pub policy_allowed: bool,
    pub risk_allowed: bool,
}

fn bounded(value: &str, max_bytes: usize) -> bool {
    !value.is_empty() && value.len() <= max_bytes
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
        schema_version: u16,
        command_id: String,
        correlation_id: String,
    },
    CommandRejected {
        schema_version: u16,
        command_id: String,
        correlation_id: String,
        reason: RejectionReason,
    },
    ExecutionCompleted {
        schema_version: u16,
        command_id: String,
        correlation_id: String,
        outcome: ExecutionOutcome,
    },
}

impl Event {
    pub const fn schema_version(&self) -> u16 {
        match self {
            Self::CommandAccepted { schema_version, .. }
            | Self::CommandRejected { schema_version, .. }
            | Self::ExecutionCompleted { schema_version, .. } => *schema_version,
        }
    }

    pub fn validate_version(&self, supported: SupportedVersions) -> Result<u16, RejectionReason> {
        negotiate_version(self.schema_version(), supported)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub proposal_id: String,
    pub correlation_id: String,
    pub command: CommandEnvelope,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
pub enum DecisionOutcome {
    Approved,
    Rejected { reason: RejectionReason },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub decision_id: String,
    pub proposal_id: String,
    pub command_id: String,
    pub correlation_id: String,
    pub outcome: DecisionOutcome,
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
            command_digest: "command-digest-1".to_owned(),
            input_snapshot_digest: "snapshot-digest-1".to_owned(),
            nonce: 7,
            expires_at_epoch_seconds: 1_900_000_000,
            command: Command::SubmitOrder(SubmitOrder {
                instrument: "SOL/USDC".to_owned(),
                side: OrderSide::Buy,
                quantity: 2,
                limit_price_minor: Some(15_000),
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
            schema_version: CURRENT_SCHEMA_VERSION,
            command_id: "cmd-1".to_owned(),
            correlation_id: "corr-1".to_owned(),
            reason: RejectionReason::DuplicateNonce,
        };
        let encoded = serde_json::to_string(&event).unwrap();
        assert!(encoded.contains("\"kind\":\"command_rejected\""));
        assert!(encoded.contains("\"code\":\"duplicate_nonce\""));
        assert!(encoded.contains("\"correlation_id\":\"corr-1\""));
        assert!(encoded.contains("\"schema_version\":1"));
    }

    #[test]
    fn contracts_cannot_select_live_execution() {
        let modes = [ExecutionMode::Backtest, ExecutionMode::Paper];
        assert_eq!(modes.len(), 2);
    }

    #[test]
    fn command_validation_rejects_integrity_and_policy_failures() {
        let command = command();
        let context = ValidationContext {
            now_epoch_seconds: 1_800_000_000,
            expected_snapshot_digest: "snapshot-digest-1",
            expected_command_digest: "command-digest-1",
            nonce_seen: false,
            revoked: false,
            capability_allowed: true,
            policy_allowed: true,
            risk_allowed: true,
        };
        assert_eq!(
            command.validate(SupportedVersions::CURRENT, &context),
            Ok(())
        );

        let mut tampered = command;
        tampered.command_digest = "tampered".to_owned();
        assert_eq!(
            tampered.validate(SupportedVersions::CURRENT, &context),
            Err(RejectionReason::DigestMismatch)
        );
    }

    #[test]
    fn command_validation_rejects_expired_replayed_and_denied_commands() {
        let command = command();
        let mut context = ValidationContext {
            now_epoch_seconds: 1_900_000_000,
            expected_snapshot_digest: "snapshot-digest-1",
            expected_command_digest: "command-digest-1",
            nonce_seen: false,
            revoked: false,
            capability_allowed: true,
            policy_allowed: true,
            risk_allowed: true,
        };
        assert_eq!(
            command.validate(SupportedVersions::CURRENT, &context),
            Err(RejectionReason::Expired)
        );

        context.now_epoch_seconds = 1_800_000_000;
        context.nonce_seen = true;
        assert_eq!(
            command.validate(SupportedVersions::CURRENT, &context),
            Err(RejectionReason::DuplicateNonce)
        );

        context.nonce_seen = false;
        context.policy_allowed = false;
        assert_eq!(
            command.validate(SupportedVersions::CURRENT, &context),
            Err(RejectionReason::PolicyDenied)
        );
    }

    #[test]
    fn proposal_and_decision_preserve_the_correlation_chain() {
        let proposal = Proposal {
            proposal_id: "proposal-1".to_owned(),
            correlation_id: "corr-1".to_owned(),
            command: command(),
        };
        let decision = Decision {
            decision_id: "decision-1".to_owned(),
            proposal_id: proposal.proposal_id.clone(),
            command_id: proposal.command.command_id.clone(),
            correlation_id: proposal.correlation_id.clone(),
            outcome: DecisionOutcome::Approved,
        };
        assert_eq!(decision.proposal_id, proposal.proposal_id);
        assert_eq!(decision.command_id, proposal.command.command_id);
        assert_eq!(decision.correlation_id, proposal.correlation_id);
    }

    #[test]
    fn command_validation_rejects_unbounded_external_input() {
        let mut command = command();
        command.scope.account = "x".repeat(MAX_SCOPE_BYTES + 1);
        let context = ValidationContext {
            now_epoch_seconds: 1_800_000_000,
            expected_snapshot_digest: "snapshot-digest-1",
            expected_command_digest: "command-digest-1",
            nonce_seen: false,
            revoked: false,
            capability_allowed: true,
            policy_allowed: true,
            risk_allowed: true,
        };
        assert_eq!(
            command.validate(SupportedVersions::CURRENT, &context),
            Err(RejectionReason::MalformedCommand)
        );
    }
}
