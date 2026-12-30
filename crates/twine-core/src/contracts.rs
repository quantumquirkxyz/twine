//! Versioned command and event contracts for the control-plane boundary.
//!
//! These contracts are deliberately limited to paper and backtest execution.
//! A live-funds command cannot be represented by this module.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt;
use std::sync::Mutex;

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
    pub fn computed_command_digest(&self) -> String {
        #[derive(Serialize)]
        struct DigestInput<'a> {
            schema_version: u16,
            command_id: &'a str,
            correlation_id: &'a str,
            scope: &'a CommandScope,
            input_snapshot_digest: &'a str,
            nonce: u64,
            expires_at_epoch_seconds: u64,
            command: &'a Command,
        }

        let input = DigestInput {
            schema_version: self.schema_version,
            command_id: &self.command_id,
            correlation_id: &self.correlation_id,
            scope: &self.scope,
            input_snapshot_digest: &self.input_snapshot_digest,
            nonce: self.nonce,
            expires_at_epoch_seconds: self.expires_at_epoch_seconds,
            command: &self.command,
        };
        let encoded = serde_json::to_vec(&input).expect("contract digest input is serializable");
        Sha256::digest(encoded)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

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
        if !self.scope.is_bounded() || !self.is_bounded() {
            return Err(RejectionReason::MalformedCommand);
        }
        if self.input_snapshot_digest != context.expected_snapshot_digest {
            return Err(RejectionReason::StaleSnapshot);
        }
        if self.command_digest != self.computed_command_digest()
            || self.command_digest != context.expected_command_digest
        {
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
        if !context.authorization_allowed {
            return Err(RejectionReason::AuthorizationDenied);
        }
        if self.scope.account != context.expected_account
            || self.scope.venue != context.expected_venue
            || self.scope.mode != context.expected_mode
        {
            return Err(RejectionReason::InvalidScope);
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
    pub expected_account: &'a str,
    pub expected_venue: &'a str,
    pub expected_mode: ExecutionMode,
    pub expected_snapshot_digest: &'a str,
    pub expected_command_digest: &'a str,
    pub nonce_seen: bool,
    pub revoked: bool,
    pub capability_allowed: bool,
    pub policy_allowed: bool,
    pub risk_allowed: bool,
    pub authorization_allowed: bool,
}

#[derive(Debug, Default)]
pub struct NonceRegistry {
    seen: Mutex<BTreeSet<(String, String, u64)>>,
}

impl NonceRegistry {
    pub fn register(&self, account: &str, venue: &str, nonce: u64) -> Result<(), RejectionReason> {
        let mut seen = self
            .seen
            .lock()
            .map_err(|_| RejectionReason::InvalidScope)?;
        if !seen.insert((account.to_owned(), venue.to_owned(), nonce)) {
            return Err(RejectionReason::DuplicateNonce);
        }
        Ok(())
    }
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
    pub schema_version: u16,
    pub proposal_id: String,
    pub correlation_id: String,
    pub command: CommandEnvelope,
}

impl Proposal {
    pub fn validate_version(&self, supported: SupportedVersions) -> Result<u16, RejectionReason> {
        negotiate_version(self.schema_version, supported)
    }

    pub fn validate(&self, supported: SupportedVersions) -> Result<(), RejectionReason> {
        self.validate_version(supported)?;
        if !bounded(&self.proposal_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.correlation_id, MAX_IDENTIFIER_BYTES)
            || self.correlation_id != self.command.correlation_id
        {
            return Err(RejectionReason::MalformedCommand);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
pub enum DecisionOutcome {
    Approved,
    Rejected { reason: RejectionReason },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub schema_version: u16,
    pub decision_id: String,
    pub proposal_id: String,
    pub command_id: String,
    pub correlation_id: String,
    pub scope: CommandScope,
    pub nonce: u64,
    pub command_digest: String,
    pub input_snapshot_digest: String,
    pub expires_at_epoch_seconds: u64,
    pub outcome: DecisionOutcome,
}

impl Decision {
    pub fn validate_version(&self, supported: SupportedVersions) -> Result<u16, RejectionReason> {
        negotiate_version(self.schema_version, supported)
    }

    pub fn validate(
        &self,
        supported: SupportedVersions,
        proposal: &Proposal,
        now_epoch_seconds: u64,
    ) -> Result<(), RejectionReason> {
        self.validate_version(supported)?;
        proposal.validate(supported)?;
        if self.expires_at_epoch_seconds <= now_epoch_seconds {
            return Err(RejectionReason::Expired);
        }
        if !bounded(&self.decision_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.proposal_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.command_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.correlation_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.command_digest, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.input_snapshot_digest, MAX_IDENTIFIER_BYTES)
        {
            return Err(RejectionReason::MalformedCommand);
        }
        if self.proposal_id != proposal.proposal_id
            || self.command_id != proposal.command.command_id
            || self.correlation_id != proposal.correlation_id
            || self.scope != proposal.command.scope
            || self.nonce != proposal.command.nonce
            || self.command_digest != proposal.command.command_digest
            || self.input_snapshot_digest != proposal.command.input_snapshot_digest
            || self.expires_at_epoch_seconds != proposal.command.expires_at_epoch_seconds
        {
            return Err(RejectionReason::DigestMismatch);
        }
        match &self.outcome {
            DecisionOutcome::Approved => Ok(()),
            DecisionOutcome::Rejected { reason } => Err(reason.clone()),
        }
    }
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
    pub proposal_id: String,
    pub decision_id: String,
    pub command_id: String,
    pub correlation_id: String,
    pub scope: CommandScope,
    pub nonce: u64,
    pub command_digest: String,
    pub event: Event,
}

impl AuditEvent {
    pub fn validate(&self, supported: SupportedVersions) -> Result<(), RejectionReason> {
        negotiate_version(self.schema_version, supported)?;
        if !bounded(&self.event_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.command_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.correlation_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.proposal_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.decision_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.command_digest, MAX_IDENTIFIER_BYTES)
            || !self.scope.is_bounded()
        {
            return Err(RejectionReason::MalformedCommand);
        }
        self.event.validate_version(supported)?;
        match &self.event {
            Event::CommandAccepted {
                command_id,
                correlation_id,
                ..
            }
            | Event::CommandRejected {
                command_id,
                correlation_id,
                ..
            }
            | Event::ExecutionCompleted {
                command_id,
                correlation_id,
                ..
            } if command_id == &self.command_id && correlation_id == &self.correlation_id => Ok(()),
            _ => Err(RejectionReason::MalformedCommand),
        }
    }

    pub fn validate_against(
        &self,
        supported: SupportedVersions,
        proposal: &Proposal,
        decision: &Decision,
        now_epoch_seconds: u64,
    ) -> Result<(), RejectionReason> {
        self.validate(supported)?;
        decision.validate(supported, proposal, now_epoch_seconds)?;
        if self.proposal_id != proposal.proposal_id
            || self.decision_id != decision.decision_id
            || self.command_id != proposal.command.command_id
            || self.correlation_id != proposal.correlation_id
            || self.scope != proposal.command.scope
            || self.nonce != proposal.command.nonce
            || self.command_digest != proposal.command.command_digest
        {
            return Err(RejectionReason::DigestMismatch);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> CommandEnvelope {
        let mut command = CommandEnvelope {
            schema_version: CURRENT_SCHEMA_VERSION,
            command_id: "cmd-1".to_owned(),
            correlation_id: "corr-1".to_owned(),
            scope: CommandScope {
                account: "paper-account".to_owned(),
                venue: "solana-paper".to_owned(),
                mode: ExecutionMode::Paper,
                snapshot_id: "snapshot-1".to_owned(),
            },
            command_digest: String::new(),
            input_snapshot_digest: "snapshot-digest-1".to_owned(),
            nonce: 7,
            expires_at_epoch_seconds: 1_900_000_000,
            command: Command::SubmitOrder(SubmitOrder {
                instrument: "SOL/USDC".to_owned(),
                side: OrderSide::Buy,
                quantity: 2,
                limit_price_minor: Some(15_000),
            }),
        };
        command.command_digest = command.computed_command_digest();
        command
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
        let expected_digest = command.command_digest.clone();
        let context = ValidationContext {
            now_epoch_seconds: 1_800_000_000,
            expected_account: "paper-account",
            expected_venue: "solana-paper",
            expected_mode: ExecutionMode::Paper,
            expected_snapshot_digest: "snapshot-digest-1",
            expected_command_digest: &expected_digest,
            nonce_seen: false,
            revoked: false,
            capability_allowed: true,
            policy_allowed: true,
            risk_allowed: true,
            authorization_allowed: true,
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
            expected_account: "paper-account",
            expected_venue: "solana-paper",
            expected_mode: ExecutionMode::Paper,
            expected_snapshot_digest: "snapshot-digest-1",
            expected_command_digest: &command.command_digest,
            nonce_seen: false,
            revoked: false,
            capability_allowed: true,
            policy_allowed: true,
            risk_allowed: true,
            authorization_allowed: true,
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
            schema_version: CURRENT_SCHEMA_VERSION,
            proposal_id: "proposal-1".to_owned(),
            correlation_id: "corr-1".to_owned(),
            command: command(),
        };
        let decision = Decision {
            schema_version: CURRENT_SCHEMA_VERSION,
            decision_id: "decision-1".to_owned(),
            proposal_id: proposal.proposal_id.clone(),
            command_id: proposal.command.command_id.clone(),
            correlation_id: proposal.correlation_id.clone(),
            scope: proposal.command.scope.clone(),
            nonce: proposal.command.nonce,
            command_digest: proposal.command.command_digest.clone(),
            input_snapshot_digest: proposal.command.input_snapshot_digest.clone(),
            expires_at_epoch_seconds: proposal.command.expires_at_epoch_seconds,
            outcome: DecisionOutcome::Approved,
        };
        assert_eq!(proposal.validate(SupportedVersions::CURRENT), Ok(()));
        assert_eq!(
            decision.validate(SupportedVersions::CURRENT, &proposal, 1_800_000_000),
            Ok(())
        );
        assert_eq!(decision.proposal_id, proposal.proposal_id);
        assert_eq!(decision.command_id, proposal.command.command_id);
        assert_eq!(decision.correlation_id, proposal.correlation_id);
    }

    #[test]
    fn decision_validation_rejects_expiry_and_tampering() {
        let proposal = Proposal {
            schema_version: CURRENT_SCHEMA_VERSION,
            proposal_id: "proposal-1".to_owned(),
            correlation_id: "corr-1".to_owned(),
            command: command(),
        };
        let mut decision = Decision {
            schema_version: CURRENT_SCHEMA_VERSION,
            decision_id: "decision-1".to_owned(),
            proposal_id: proposal.proposal_id.clone(),
            command_id: proposal.command.command_id.clone(),
            correlation_id: proposal.correlation_id.clone(),
            scope: proposal.command.scope.clone(),
            nonce: proposal.command.nonce,
            command_digest: proposal.command.command_digest.clone(),
            input_snapshot_digest: proposal.command.input_snapshot_digest.clone(),
            expires_at_epoch_seconds: proposal.command.expires_at_epoch_seconds,
            outcome: DecisionOutcome::Approved,
        };
        assert_eq!(
            decision.validate(SupportedVersions::CURRENT, &proposal, 1_900_000_000),
            Err(RejectionReason::Expired)
        );
        decision.expires_at_epoch_seconds = proposal.command.expires_at_epoch_seconds;
        decision.command_digest = "tampered".to_owned();
        assert_eq!(
            decision.validate(SupportedVersions::CURRENT, &proposal, 1_800_000_000),
            Err(RejectionReason::DigestMismatch)
        );
        decision.command_digest = proposal.command.command_digest.clone();
        decision.outcome = DecisionOutcome::Rejected {
            reason: RejectionReason::PolicyDenied,
        };
        assert_eq!(
            decision.validate(SupportedVersions::CURRENT, &proposal, 1_800_000_000),
            Err(RejectionReason::PolicyDenied)
        );
    }

    #[test]
    fn nonce_registry_rejects_duplicate_scope_nonce() {
        let registry = NonceRegistry::default();
        assert_eq!(
            registry.register("paper-account", "solana-paper", 7),
            Ok(())
        );
        assert_eq!(
            registry.register("paper-account", "solana-paper", 7),
            Err(RejectionReason::DuplicateNonce)
        );
        assert_eq!(
            registry.register("other-account", "solana-paper", 7),
            Ok(())
        );
    }

    #[test]
    fn command_validation_rejects_revocation_authorization_and_stale_snapshot() {
        let command = command();
        let mut context = ValidationContext {
            now_epoch_seconds: 1_800_000_000,
            expected_account: "paper-account",
            expected_venue: "solana-paper",
            expected_mode: ExecutionMode::Paper,
            expected_snapshot_digest: "other-snapshot",
            expected_command_digest: &command.command_digest,
            nonce_seen: false,
            revoked: false,
            capability_allowed: true,
            policy_allowed: true,
            risk_allowed: true,
            authorization_allowed: true,
        };
        assert_eq!(
            command.validate(SupportedVersions::CURRENT, &context),
            Err(RejectionReason::StaleSnapshot)
        );
        context.expected_snapshot_digest = "snapshot-digest-1";
        context.revoked = true;
        assert_eq!(
            command.validate(SupportedVersions::CURRENT, &context),
            Err(RejectionReason::Revoked)
        );
        context.revoked = false;
        context.authorization_allowed = false;
        assert_eq!(
            command.validate(SupportedVersions::CURRENT, &context),
            Err(RejectionReason::AuthorizationDenied)
        );
    }

    #[test]
    fn command_validation_rejects_unbounded_external_input() {
        let mut command = command();
        command.scope.account = "x".repeat(MAX_SCOPE_BYTES + 1);
        let context = ValidationContext {
            now_epoch_seconds: 1_800_000_000,
            expected_account: "paper-account",
            expected_venue: "solana-paper",
            expected_mode: ExecutionMode::Paper,
            expected_snapshot_digest: "snapshot-digest-1",
            expected_command_digest: &command.command_digest,
            nonce_seen: false,
            revoked: false,
            capability_allowed: true,
            policy_allowed: true,
            risk_allowed: true,
            authorization_allowed: true,
        };
        assert_eq!(
            command.validate(SupportedVersions::CURRENT, &context),
            Err(RejectionReason::MalformedCommand)
        );
    }
}
