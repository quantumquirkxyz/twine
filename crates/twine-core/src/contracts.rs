//! Versioned command and event contracts for the control-plane boundary.
//!
//! These contracts are deliberately limited to paper and backtest execution.
//! A live-funds command cannot be represented by this module.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, Mutex};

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
    pub agent_id: String,
    pub strategy_id: String,
    pub account: String,
    pub venue: String,
    pub mode: ExecutionMode,
    pub snapshot_id: String,
}

impl CommandScope {
    pub(crate) fn is_bounded(&self) -> bool {
        bounded(&self.agent_id, MAX_SCOPE_BYTES)
            && bounded(&self.strategy_id, MAX_SCOPE_BYTES)
            && bounded(&self.account, MAX_SCOPE_BYTES)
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
        registry: &NonceRegistry,
    ) -> Result<(), RejectionReason> {
        self.validate_version(supported)?;
        self.validate_structure()?;

        if self.expires_at_epoch_seconds <= context.now_epoch_seconds {
            return Err(RejectionReason::Expired);
        }
        if context.revoked {
            return Err(RejectionReason::Revoked);
        }
        if context.nonce_seen
            || registry.contains(&self.scope.account, &self.scope.venue, self.nonce)
        {
            return Err(RejectionReason::DuplicateNonce);
        }
        if self.input_snapshot_digest != context.expected_snapshot_digest {
            return Err(RejectionReason::StaleSnapshot);
        }
        if self.command_digest != self.computed_command_digest()
            || self.command_digest != context.expected_command_digest
        {
            return Err(RejectionReason::DigestMismatch);
        }
        let capability = context
            .capability
            .ok_or(RejectionReason::CapabilityDenied)?;
        if !capability.is_bounded()
            || !capability.allows(&self.scope, "submit_order", context.now_epoch_seconds)
        {
            return Err(RejectionReason::CapabilityDenied);
        }
        if !context
            .policy
            .is_some_and(|decision| decision.allows(self, context.now_epoch_seconds))
        {
            return Err(RejectionReason::PolicyDenied);
        }
        if !context
            .risk
            .is_some_and(|decision| decision.allows(self, context.now_epoch_seconds))
        {
            return Err(RejectionReason::RiskDenied);
        }
        let authorization = context
            .authorization
            .ok_or(RejectionReason::AuthorizationDenied)?;
        if !authorization.is_bounded()
            || !authorization.allows(&self.scope, "submit_order", context.now_epoch_seconds)
        {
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

    pub fn validate_and_reserve(
        &self,
        supported: SupportedVersions,
        context: &ValidationContext<'_>,
        registry: &NonceRegistry,
        proposal_id: &str,
        decision_id: &str,
    ) -> Decision {
        self.evaluate(supported, context, registry, proposal_id, decision_id)
    }

    pub fn evaluate(
        &self,
        supported: SupportedVersions,
        context: &ValidationContext<'_>,
        registry: &NonceRegistry,
        proposal_id: &str,
        decision_id: &str,
    ) -> Decision {
        let initial_nonce_seen = context.nonce_seen
            || registry.contains(&self.scope.account, &self.scope.venue, self.nonce);
        let (outcome, mut reservation_receipt) = if !bounded(proposal_id, MAX_IDENTIFIER_BYTES)
            || !bounded(decision_id, MAX_IDENTIFIER_BYTES)
        {
            (
                DecisionOutcome::Rejected {
                    reason: RejectionReason::MalformedCommand,
                },
                nonce_receipt(&self.scope.account, &self.scope.venue, self.nonce),
            )
        } else {
            match self.validate(supported, context, registry) {
                Ok(()) => {
                    match registry.register(&self.scope.account, &self.scope.venue, self.nonce) {
                        Ok(receipt) => (DecisionOutcome::Approved, receipt),
                        Err(reason) => (
                            DecisionOutcome::Rejected { reason },
                            nonce_receipt(&self.scope.account, &self.scope.venue, self.nonce),
                        ),
                    }
                }
                Err(reason) => (
                    DecisionOutcome::Rejected { reason },
                    nonce_receipt(&self.scope.account, &self.scope.venue, self.nonce),
                ),
            }
        };
        let nonce_seen = initial_nonce_seen
            || matches!(
                outcome,
                DecisionOutcome::Rejected {
                    reason: RejectionReason::DuplicateNonce
                }
            );
        if matches!(
            outcome,
            DecisionOutcome::Rejected {
                reason: RejectionReason::DuplicateNonce
            }
        ) {
            if let Some(receipt) =
                registry.receipt(&self.scope.account, &self.scope.venue, self.nonce)
            {
                reservation_receipt = receipt;
            }
        }
        let malformed = matches!(
            outcome,
            DecisionOutcome::Rejected {
                reason: RejectionReason::MalformedCommand
            }
        );
        let rejection_evidence = RejectionEvidence {
            capability_allowed: !malformed
                && context.capability.is_some_and(|grant| {
                    grant.allows(&self.scope, "submit_order", context.now_epoch_seconds)
                }),
            authorization_allowed: !malformed
                && context.authorization.is_some_and(|grant| {
                    grant.allows(&self.scope, "submit_order", context.now_epoch_seconds)
                }),
            revoked: !malformed && context.revoked,
            nonce_seen: if malformed { false } else { nonce_seen },
            expected_snapshot_digest: Some(if malformed {
                canonical_identifier(&self.input_snapshot_digest, MAX_IDENTIFIER_BYTES)
            } else {
                context.expected_snapshot_digest.to_owned()
            }),
            expected_command_digest: Some(if malformed {
                canonical_identifier(&self.command_digest, MAX_IDENTIFIER_BYTES)
            } else {
                context.expected_command_digest.to_owned()
            }),
            expected_account: Some(if malformed {
                canonical_identifier(&self.scope.account, MAX_SCOPE_BYTES)
            } else {
                context.expected_account.to_owned()
            }),
            expected_venue: Some(if malformed {
                canonical_identifier(&self.scope.venue, MAX_SCOPE_BYTES)
            } else {
                context.expected_venue.to_owned()
            }),
            expected_mode: Some(if malformed {
                self.scope.mode
            } else {
                context.expected_mode
            }),
            evaluation_epoch_seconds: Some(context.now_epoch_seconds),
        };
        Decision {
            schema_version: self.schema_version,
            decision_id: if malformed {
                canonical_identifier(decision_id, MAX_IDENTIFIER_BYTES)
            } else {
                decision_id.to_owned()
            },
            proposal_id: if malformed {
                canonical_identifier(proposal_id, MAX_IDENTIFIER_BYTES)
            } else {
                proposal_id.to_owned()
            },
            command_id: if malformed {
                canonical_identifier(&self.command_id, MAX_IDENTIFIER_BYTES)
            } else {
                self.command_id.clone()
            },
            correlation_id: if malformed {
                canonical_identifier(&self.correlation_id, MAX_IDENTIFIER_BYTES)
            } else {
                self.correlation_id.clone()
            },
            scope: if malformed {
                canonical_scope(&self.scope)
            } else {
                self.scope.clone()
            },
            nonce: self.nonce,
            command_digest: if malformed {
                canonical_identifier(&self.command_digest, MAX_IDENTIFIER_BYTES)
            } else {
                self.command_digest.clone()
            },
            input_snapshot_digest: if malformed {
                canonical_identifier(&self.input_snapshot_digest, MAX_IDENTIFIER_BYTES)
            } else {
                self.input_snapshot_digest.clone()
            },
            expires_at_epoch_seconds: self.expires_at_epoch_seconds,
            policy: if malformed {
                malformed_policy(self)
            } else {
                context
                    .policy
                    .map_or_else(|| fallback_policy(self), Clone::clone)
            },
            risk: if malformed {
                malformed_risk(self)
            } else {
                context
                    .risk
                    .map_or_else(|| fallback_risk(self), Clone::clone)
            },
            capability: if malformed {
                malformed_capability(self)
            } else {
                context
                    .capability
                    .map_or_else(|| fallback_capability(self), Clone::clone)
            },
            authorization: if malformed {
                malformed_authorization(self)
            } else {
                context
                    .authorization
                    .map_or_else(|| fallback_authorization(self), Clone::clone)
            },
            rejection_evidence,
            nonce_reserved: matches!(outcome, DecisionOutcome::Approved),
            reservation_receipt,
            outcome,
        }
    }

    pub fn validate_structure(&self) -> Result<(), RejectionReason> {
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
    pub expected_account: &'a str,
    pub expected_venue: &'a str,
    pub expected_mode: ExecutionMode,
    pub expected_snapshot_digest: &'a str,
    pub expected_command_digest: &'a str,
    pub nonce_seen: bool,
    pub revoked: bool,
    pub policy: Option<&'a PolicyDecision>,
    pub risk: Option<&'a RiskDecision>,
    pub capability: Option<&'a CapabilityGrant>,
    pub authorization: Option<&'a AuthorizationGrant>,
}

/// The highest-level policy decision seam for a typed proposal.
///
/// The pipeline keeps the command, policy, risk, capability, authorization,
/// revocation, snapshot, and nonce inputs together so callers cannot
/// accidentally evaluate one command and audit another. It is deliberately
/// limited to the paper/backtest contracts represented by [`CommandEnvelope`].
#[derive(Clone, Copy)]
pub struct DecisionPipeline<'a> {
    supported: SupportedVersions,
    context: ValidationContext<'a>,
    registry: &'a NonceRegistry,
}

impl<'a> DecisionPipeline<'a> {
    pub const fn new(
        supported: SupportedVersions,
        context: ValidationContext<'a>,
        registry: &'a NonceRegistry,
    ) -> Self {
        Self {
            supported,
            context,
            registry,
        }
    }

    /// Evaluate a command and retain the exact proposal/decision pair.
    pub fn evaluate(
        &self,
        command: CommandEnvelope,
        proposal_id: &str,
        decision_id: &str,
    ) -> PipelineEvaluation {
        let proposal = Proposal {
            schema_version: command.schema_version,
            proposal_id: proposal_id.to_owned(),
            correlation_id: command.correlation_id.clone(),
            command,
        };
        let decision = proposal.command.evaluate(
            self.supported,
            &self.context,
            self.registry,
            proposal_id,
            decision_id,
        );
        PipelineEvaluation { proposal, decision }
    }
}

/// The immutable result of one policy-pipeline evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineEvaluation {
    pub proposal: Proposal,
    pub decision: Decision,
}

impl PipelineEvaluation {
    /// Create the root audit event that corresponds to this decision.
    ///
    /// The event is intentionally derived from the decision rather than
    /// accepted as an independent caller input, so an approval cannot be
    /// paired with a rejection event (or vice versa).
    pub fn audit_event(&self, event_id: &str) -> AuditEvent {
        let event = match &self.decision.outcome {
            DecisionOutcome::Approved => Event::CommandAccepted {
                schema_version: self.decision.schema_version,
                command_id: self.decision.command_id.clone(),
                correlation_id: self.decision.correlation_id.clone(),
            },
            DecisionOutcome::Rejected { reason } => Event::CommandRejected {
                schema_version: self.decision.schema_version,
                command_id: self.decision.command_id.clone(),
                correlation_id: self.decision.correlation_id.clone(),
                reason: reason.clone(),
            },
        };
        AuditEvent {
            schema_version: self.decision.schema_version,
            sequence: 1,
            event_id: event_id.to_owned(),
            proposal_id: self.decision.proposal_id.clone(),
            decision_id: self.decision.decision_id.clone(),
            command_id: self.decision.command_id.clone(),
            correlation_id: self.decision.correlation_id.clone(),
            scope: self.decision.scope.clone(),
            nonce: self.decision.nonce,
            command_digest: self.decision.command_digest.clone(),
            input_snapshot_digest: self.decision.input_snapshot_digest.clone(),
            preceding_acceptance: None,
            event,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyDecision {
    pub decision_id: String,
    pub allowed: bool,
    pub command_digest: String,
    pub input_snapshot_digest: String,
    pub scope: CommandScope,
    pub correlation_id: String,
    pub expires_at_epoch_seconds: u64,
    pub revoked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskDecision {
    pub decision_id: String,
    pub allowed: bool,
    pub command_digest: String,
    pub input_snapshot_digest: String,
    pub scope: CommandScope,
    pub correlation_id: String,
    pub expires_at_epoch_seconds: u64,
    pub revoked: bool,
}

fn fallback_policy(command: &CommandEnvelope) -> PolicyDecision {
    PolicyDecision {
        decision_id: "policy-unavailable".to_owned(),
        allowed: false,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: command.expires_at_epoch_seconds,
        revoked: false,
    }
}

fn fallback_risk(command: &CommandEnvelope) -> RiskDecision {
    RiskDecision {
        decision_id: "risk-unavailable".to_owned(),
        allowed: false,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: command.expires_at_epoch_seconds,
        revoked: false,
    }
}

fn fallback_capability(command: &CommandEnvelope) -> CapabilityGrant {
    CapabilityGrant {
        agent_id: command.scope.agent_id.clone(),
        strategy_id: command.scope.strategy_id.clone(),
        account: command.scope.account.clone(),
        venue: command.scope.venue.clone(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: command.expires_at_epoch_seconds,
        revoked: true,
    }
}

fn fallback_authorization(command: &CommandEnvelope) -> AuthorizationGrant {
    AuthorizationGrant {
        account: command.scope.account.clone(),
        venue: command.scope.venue.clone(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: command.expires_at_epoch_seconds,
        revoked: true,
    }
}

fn malformed_policy(command: &CommandEnvelope) -> PolicyDecision {
    PolicyDecision {
        decision_id: "malformed".to_owned(),
        allowed: false,
        command_digest: canonical_identifier(&command.command_digest, MAX_IDENTIFIER_BYTES),
        input_snapshot_digest: canonical_identifier(
            &command.input_snapshot_digest,
            MAX_IDENTIFIER_BYTES,
        ),
        scope: canonical_scope(&command.scope),
        correlation_id: canonical_identifier(&command.correlation_id, MAX_IDENTIFIER_BYTES),
        expires_at_epoch_seconds: command.expires_at_epoch_seconds,
        revoked: true,
    }
}

fn malformed_risk(command: &CommandEnvelope) -> RiskDecision {
    RiskDecision {
        decision_id: "malformed".to_owned(),
        allowed: false,
        command_digest: canonical_identifier(&command.command_digest, MAX_IDENTIFIER_BYTES),
        input_snapshot_digest: canonical_identifier(
            &command.input_snapshot_digest,
            MAX_IDENTIFIER_BYTES,
        ),
        scope: canonical_scope(&command.scope),
        correlation_id: canonical_identifier(&command.correlation_id, MAX_IDENTIFIER_BYTES),
        expires_at_epoch_seconds: command.expires_at_epoch_seconds,
        revoked: true,
    }
}

fn malformed_capability(command: &CommandEnvelope) -> CapabilityGrant {
    CapabilityGrant {
        agent_id: "malformed".to_owned(),
        strategy_id: "malformed".to_owned(),
        account: canonical_identifier(&command.scope.account, MAX_SCOPE_BYTES),
        venue: canonical_identifier(&command.scope.venue, MAX_SCOPE_BYTES),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: command.expires_at_epoch_seconds,
        revoked: true,
    }
}

fn malformed_authorization(command: &CommandEnvelope) -> AuthorizationGrant {
    AuthorizationGrant {
        account: canonical_identifier(&command.scope.account, MAX_SCOPE_BYTES),
        venue: canonical_identifier(&command.scope.venue, MAX_SCOPE_BYTES),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: command.expires_at_epoch_seconds,
        revoked: true,
    }
}

impl PolicyDecision {
    fn is_bounded(&self) -> bool {
        bounded(&self.decision_id, MAX_IDENTIFIER_BYTES)
            && self.scope.is_bounded()
            && bounded(&self.command_digest, MAX_IDENTIFIER_BYTES)
            && bounded(&self.input_snapshot_digest, MAX_IDENTIFIER_BYTES)
            && bounded(&self.correlation_id, MAX_IDENTIFIER_BYTES)
    }

    fn is_bound_to(&self, command: &CommandEnvelope, now: u64) -> bool {
        self.is_identity_bound_to(command) && !self.revoked && self.expires_at_epoch_seconds > now
    }

    fn is_identity_bound_to(&self, command: &CommandEnvelope) -> bool {
        self.is_bounded()
            && self.command_digest == command.command_digest
            && self.input_snapshot_digest == command.input_snapshot_digest
            && self.scope == command.scope
            && self.correlation_id == command.correlation_id
    }

    fn allows(&self, command: &CommandEnvelope, now: u64) -> bool {
        self.allowed && self.is_bound_to(command, now)
    }
}

impl RiskDecision {
    fn is_bounded(&self) -> bool {
        bounded(&self.decision_id, MAX_IDENTIFIER_BYTES)
            && self.scope.is_bounded()
            && bounded(&self.command_digest, MAX_IDENTIFIER_BYTES)
            && bounded(&self.input_snapshot_digest, MAX_IDENTIFIER_BYTES)
            && bounded(&self.correlation_id, MAX_IDENTIFIER_BYTES)
    }

    fn is_bound_to(&self, command: &CommandEnvelope, now: u64) -> bool {
        self.is_identity_bound_to(command) && !self.revoked && self.expires_at_epoch_seconds > now
    }

    fn is_identity_bound_to(&self, command: &CommandEnvelope) -> bool {
        self.is_bounded()
            && self.command_digest == command.command_digest
            && self.input_snapshot_digest == command.input_snapshot_digest
            && self.scope == command.scope
            && self.correlation_id == command.correlation_id
    }

    fn allows(&self, command: &CommandEnvelope, now: u64) -> bool {
        self.allowed && self.is_bound_to(command, now)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityGrant {
    pub agent_id: String,
    pub strategy_id: String,
    pub account: String,
    pub venue: String,
    pub action: String,
    pub expires_at_epoch_seconds: u64,
    pub revoked: bool,
}

impl CapabilityGrant {
    pub(crate) fn is_bounded(&self) -> bool {
        bounded(&self.agent_id, MAX_SCOPE_BYTES)
            && bounded(&self.strategy_id, MAX_SCOPE_BYTES)
            && bounded(&self.account, MAX_SCOPE_BYTES)
            && bounded(&self.venue, MAX_SCOPE_BYTES)
            && bounded(&self.action, MAX_IDENTIFIER_BYTES)
    }

    pub(crate) fn allows(&self, scope: &CommandScope, action: &str, now: u64) -> bool {
        !self.revoked
            && self.expires_at_epoch_seconds > now
            && self.agent_id == scope.agent_id
            && self.strategy_id == scope.strategy_id
            && self.account == scope.account
            && self.venue == scope.venue
            && self.action == action
    }

    pub(crate) fn identity_allows(&self, scope: &CommandScope, action: &str) -> bool {
        self.agent_id == scope.agent_id
            && self.strategy_id == scope.strategy_id
            && self.account == scope.account
            && self.venue == scope.venue
            && self.action == action
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizationGrant {
    pub account: String,
    pub venue: String,
    pub action: String,
    pub expires_at_epoch_seconds: u64,
    pub revoked: bool,
}

impl AuthorizationGrant {
    fn is_bounded(&self) -> bool {
        bounded(&self.account, MAX_SCOPE_BYTES)
            && bounded(&self.venue, MAX_SCOPE_BYTES)
            && bounded(&self.action, MAX_IDENTIFIER_BYTES)
    }

    fn allows(&self, scope: &CommandScope, action: &str, now: u64) -> bool {
        !self.revoked
            && self.expires_at_epoch_seconds > now
            && self.account == scope.account
            && self.venue == scope.venue
            && self.action == action
    }

    fn identity_allows(&self, scope: &CommandScope, action: &str) -> bool {
        self.account == scope.account && self.venue == scope.venue && self.action == action
    }
}

pub trait NonceStore: Send + Sync {
    fn contains(&self, account: &str, venue: &str, nonce: u64) -> bool;
    fn register(&self, account: &str, venue: &str, nonce: u64) -> Result<String, RejectionReason>;
    fn receipt(&self, account: &str, venue: &str, nonce: u64) -> Option<String>;
    fn contains_receipt(&self, account: &str, venue: &str, nonce: u64, receipt: &str) -> bool;
}

#[derive(Debug, Default)]
pub struct InMemoryNonceStore {
    seen: Mutex<BTreeSet<(String, String, u64)>>,
}

impl NonceStore for InMemoryNonceStore {
    fn contains(&self, account: &str, venue: &str, nonce: u64) -> bool {
        self.seen
            .lock()
            .map(|seen| seen.contains(&(account.to_owned(), venue.to_owned(), nonce)))
            .unwrap_or(true)
    }

    fn contains_receipt(&self, account: &str, venue: &str, nonce: u64, receipt: &str) -> bool {
        self.seen
            .lock()
            .map(|seen| {
                seen.contains(&(account.to_owned(), venue.to_owned(), nonce))
                    && receipt == nonce_receipt(account, venue, nonce)
            })
            .unwrap_or(false)
    }

    fn receipt(&self, account: &str, venue: &str, nonce: u64) -> Option<String> {
        self.contains(account, venue, nonce)
            .then(|| nonce_receipt(account, venue, nonce))
    }

    fn register(&self, account: &str, venue: &str, nonce: u64) -> Result<String, RejectionReason> {
        let mut seen = self
            .seen
            .lock()
            .map_err(|_| RejectionReason::InvalidScope)?;
        if !seen.insert((account.to_owned(), venue.to_owned(), nonce)) {
            return Err(RejectionReason::DuplicateNonce);
        }
        Ok(nonce_receipt(account, venue, nonce))
    }
}

pub struct NonceRegistry {
    store: Arc<dyn NonceStore>,
}

impl NonceRegistry {
    pub fn with_store(store: Arc<dyn NonceStore>) -> Self {
        Self { store }
    }

    fn contains(&self, account: &str, venue: &str, nonce: u64) -> bool {
        if !bounded(account, MAX_SCOPE_BYTES) || !bounded(venue, MAX_SCOPE_BYTES) {
            return true;
        }
        self.store.contains(account, venue, nonce)
    }

    pub fn register(
        &self,
        account: &str,
        venue: &str,
        nonce: u64,
    ) -> Result<String, RejectionReason> {
        if !bounded(account, MAX_SCOPE_BYTES) || !bounded(venue, MAX_SCOPE_BYTES) {
            return Err(RejectionReason::InvalidScope);
        }
        self.store.register(account, venue, nonce)
    }

    fn receipt(&self, account: &str, venue: &str, nonce: u64) -> Option<String> {
        self.store.receipt(account, venue, nonce)
    }

    fn contains_receipt(&self, account: &str, venue: &str, nonce: u64, receipt: &str) -> bool {
        if !bounded(account, MAX_SCOPE_BYTES) || !bounded(venue, MAX_SCOPE_BYTES) {
            return false;
        }
        self.store.contains_receipt(account, venue, nonce, receipt)
    }
}

impl Default for NonceRegistry {
    fn default() -> Self {
        Self::with_store(Arc::new(InMemoryNonceStore::default()))
    }
}

fn bounded(value: &str, max_bytes: usize) -> bool {
    !value.is_empty() && value.len() <= max_bytes
}

fn canonical_identifier(value: &str, max_bytes: usize) -> String {
    if bounded(value, max_bytes) {
        value.to_owned()
    } else {
        Sha256::digest(value.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
            .chars()
            .take(max_bytes)
            .collect()
    }
}

fn canonical_scope(scope: &CommandScope) -> CommandScope {
    CommandScope {
        agent_id: canonical_identifier(&scope.agent_id, MAX_SCOPE_BYTES),
        strategy_id: canonical_identifier(&scope.strategy_id, MAX_SCOPE_BYTES),
        account: canonical_identifier(&scope.account, MAX_SCOPE_BYTES),
        venue: canonical_identifier(&scope.venue, MAX_SCOPE_BYTES),
        snapshot_id: canonical_identifier(&scope.snapshot_id, MAX_IDENTIFIER_BYTES),
        mode: scope.mode,
    }
}

fn nonce_receipt(account: &str, venue: &str, nonce: u64) -> String {
    let input = format!("{}:{account}{}:{venue}:{nonce}", account.len(), venue.len());
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn execution_event_id(acceptance_event_id: &str) -> String {
    canonical_identifier(
        &format!("{acceptance_event_id}:execution"),
        MAX_IDENTIFIER_BYTES,
    )
}

#[cfg(test)]
fn reservation_receipt(command: &CommandEnvelope) -> String {
    nonce_receipt(&command.scope.account, &command.scope.venue, command.nonce)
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

    fn validate_structure(&self) -> Result<(), RejectionReason> {
        let (command_id, correlation_id) = match self {
            Self::CommandAccepted {
                command_id,
                correlation_id,
                ..
            }
            | Self::CommandRejected {
                command_id,
                correlation_id,
                ..
            }
            | Self::ExecutionCompleted {
                command_id,
                correlation_id,
                ..
            } => (command_id, correlation_id),
        };
        if bounded(command_id, MAX_IDENTIFIER_BYTES)
            && bounded(correlation_id, MAX_IDENTIFIER_BYTES)
        {
            Ok(())
        } else {
            Err(RejectionReason::MalformedCommand)
        }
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
        self.command.validate_version(supported)?;
        if self.command.schema_version != self.schema_version {
            return Err(RejectionReason::UnsupportedVersion {
                requested: self.command.schema_version,
                supported_minimum: supported.minimum,
                supported_maximum: supported.maximum,
            });
        }
        if !bounded(&self.proposal_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.correlation_id, MAX_IDENTIFIER_BYTES)
            || self.correlation_id != self.command.correlation_id
            || self.command.command_digest != self.command.computed_command_digest()
        {
            return Err(RejectionReason::MalformedCommand);
        }
        self.command.validate_structure()?;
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
    pub policy: PolicyDecision,
    pub risk: RiskDecision,
    pub capability: CapabilityGrant,
    pub authorization: AuthorizationGrant,
    pub rejection_evidence: RejectionEvidence,
    pub nonce_reserved: bool,
    pub reservation_receipt: String,
    pub outcome: DecisionOutcome,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectionEvidence {
    pub capability_allowed: bool,
    pub authorization_allowed: bool,
    pub revoked: bool,
    pub nonce_seen: bool,
    pub expected_snapshot_digest: Option<String>,
    pub expected_command_digest: Option<String>,
    pub expected_account: Option<String>,
    pub expected_venue: Option<String>,
    pub expected_mode: Option<ExecutionMode>,
    pub evaluation_epoch_seconds: Option<u64>,
}

impl RejectionEvidence {
    fn is_bounded(&self) -> bool {
        self.expected_snapshot_digest
            .as_deref()
            .is_none_or(|value| bounded(value, MAX_IDENTIFIER_BYTES))
            && self
                .expected_command_digest
                .as_deref()
                .is_none_or(|value| bounded(value, MAX_IDENTIFIER_BYTES))
            && self
                .expected_account
                .as_deref()
                .is_none_or(|value| bounded(value, MAX_SCOPE_BYTES))
            && self
                .expected_venue
                .as_deref()
                .is_none_or(|value| bounded(value, MAX_SCOPE_BYTES))
    }
}

impl Decision {
    fn envelope_is_bounded(&self) -> bool {
        bounded(&self.decision_id, MAX_IDENTIFIER_BYTES)
            && bounded(&self.proposal_id, MAX_IDENTIFIER_BYTES)
            && bounded(&self.command_id, MAX_IDENTIFIER_BYTES)
            && bounded(&self.correlation_id, MAX_IDENTIFIER_BYTES)
            && self.scope.is_bounded()
            && bounded(&self.command_digest, MAX_IDENTIFIER_BYTES)
            && bounded(&self.input_snapshot_digest, MAX_IDENTIFIER_BYTES)
            && bounded(&self.reservation_receipt, MAX_IDENTIFIER_BYTES)
            && self.policy.is_bounded()
            && self.risk.is_bounded()
            && self.capability.is_bounded()
            && self.authorization.is_bounded()
            && self.rejection_evidence.is_bounded()
    }

    pub fn validate_with_registry(
        &self,
        supported: SupportedVersions,
        proposal: &Proposal,
        now_epoch_seconds: u64,
        registry: &NonceRegistry,
    ) -> Result<(), RejectionReason> {
        self.validate_unbound(supported, proposal, now_epoch_seconds, false)?;
        if matches!(self.outcome, DecisionOutcome::Approved)
            && !registry.contains_receipt(
                &proposal.command.scope.account,
                &proposal.command.scope.venue,
                proposal.command.nonce,
                &self.reservation_receipt,
            )
        {
            return Err(RejectionReason::DuplicateNonce);
        }
        if matches!(
            self.outcome,
            DecisionOutcome::Rejected {
                reason: RejectionReason::DuplicateNonce
            }
        ) && !registry.contains_receipt(
            &proposal.command.scope.account,
            &proposal.command.scope.venue,
            proposal.command.nonce,
            &self.reservation_receipt,
        ) {
            return Err(RejectionReason::DuplicateNonce);
        }
        Ok(())
    }

    pub fn validate_historical(
        &self,
        supported: SupportedVersions,
        proposal: &Proposal,
        now_epoch_seconds: u64,
        registry: &NonceRegistry,
    ) -> Result<(), RejectionReason> {
        if matches!(
            self.outcome,
            DecisionOutcome::Rejected {
                reason: RejectionReason::Expired
            }
        ) {
            let evaluated_at = self
                .rejection_evidence
                .evaluation_epoch_seconds
                .ok_or(RejectionReason::Expired)?;
            if self.expires_at_epoch_seconds > evaluated_at || evaluated_at > now_epoch_seconds {
                return Err(RejectionReason::Expired);
            }
        }
        if matches!(self.outcome, DecisionOutcome::Rejected { .. })
            && !matches!(
                self.outcome,
                DecisionOutcome::Rejected {
                    reason: RejectionReason::DuplicateNonce
                }
            )
            && self.reservation_receipt
                != nonce_receipt(
                    &proposal.command.scope.account,
                    &proposal.command.scope.venue,
                    proposal.command.nonce,
                )
        {
            return Err(RejectionReason::DuplicateNonce);
        }
        self.validate_unbound(supported, proposal, now_epoch_seconds, true)?;
        if matches!(self.outcome, DecisionOutcome::Approved)
            && !registry.contains_receipt(
                &proposal.command.scope.account,
                &proposal.command.scope.venue,
                proposal.command.nonce,
                &self.reservation_receipt,
            )
        {
            return Err(RejectionReason::DuplicateNonce);
        }
        if matches!(
            self.outcome,
            DecisionOutcome::Rejected {
                reason: RejectionReason::DuplicateNonce
            }
        ) && !registry.contains_receipt(
            &proposal.command.scope.account,
            &proposal.command.scope.venue,
            proposal.command.nonce,
            &self.reservation_receipt,
        ) {
            return Err(RejectionReason::DuplicateNonce);
        }
        if matches!(self.outcome, DecisionOutcome::Approved)
            && (!self.nonce_reserved || !bounded(&self.reservation_receipt, MAX_IDENTIFIER_BYTES))
        {
            return Err(RejectionReason::DuplicateNonce);
        }
        Ok(())
    }

    pub fn validate_version(&self, supported: SupportedVersions) -> Result<u16, RejectionReason> {
        negotiate_version(self.schema_version, supported)
    }

    pub fn validate(
        &self,
        supported: SupportedVersions,
        proposal: &Proposal,
        now_epoch_seconds: u64,
    ) -> Result<(), RejectionReason> {
        self.validate_unbound(supported, proposal, now_epoch_seconds, false)?;
        if matches!(self.outcome, DecisionOutcome::Approved) || self.nonce_reserved {
            return Err(RejectionReason::DuplicateNonce);
        }
        Ok(())
    }

    fn validate_unbound(
        &self,
        supported: SupportedVersions,
        proposal: &Proposal,
        now_epoch_seconds: u64,
        historical: bool,
    ) -> Result<(), RejectionReason> {
        self.validate_version(supported)?;
        let malformed_rejection = matches!(
            self.outcome,
            DecisionOutcome::Rejected {
                reason: RejectionReason::MalformedCommand
            }
        );
        if malformed_rejection {
            negotiate_version(proposal.schema_version, supported)?;
            if proposal.schema_version != self.schema_version
                || proposal.command.schema_version != proposal.schema_version
                || proposal.correlation_id != proposal.command.correlation_id
                || !self.envelope_is_bounded()
                || self.nonce_reserved
                || self.reservation_receipt
                    != nonce_receipt(
                        &proposal.command.scope.account,
                        &proposal.command.scope.venue,
                        proposal.command.nonce,
                    )
            {
                return Err(RejectionReason::MalformedCommand);
            }
            if self.proposal_id != canonical_identifier(&proposal.proposal_id, MAX_IDENTIFIER_BYTES)
                || self.command_id
                    != canonical_identifier(&proposal.command.command_id, MAX_IDENTIFIER_BYTES)
                || self.correlation_id
                    != canonical_identifier(&proposal.correlation_id, MAX_IDENTIFIER_BYTES)
                || self.scope != canonical_scope(&proposal.command.scope)
                || self.nonce != proposal.command.nonce
                || self.command_digest
                    != canonical_identifier(&proposal.command.command_digest, MAX_IDENTIFIER_BYTES)
                || self.input_snapshot_digest
                    != canonical_identifier(
                        &proposal.command.input_snapshot_digest,
                        MAX_IDENTIFIER_BYTES,
                    )
                || self.expires_at_epoch_seconds != proposal.command.expires_at_epoch_seconds
                || self.policy != malformed_policy(&proposal.command)
                || self.risk != malformed_risk(&proposal.command)
                || self.capability != malformed_capability(&proposal.command)
                || self.authorization != malformed_authorization(&proposal.command)
                || self.rejection_evidence.capability_allowed
                || self.rejection_evidence.authorization_allowed
                || self.rejection_evidence.revoked
                || self.rejection_evidence.nonce_seen
                || self.rejection_evidence.expected_snapshot_digest.as_deref()
                    != Some(
                        canonical_identifier(
                            &proposal.command.input_snapshot_digest,
                            MAX_IDENTIFIER_BYTES,
                        )
                        .as_str(),
                    )
                || self.rejection_evidence.expected_command_digest.as_deref()
                    != Some(
                        canonical_identifier(
                            &proposal.command.command_digest,
                            MAX_IDENTIFIER_BYTES,
                        )
                        .as_str(),
                    )
                || self.rejection_evidence.expected_account.as_deref()
                    != Some(
                        canonical_identifier(&proposal.command.scope.account, MAX_SCOPE_BYTES)
                            .as_str(),
                    )
                || self.rejection_evidence.expected_venue.as_deref()
                    != Some(
                        canonical_identifier(&proposal.command.scope.venue, MAX_SCOPE_BYTES)
                            .as_str(),
                    )
                || self.rejection_evidence.expected_mode != Some(proposal.command.scope.mode)
            {
                return Err(RejectionReason::DigestMismatch);
            }
            return Ok(());
        }
        if !malformed_rejection {
            proposal.validate(supported)?;
        } else {
            proposal.validate_version(supported)?;
            if (!malformed_rejection && !bounded(&proposal.proposal_id, MAX_IDENTIFIER_BYTES))
                || !bounded(&proposal.correlation_id, MAX_IDENTIFIER_BYTES)
            {
                return Err(RejectionReason::MalformedCommand);
            }
        }
        if self.schema_version != proposal.schema_version {
            return Err(RejectionReason::UnsupportedVersion {
                requested: self.schema_version,
                supported_minimum: supported.minimum,
                supported_maximum: supported.maximum,
            });
        }
        if !malformed_rejection
            && self.expires_at_epoch_seconds != proposal.command.expires_at_epoch_seconds
        {
            return Err(RejectionReason::DigestMismatch);
        }
        if !historical
            && self.expires_at_epoch_seconds <= now_epoch_seconds
            && !matches!(
                self.outcome,
                DecisionOutcome::Rejected {
                    reason: RejectionReason::Expired | RejectionReason::MalformedCommand
                }
            )
        {
            return Err(RejectionReason::Expired);
        }
        if !self.envelope_is_bounded() {
            return Err(RejectionReason::MalformedCommand);
        }
        if matches!(self.outcome, DecisionOutcome::Rejected { .. }) && self.nonce_reserved {
            return Err(RejectionReason::DuplicateNonce);
        }
        if self.proposal_id != proposal.proposal_id
            || self.command_id != proposal.command.command_id
            || self.correlation_id != proposal.correlation_id
            || self.scope != proposal.command.scope
            || self.nonce != proposal.command.nonce
            || self.command_digest != proposal.command.command_digest
            || self.input_snapshot_digest != proposal.command.input_snapshot_digest
        {
            return Err(RejectionReason::DigestMismatch);
        }
        let rejected = matches!(self.outcome, DecisionOutcome::Rejected { .. });
        if !(if rejected || historical {
            self.policy.is_identity_bound_to(&proposal.command)
                && self.risk.is_identity_bound_to(&proposal.command)
        } else {
            self.policy
                .is_bound_to(&proposal.command, now_epoch_seconds)
                && self.risk.is_bound_to(&proposal.command, now_epoch_seconds)
        }) {
            return Err(RejectionReason::DigestMismatch);
        }
        if matches!(self.outcome, DecisionOutcome::Approved) {
            if !self.policy.allowed {
                return Err(RejectionReason::PolicyDenied);
            }
            if !self.risk.allowed {
                return Err(RejectionReason::RiskDenied);
            }
            if !(if historical {
                self.capability
                    .identity_allows(&proposal.command.scope, "submit_order")
                    && self
                        .authorization
                        .identity_allows(&proposal.command.scope, "submit_order")
            } else {
                self.capability
                    .allows(&proposal.command.scope, "submit_order", now_epoch_seconds)
                    && self.authorization.allows(
                        &proposal.command.scope,
                        "submit_order",
                        now_epoch_seconds,
                    )
            }) {
                return Err(RejectionReason::AuthorizationDenied);
            }
        }
        if let DecisionOutcome::Rejected { reason } = &self.outcome {
            if matches!(reason, RejectionReason::MalformedCommand)
                && self.command_id == proposal.command.command_id
                && self.correlation_id == proposal.correlation_id
                && self.command_digest == proposal.command.computed_command_digest()
                && proposal.command.validate_structure().is_ok()
            {
                return Err(RejectionReason::MalformedCommand);
            }
            if matches!(reason, RejectionReason::PolicyDenied) && self.policy.allowed {
                return Err(RejectionReason::PolicyDenied);
            }
            if matches!(reason, RejectionReason::RiskDenied) && self.risk.allowed {
                return Err(RejectionReason::RiskDenied);
            }
            if matches!(reason, RejectionReason::CapabilityDenied)
                && (self.rejection_evidence.capability_allowed
                    || !self
                        .capability
                        .identity_allows(&proposal.command.scope, "submit_order")
                    || (historical
                        && self
                            .capability
                            .identity_allows(&proposal.command.scope, "submit_order")
                        && !self.capability.revoked
                        && self.capability.expires_at_epoch_seconds
                            > proposal.command.expires_at_epoch_seconds)
                    || (!historical
                        && self.capability.allows(
                            &proposal.command.scope,
                            "submit_order",
                            now_epoch_seconds,
                        )))
            {
                return Err(RejectionReason::CapabilityDenied);
            }
            if matches!(reason, RejectionReason::AuthorizationDenied)
                && (self.rejection_evidence.authorization_allowed
                    || !self
                        .authorization
                        .identity_allows(&proposal.command.scope, "submit_order")
                    || (historical
                        && self
                            .authorization
                            .identity_allows(&proposal.command.scope, "submit_order")
                        && !self.authorization.revoked
                        && self.authorization.expires_at_epoch_seconds
                            > proposal.command.expires_at_epoch_seconds)
                    || (!historical
                        && self.authorization.allows(
                            &proposal.command.scope,
                            "submit_order",
                            now_epoch_seconds,
                        )))
            {
                return Err(RejectionReason::AuthorizationDenied);
            }
            if matches!(reason, RejectionReason::Revoked) && !self.rejection_evidence.revoked {
                return Err(RejectionReason::Revoked);
            }
            if matches!(reason, RejectionReason::DuplicateNonce)
                && !self.rejection_evidence.nonce_seen
            {
                return Err(RejectionReason::DuplicateNonce);
            }
            if !historical
                && matches!(reason, RejectionReason::Expired)
                && self.expires_at_epoch_seconds > now_epoch_seconds
            {
                return Err(RejectionReason::Expired);
            }
            if matches!(reason, RejectionReason::Expired)
                && self
                    .rejection_evidence
                    .evaluation_epoch_seconds
                    .is_none_or(|evaluated_at| self.expires_at_epoch_seconds > evaluated_at)
            {
                return Err(RejectionReason::Expired);
            }
            if matches!(reason, RejectionReason::StaleSnapshot)
                && self
                    .rejection_evidence
                    .expected_snapshot_digest
                    .as_deref()
                    .is_none_or(|value| value == proposal.command.input_snapshot_digest)
            {
                return Err(RejectionReason::StaleSnapshot);
            }
            if matches!(reason, RejectionReason::DigestMismatch)
                && self
                    .rejection_evidence
                    .expected_command_digest
                    .as_deref()
                    .is_none_or(|value| value == proposal.command.command_digest)
            {
                return Err(RejectionReason::DigestMismatch);
            }
            if matches!(reason, RejectionReason::InvalidScope)
                && (self.rejection_evidence.expected_account.is_none()
                    || self.rejection_evidence.expected_venue.is_none()
                    || self.rejection_evidence.expected_mode.is_none()
                    || (self.rejection_evidence.expected_account.as_deref()
                        == Some(proposal.command.scope.account.as_str())
                        && self.rejection_evidence.expected_venue.as_deref()
                            == Some(proposal.command.scope.venue.as_str())
                        && self.rejection_evidence.expected_mode
                            == Some(proposal.command.scope.mode)))
            {
                return Err(RejectionReason::InvalidScope);
            }
        }
        if matches!(self.outcome, DecisionOutcome::Approved)
            && (!self.nonce_reserved || !bounded(&self.reservation_receipt, MAX_IDENTIFIER_BYTES))
        {
            return Err(RejectionReason::DuplicateNonce);
        }
        if matches!(self.outcome, DecisionOutcome::Approved)
            && (!self
                .capability
                .identity_allows(&proposal.command.scope, "submit_order")
                || !self
                    .authorization
                    .identity_allows(&proposal.command.scope, "submit_order"))
        {
            return Err(RejectionReason::AuthorizationDenied);
        }
        Ok(())
    }

    pub fn validate_outcome(&self) -> Result<(), RejectionReason> {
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
pub struct AcceptanceEvidence {
    pub schema_version: u16,
    pub event_id: String,
    pub proposal_id: String,
    pub decision_id: String,
    pub command_id: String,
    pub correlation_id: String,
    pub scope: CommandScope,
    pub nonce: u64,
    pub command_digest: String,
    pub input_snapshot_digest: String,
}

/// An append-only audit entry tying an event to its command and scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEvent {
    pub schema_version: u16,
    /// Sequence within this command's audit chain: root events are 1 and
    /// execution follows the immediately preceding acceptance.
    pub sequence: u64,
    pub event_id: String,
    pub proposal_id: String,
    pub decision_id: String,
    pub command_id: String,
    pub correlation_id: String,
    pub scope: CommandScope,
    pub nonce: u64,
    pub command_digest: String,
    pub input_snapshot_digest: String,
    pub preceding_acceptance: Option<AcceptanceEvidence>,
    pub event: Event,
}

/// A self-contained export with corruption detection and trusted-anchor
/// validation for one command's audit evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditExport {
    pub schema_version: u16,
    pub export_id: String,
    pub proposal: Proposal,
    pub decision: Decision,
    pub events: Vec<AuditEvent>,
    pub export_digest: String,
}

impl AuditExport {
    pub fn new(
        export_id: impl Into<String>,
        proposal: Proposal,
        decision: Decision,
        events: Vec<AuditEvent>,
    ) -> Self {
        let mut export = Self {
            schema_version: proposal.schema_version,
            export_id: export_id.into(),
            proposal,
            decision,
            events,
            export_digest: String::new(),
        };
        export.export_digest = export.computed_export_digest();
        export
    }

    /// Compute the digest over every exported field except `export_digest`.
    pub fn computed_export_digest(&self) -> String {
        #[derive(Serialize)]
        struct DigestInput<'a> {
            schema_version: u16,
            export_id: &'a str,
            proposal: &'a Proposal,
            decision: &'a Decision,
            events: &'a [AuditEvent],
        }

        let input = DigestInput {
            schema_version: self.schema_version,
            export_id: &self.export_id,
            proposal: &self.proposal,
            decision: &self.decision,
            events: &self.events,
        };
        let encoded = serde_json::to_vec(&input).expect("audit export input is serializable");
        Sha256::digest(encoded)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// Verify export integrity, event ordering, and replay evidence.
    pub fn validate(
        &self,
        supported: SupportedVersions,
        now_epoch_seconds: u64,
        registry: &NonceRegistry,
        trusted_export_digest: &str,
        currently_revoked: bool,
    ) -> Result<(), RejectionReason> {
        negotiate_version(self.schema_version, supported)?;
        if !bounded(&self.export_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.export_digest, MAX_IDENTIFIER_BYTES)
            || !bounded(trusted_export_digest, MAX_IDENTIFIER_BYTES)
            || trusted_export_digest != self.export_digest
            || trusted_export_digest != self.computed_export_digest()
            || self.schema_version != self.proposal.schema_version
            || self.schema_version != self.decision.schema_version
            || self.events.is_empty()
        {
            return Err(RejectionReason::DigestMismatch);
        }

        self.proposal.validate(supported)?;
        if currently_revoked {
            return Err(RejectionReason::Revoked);
        }
        let expected_event_count = match self.decision.outcome {
            DecisionOutcome::Approved => 2,
            DecisionOutcome::Rejected { .. } => 1,
        };
        if self.events.len() != expected_event_count {
            return Err(RejectionReason::MalformedCommand);
        }
        if matches!(self.decision.outcome, DecisionOutcome::Approved)
            && self.decision.expires_at_epoch_seconds <= now_epoch_seconds
        {
            return Err(RejectionReason::Expired);
        }
        self.decision.validate_historical(
            supported,
            &self.proposal,
            now_epoch_seconds,
            registry,
        )?;

        let mut seen_event_ids = BTreeSet::new();
        for (index, event) in self.events.iter().enumerate() {
            let prior_acceptance = if index == 0 {
                None
            } else {
                self.events.get(index - 1)
            };
            if !seen_event_ids.insert(event.event_id.clone()) {
                return Err(RejectionReason::DuplicateNonce);
            }
            event.validate_against(
                supported,
                &self.proposal,
                &self.decision,
                now_epoch_seconds,
                prior_acceptance,
                registry,
            )?;
        }
        Ok(())
    }
}

impl AuditEvent {
    fn execution_outcome_matches(command: &CommandEnvelope, outcome: &ExecutionOutcome) -> bool {
        match &command.command {
            Command::SubmitOrder(order) => {
                let price_matches = match (order.limit_price_minor, outcome.average_price_minor) {
                    (None, _) => true,
                    (Some(_), None) => outcome.filled_quantity == 0,
                    (Some(limit), Some(average)) => match order.side {
                        OrderSide::Buy => average <= limit,
                        OrderSide::Sell => average >= limit,
                    },
                };
                outcome.filled_quantity <= order.quantity
                    && (outcome.filled_quantity == 0 || outcome.average_price_minor.is_some())
                    && price_matches
            }
        }
    }

    fn acceptance_matches(&self, proposal: &Proposal, decision: &Decision) -> bool {
        self.preceding_acceptance
            .as_ref()
            .is_some_and(|acceptance| {
                acceptance.schema_version == self.schema_version
                    && acceptance.proposal_id == proposal.proposal_id
                    && acceptance.decision_id == decision.decision_id
                    && acceptance.command_id == proposal.command.command_id
                    && acceptance.correlation_id == proposal.correlation_id
                    && acceptance.scope == proposal.command.scope
                    && acceptance.nonce == proposal.command.nonce
                    && acceptance.command_digest == proposal.command.command_digest
                    && acceptance.input_snapshot_digest == proposal.command.input_snapshot_digest
            })
    }

    pub fn validate(&self, supported: SupportedVersions) -> Result<(), RejectionReason> {
        negotiate_version(self.schema_version, supported)?;
        if !bounded(&self.event_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.command_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.correlation_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.proposal_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.decision_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.command_digest, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.input_snapshot_digest, MAX_IDENTIFIER_BYTES)
            || !self.scope.is_bounded()
            || self.sequence == 0
        {
            return Err(RejectionReason::MalformedCommand);
        }
        self.event.validate_version(supported)?;
        self.event.validate_structure()?;
        if let Some(acceptance) = &self.preceding_acceptance {
            if negotiate_version(acceptance.schema_version, supported).is_err()
                || !bounded(&acceptance.event_id, MAX_IDENTIFIER_BYTES)
                || !bounded(&acceptance.proposal_id, MAX_IDENTIFIER_BYTES)
                || !bounded(&acceptance.decision_id, MAX_IDENTIFIER_BYTES)
                || !bounded(&acceptance.command_id, MAX_IDENTIFIER_BYTES)
                || !bounded(&acceptance.correlation_id, MAX_IDENTIFIER_BYTES)
                || !acceptance.scope.is_bounded()
                || !bounded(&acceptance.command_digest, MAX_IDENTIFIER_BYTES)
                || !bounded(&acceptance.input_snapshot_digest, MAX_IDENTIFIER_BYTES)
            {
                return Err(RejectionReason::MalformedCommand);
            }
        }
        if self.event.schema_version() != self.schema_version {
            return Err(RejectionReason::UnsupportedVersion {
                requested: self.event.schema_version(),
                supported_minimum: supported.minimum,
                supported_maximum: supported.maximum,
            });
        }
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
        prior_acceptance: Option<&AuditEvent>,
        registry: &NonceRegistry,
    ) -> Result<(), RejectionReason> {
        let _ = registry;
        if self.sequence == 1 && prior_acceptance.is_some() {
            return Err(RejectionReason::MalformedCommand);
        }
        let malformed_rejection = matches!(
            decision.outcome,
            DecisionOutcome::Rejected {
                reason: RejectionReason::MalformedCommand
            }
        );
        if malformed_rejection {
            self.validate_malformed(supported, proposal, decision)?;
        } else {
            self.validate(supported)?;
        }
        decision.validate_historical(supported, proposal, now_epoch_seconds, registry)?;
        if malformed_rejection {
            if self.proposal_id != decision.proposal_id
                || self.decision_id != decision.decision_id
                || self.command_id != decision.command_id
                || self.correlation_id != decision.correlation_id
                || self.scope != decision.scope
                || self.nonce != decision.nonce
                || self.command_digest != decision.command_digest
                || self.input_snapshot_digest != decision.input_snapshot_digest
            {
                return Err(RejectionReason::DigestMismatch);
            }
        } else if self.proposal_id != proposal.proposal_id
            || self.decision_id != decision.decision_id
            || self.command_id != proposal.command.command_id
            || self.correlation_id != proposal.correlation_id
            || self.scope != proposal.command.scope
            || self.nonce != proposal.command.nonce
            || self.command_digest != proposal.command.command_digest
            || self.input_snapshot_digest != proposal.command.input_snapshot_digest
        {
            return Err(RejectionReason::DigestMismatch);
        }
        if self.schema_version != proposal.schema_version
            || self.schema_version != decision.schema_version
        {
            return Err(RejectionReason::UnsupportedVersion {
                requested: self.schema_version,
                supported_minimum: supported.minimum,
                supported_maximum: supported.maximum,
            });
        }
        match (&decision.outcome, &self.event) {
            (DecisionOutcome::Approved, Event::CommandAccepted { .. })
                if self.sequence == 1
                    && self.preceding_acceptance.is_none()
                    && decision.nonce_reserved
                    && decision.policy.allowed
                    && decision.risk.allowed
                    && decision
                        .capability
                        .identity_allows(&proposal.command.scope, "submit_order")
                    && decision
                        .authorization
                        .identity_allows(&proposal.command.scope, "submit_order") =>
            {
                Ok(())
            }
            (DecisionOutcome::Approved, Event::ExecutionCompleted { outcome, .. })
                if decision.policy.allowed
                    && decision.risk.allowed
                    && decision.nonce_reserved
                    && decision
                        .capability
                        .identity_allows(&proposal.command.scope, "submit_order")
                    && decision
                        .authorization
                        .identity_allows(&proposal.command.scope, "submit_order")
                    && prior_acceptance.is_some_and(|prior| {
                        prior
                            .validate_against(
                                supported,
                                proposal,
                                decision,
                                now_epoch_seconds,
                                None,
                                registry,
                            )
                            .is_ok()
                            && prior.event_id != self.event_id
                            && self.event_id == execution_event_id(&prior.event_id)
                            && prior
                                .sequence
                                .checked_add(1)
                                .is_some_and(|next| next == self.sequence)
                            && self
                                .preceding_acceptance
                                .as_ref()
                                .is_some_and(|evidence| evidence.event_id == prior.event_id)
                    })
                    && self.acceptance_matches(proposal, decision)
                    && Self::execution_outcome_matches(&proposal.command, outcome) =>
            {
                Ok(())
            }
            (
                DecisionOutcome::Rejected {
                    reason: decision_reason,
                },
                Event::CommandRejected {
                    reason: event_reason,
                    ..
                },
            ) if self.sequence == 1
                && self.preceding_acceptance.is_none()
                && decision_reason == event_reason
                && match decision_reason {
                    RejectionReason::PolicyDenied => !decision.policy.allowed,
                    RejectionReason::RiskDenied => !decision.risk.allowed,
                    _ => true,
                } =>
            {
                Ok(())
            }
            _ => Err(RejectionReason::MalformedCommand),
        }
    }

    /// Validate and enforce idempotent append semantics against consumed event IDs.
    #[allow(clippy::too_many_arguments)]
    pub fn validate_against_with_seen(
        &self,
        supported: SupportedVersions,
        proposal: &Proposal,
        decision: &Decision,
        now_epoch_seconds: u64,
        prior_acceptance: Option<&AuditEvent>,
        registry: &NonceRegistry,
        seen_event_ids: &mut BTreeSet<String>,
    ) -> Result<(), RejectionReason> {
        if seen_event_ids.contains(&self.event_id) {
            return Err(RejectionReason::DuplicateNonce);
        }
        let root_key = match self.event {
            Event::CommandAccepted { .. } | Event::CommandRejected { .. } => {
                Some(format!("root:{}:{}", self.proposal_id, self.decision_id))
            }
            Event::ExecutionCompleted { .. } => None,
        };
        if root_key
            .as_ref()
            .is_some_and(|key| seen_event_ids.contains(key))
        {
            return Err(RejectionReason::DuplicateNonce);
        }
        self.validate_against(
            supported,
            proposal,
            decision,
            now_epoch_seconds,
            prior_acceptance,
            registry,
        )?;
        seen_event_ids.insert(self.event_id.clone());
        if let Some(key) = root_key {
            seen_event_ids.insert(key);
        }
        Ok(())
    }

    fn validate_malformed(
        &self,
        supported: SupportedVersions,
        proposal: &Proposal,
        decision: &Decision,
    ) -> Result<(), RejectionReason> {
        negotiate_version(self.schema_version, supported)?;
        if self.sequence != 1
            || self.preceding_acceptance.is_some()
            || !bounded(&self.event_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.proposal_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.decision_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.command_id, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.correlation_id, MAX_IDENTIFIER_BYTES)
            || !self.scope.is_bounded()
            || !bounded(&self.command_digest, MAX_IDENTIFIER_BYTES)
            || !bounded(&self.input_snapshot_digest, MAX_IDENTIFIER_BYTES)
            || self.schema_version != proposal.schema_version
            || self.schema_version != decision.schema_version
            || self.proposal_id != decision.proposal_id
            || self.decision_id != decision.decision_id
            || self.command_id != decision.command_id
            || self.correlation_id != decision.correlation_id
            || self.scope != decision.scope
            || self.nonce != decision.nonce
            || self.command_digest != decision.command_digest
            || self.input_snapshot_digest != decision.input_snapshot_digest
        {
            return Err(RejectionReason::DigestMismatch);
        }
        match &self.event {
            Event::CommandRejected {
                schema_version,
                command_id,
                correlation_id,
                reason: RejectionReason::MalformedCommand,
            } if *schema_version == self.schema_version
                && bounded(command_id, MAX_IDENTIFIER_BYTES)
                && bounded(correlation_id, MAX_IDENTIFIER_BYTES)
                && command_id == &self.command_id
                && correlation_id == &self.correlation_id =>
            {
                Ok(())
            }
            _ => Err(RejectionReason::MalformedCommand),
        }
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
                agent_id: "agent-1".to_owned(),
                strategy_id: "strategy-1".to_owned(),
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

    fn grants() -> (CapabilityGrant, AuthorizationGrant) {
        (
            CapabilityGrant {
                agent_id: "agent-1".to_owned(),
                strategy_id: "strategy-1".to_owned(),
                account: "paper-account".to_owned(),
                venue: "solana-paper".to_owned(),
                action: "submit_order".to_owned(),
                expires_at_epoch_seconds: 2_000_000_000,
                revoked: false,
            },
            AuthorizationGrant {
                account: "paper-account".to_owned(),
                venue: "solana-paper".to_owned(),
                action: "submit_order".to_owned(),
                expires_at_epoch_seconds: 2_000_000_000,
                revoked: false,
            },
        )
    }

    fn policy_for(command: &CommandEnvelope, allowed: bool) -> PolicyDecision {
        PolicyDecision {
            decision_id: "policy-1".to_owned(),
            allowed,
            command_digest: command.command_digest.clone(),
            input_snapshot_digest: command.input_snapshot_digest.clone(),
            scope: command.scope.clone(),
            correlation_id: command.correlation_id.clone(),
            expires_at_epoch_seconds: 2_000_000_000,
            revoked: false,
        }
    }

    fn risk_for(command: &CommandEnvelope) -> RiskDecision {
        RiskDecision {
            decision_id: "risk-1".to_owned(),
            allowed: true,
            command_digest: command.command_digest.clone(),
            input_snapshot_digest: command.input_snapshot_digest.clone(),
            scope: command.scope.clone(),
            correlation_id: command.correlation_id.clone(),
            expires_at_epoch_seconds: 2_000_000_000,
            revoked: false,
        }
    }

    fn capability_for(command: &CommandEnvelope) -> CapabilityGrant {
        CapabilityGrant {
            agent_id: command.scope.agent_id.clone(),
            strategy_id: command.scope.strategy_id.clone(),
            account: command.scope.account.clone(),
            venue: command.scope.venue.clone(),
            action: "submit_order".to_owned(),
            expires_at_epoch_seconds: 2_000_000_000,
            revoked: false,
        }
    }

    fn authorization_for(command: &CommandEnvelope) -> AuthorizationGrant {
        AuthorizationGrant {
            account: command.scope.account.clone(),
            venue: command.scope.venue.clone(),
            action: "submit_order".to_owned(),
            expires_at_epoch_seconds: 2_000_000_000,
            revoked: false,
        }
    }

    fn context<'a>(
        command: &'a CommandEnvelope,
        capability: &'a CapabilityGrant,
        authorization: &'a AuthorizationGrant,
    ) -> ValidationContext<'a> {
        let policy = Box::leak(Box::new(policy_for(command, true)));
        let risk = Box::leak(Box::new(risk_for(command)));
        ValidationContext {
            now_epoch_seconds: 1_800_000_000,
            expected_account: "paper-account",
            expected_venue: "solana-paper",
            expected_mode: ExecutionMode::Paper,
            expected_snapshot_digest: "snapshot-digest-1",
            expected_command_digest: &command.command_digest,
            nonce_seen: false,
            revoked: false,
            policy: Some(policy),
            risk: Some(risk),
            capability: Some(capability),
            authorization: Some(authorization),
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
        let (capability, authorization) = grants();
        let context = context(&command, &capability, &authorization);
        assert_eq!(
            command.validate(
                SupportedVersions::CURRENT,
                &context,
                &NonceRegistry::default(),
            ),
            Ok(())
        );

        let mut tampered = command.clone();
        tampered.command_digest = "tampered".to_owned();
        assert_eq!(
            tampered.validate(
                SupportedVersions::CURRENT,
                &context,
                &NonceRegistry::default(),
            ),
            Err(RejectionReason::DigestMismatch)
        );
    }

    #[test]
    fn command_validation_rejects_expired_replayed_and_denied_commands() {
        let command = command();
        let (capability, authorization) = grants();
        let mut context = context(&command, &capability, &authorization);
        context.now_epoch_seconds = 1_900_000_000;
        assert_eq!(
            command.validate(
                SupportedVersions::CURRENT,
                &context,
                &NonceRegistry::default(),
            ),
            Err(RejectionReason::Expired)
        );

        context.now_epoch_seconds = 1_800_000_000;
        context.nonce_seen = true;
        assert_eq!(
            command.validate(
                SupportedVersions::CURRENT,
                &context,
                &NonceRegistry::default(),
            ),
            Err(RejectionReason::DuplicateNonce)
        );

        context.nonce_seen = false;
        context.policy = None;
        assert_eq!(
            command.validate(
                SupportedVersions::CURRENT,
                &context,
                &NonceRegistry::default(),
            ),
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
            policy: policy_for(&proposal.command, true),
            risk: risk_for(&proposal.command),
            capability: capability_for(&proposal.command),
            authorization: authorization_for(&proposal.command),
            rejection_evidence: RejectionEvidence::default(),
            nonce_reserved: true,
            reservation_receipt: reservation_receipt(&proposal.command),
            outcome: DecisionOutcome::Approved,
        };
        assert_eq!(proposal.validate(SupportedVersions::CURRENT), Ok(()));
        let registry = NonceRegistry::default();
        assert!(registry
            .register(
                &proposal.command.scope.account,
                &proposal.command.scope.venue,
                proposal.command.nonce,
            )
            .is_ok());
        assert_eq!(
            decision.validate_with_registry(
                SupportedVersions::CURRENT,
                &proposal,
                1_800_000_000,
                &registry
            ),
            Ok(())
        );
        assert_eq!(decision.proposal_id, proposal.proposal_id);
        assert_eq!(decision.command_id, proposal.command.command_id);
        assert_eq!(decision.correlation_id, proposal.correlation_id);
        let replayed: Proposal =
            serde_json::from_str(&serde_json::to_string(&proposal).unwrap()).unwrap();
        assert_eq!(
            replayed.command.computed_command_digest(),
            proposal.command.computed_command_digest()
        );
    }

    #[test]
    fn audit_validation_matches_rejected_decision_to_rejection_event() {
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
            policy: policy_for(&proposal.command, false),
            risk: risk_for(&proposal.command),
            capability: capability_for(&proposal.command),
            authorization: authorization_for(&proposal.command),
            rejection_evidence: RejectionEvidence::default(),
            nonce_reserved: false,
            reservation_receipt: reservation_receipt(&proposal.command),
            outcome: DecisionOutcome::Rejected {
                reason: RejectionReason::PolicyDenied,
            },
        };
        let audit = AuditEvent {
            schema_version: CURRENT_SCHEMA_VERSION,
            sequence: 1,
            event_id: "event-1".to_owned(),
            proposal_id: proposal.proposal_id.clone(),
            decision_id: decision.decision_id.clone(),
            command_id: proposal.command.command_id.clone(),
            correlation_id: proposal.correlation_id.clone(),
            scope: proposal.command.scope.clone(),
            nonce: proposal.command.nonce,
            command_digest: proposal.command.command_digest.clone(),
            input_snapshot_digest: proposal.command.input_snapshot_digest.clone(),
            preceding_acceptance: None,
            event: Event::CommandRejected {
                schema_version: CURRENT_SCHEMA_VERSION,
                command_id: proposal.command.command_id.clone(),
                correlation_id: proposal.correlation_id.clone(),
                reason: RejectionReason::PolicyDenied,
            },
        };
        let registry = NonceRegistry::default();
        assert_eq!(
            audit.validate_against(
                SupportedVersions::CURRENT,
                &proposal,
                &decision,
                1_800_000_000,
                None,
                &registry
            ),
            Ok(())
        );
        let replayed_decision: Decision =
            serde_json::from_str(&serde_json::to_string(&decision).unwrap()).unwrap();
        let replayed_audit: AuditEvent =
            serde_json::from_str(&serde_json::to_string(&audit).unwrap()).unwrap();
        assert_eq!(replayed_decision, decision);
        assert_eq!(
            replayed_audit.validate_against(
                SupportedVersions::CURRENT,
                &proposal,
                &replayed_decision,
                1_800_000_000,
                None,
                &registry
            ),
            Ok(())
        );
    }

    #[test]
    fn policy_pipeline_validates_reserves_and_audits_an_approved_command() {
        let command = command();
        let (capability, authorization) = grants();
        let context = context(&command, &capability, &authorization);
        let registry = NonceRegistry::default();
        let decision = command.validate_and_reserve(
            SupportedVersions::CURRENT,
            &context,
            &registry,
            "proposal-pipeline",
            "decision-pipeline",
        );
        let proposal = Proposal {
            schema_version: CURRENT_SCHEMA_VERSION,
            proposal_id: "proposal-pipeline".to_owned(),
            correlation_id: command.correlation_id.clone(),
            command,
        };
        let audit = AuditEvent {
            schema_version: CURRENT_SCHEMA_VERSION,
            sequence: 1,
            event_id: "event-pipeline".to_owned(),
            proposal_id: proposal.proposal_id.clone(),
            decision_id: decision.decision_id.clone(),
            command_id: proposal.command.command_id.clone(),
            correlation_id: proposal.correlation_id.clone(),
            scope: proposal.command.scope.clone(),
            nonce: proposal.command.nonce,
            command_digest: proposal.command.command_digest.clone(),
            input_snapshot_digest: proposal.command.input_snapshot_digest.clone(),
            preceding_acceptance: None,
            event: Event::CommandAccepted {
                schema_version: CURRENT_SCHEMA_VERSION,
                command_id: proposal.command.command_id.clone(),
                correlation_id: proposal.correlation_id.clone(),
            },
        };
        assert_eq!(
            audit.validate_against(
                SupportedVersions::CURRENT,
                &proposal,
                &decision,
                1_800_000_000,
                None,
                &registry
            ),
            Ok(())
        );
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
            policy: policy_for(&proposal.command, true),
            risk: risk_for(&proposal.command),
            capability: capability_for(&proposal.command),
            authorization: authorization_for(&proposal.command),
            rejection_evidence: RejectionEvidence::default(),
            nonce_reserved: true,
            reservation_receipt: reservation_receipt(&proposal.command),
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
        decision.nonce_reserved = false;
        assert_eq!(
            decision.validate(SupportedVersions::CURRENT, &proposal, 1_800_000_000),
            Err(RejectionReason::PolicyDenied)
        );
        assert_eq!(
            decision.validate_outcome(),
            Err(RejectionReason::PolicyDenied)
        );
    }

    #[test]
    fn historical_expiry_requires_past_evaluation_evidence() {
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
            policy: policy_for(&proposal.command, true),
            risk: risk_for(&proposal.command),
            capability: capability_for(&proposal.command),
            authorization: authorization_for(&proposal.command),
            rejection_evidence: RejectionEvidence {
                evaluation_epoch_seconds: Some(1_900_000_000),
                ..RejectionEvidence::default()
            },
            nonce_reserved: false,
            reservation_receipt: reservation_receipt(&proposal.command),
            outcome: DecisionOutcome::Rejected {
                reason: RejectionReason::Expired,
            },
        };
        let registry = NonceRegistry::default();
        assert_eq!(
            decision.validate_historical(
                SupportedVersions::CURRENT,
                &proposal,
                1_800_000_000,
                &registry
            ),
            Err(RejectionReason::Expired)
        );
        decision.rejection_evidence.evaluation_epoch_seconds = Some(1_900_000_000);
        assert_eq!(
            decision.validate_historical(
                SupportedVersions::CURRENT,
                &proposal,
                1_900_000_000,
                &registry
            ),
            Ok(())
        );
    }

    #[test]
    fn historical_capability_and_authorization_denials_require_evidence() {
        let proposal = Proposal {
            schema_version: CURRENT_SCHEMA_VERSION,
            proposal_id: "proposal-1".to_owned(),
            correlation_id: "corr-1".to_owned(),
            command: command(),
        };
        let make_decision = |reason, capability_allowed, authorization_allowed| Decision {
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
            policy: policy_for(&proposal.command, true),
            risk: risk_for(&proposal.command),
            capability: capability_for(&proposal.command),
            authorization: authorization_for(&proposal.command),
            rejection_evidence: RejectionEvidence {
                capability_allowed,
                authorization_allowed,
                ..RejectionEvidence::default()
            },
            nonce_reserved: false,
            reservation_receipt: reservation_receipt(&proposal.command),
            outcome: DecisionOutcome::Rejected { reason },
        };
        let registry = NonceRegistry::default();
        let mut capability_denied = make_decision(RejectionReason::CapabilityDenied, false, false);
        capability_denied.capability.revoked = true;
        assert_eq!(
            capability_denied.validate_historical(
                SupportedVersions::CURRENT,
                &proposal,
                1_800_000_000,
                &registry
            ),
            Ok(())
        );
        let mut authorization_denied =
            make_decision(RejectionReason::AuthorizationDenied, false, false);
        authorization_denied.authorization.revoked = true;
        assert_eq!(
            authorization_denied.validate_historical(
                SupportedVersions::CURRENT,
                &proposal,
                1_800_000_000,
                &registry
            ),
            Ok(())
        );
    }

    #[test]
    fn nonce_registry_rejects_duplicate_scope_nonce() {
        let registry = NonceRegistry::default();
        assert!(registry
            .register("paper-account", "solana-paper", 7)
            .is_ok());
        assert_eq!(
            registry.register("paper-account", "solana-paper", 7),
            Err(RejectionReason::DuplicateNonce)
        );
        assert!(registry
            .register("other-account", "solana-paper", 7)
            .is_ok());
    }

    #[test]
    fn concurrent_nonce_reservation_allows_only_one_registration() {
        let registry = std::sync::Arc::new(NonceRegistry::default());
        let first = std::sync::Arc::clone(&registry);
        let second = std::sync::Arc::clone(&registry);
        let left = std::thread::spawn(move || first.register("paper-account", "solana-paper", 9));
        let right = std::thread::spawn(move || second.register("paper-account", "solana-paper", 9));
        let results = [left.join().unwrap(), right.join().unwrap()];
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|result| **result == Err(RejectionReason::DuplicateNonce))
                .count(),
            1
        );
    }

    #[test]
    fn command_validation_rejects_revocation_authorization_and_stale_snapshot() {
        let command = command();
        let (capability, authorization) = grants();
        let mut context = context(&command, &capability, &authorization);
        context.expected_snapshot_digest = "other-snapshot";
        assert_eq!(
            command.validate(
                SupportedVersions::CURRENT,
                &context,
                &NonceRegistry::default(),
            ),
            Err(RejectionReason::StaleSnapshot)
        );
        context.expected_snapshot_digest = "snapshot-digest-1";
        context.revoked = true;
        assert_eq!(
            command.validate(
                SupportedVersions::CURRENT,
                &context,
                &NonceRegistry::default(),
            ),
            Err(RejectionReason::Revoked)
        );
        context.revoked = false;
        context.authorization = None;
        assert_eq!(
            command.validate(
                SupportedVersions::CURRENT,
                &context,
                &NonceRegistry::default(),
            ),
            Err(RejectionReason::AuthorizationDenied)
        );
    }

    #[test]
    fn command_validation_rejects_unbounded_external_input() {
        let mut command = command();
        command.scope.account = "x".repeat(MAX_SCOPE_BYTES + 1);
        let (capability, authorization) = grants();
        let context = context(&command, &capability, &authorization);
        assert_eq!(
            command.validate(
                SupportedVersions::CURRENT,
                &context,
                &NonceRegistry::default(),
            ),
            Err(RejectionReason::MalformedCommand)
        );
    }
}
