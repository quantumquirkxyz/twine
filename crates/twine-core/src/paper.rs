//! Keyless, deterministic paper execution for the Solana reference venue.
//!
//! This adapter consumes an already evaluated control-plane proposal. It has
//! no wallet, RPC client, credential, or live-adapter selection path.

use crate::contracts::{
    AcceptanceEvidence, AuditEvent, AuditExport, Command, DecisionOutcome, Event, ExecutionOutcome,
    NonceRegistry, OrderSide, PipelineEvaluation, SupportedVersions, CURRENT_SCHEMA_VERSION,
};

pub const SOLANA_PAPER_VENUE: &str = "solana-paper";

#[derive(Debug, Clone, Copy, Default)]
pub struct SolanaPaperAdapter;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperExecution {
    pub fill: ExecutionOutcome,
    pub audit: AuditExport,
}

impl PaperExecution {
    /// Compare two paper executions only after independently validating their
    /// trusted audit evidence at the same replay point.
    pub fn equivalent_to(
        &self,
        other: &Self,
        registry: &NonceRegistry,
        now_epoch_seconds: u64,
        trusted_export_digest: &str,
    ) -> bool {
        self.audit
            .validate(
                SupportedVersions::CURRENT,
                now_epoch_seconds,
                registry,
                trusted_export_digest,
                false,
            )
            .is_ok()
            && other
                .audit
                .validate(
                    SupportedVersions::CURRENT,
                    now_epoch_seconds,
                    registry,
                    trusted_export_digest,
                    false,
                )
                .is_ok()
            && self == other
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaperAdapterError {
    InvalidProposal,
    InvalidDecision,
    WrongVenue,
    WrongExecutionMode,
    InstrumentMismatch,
    PriceUnavailable,
    LimitPriceExceeded,
    InvalidAudit,
}

impl SolanaPaperAdapter {
    pub const fn new() -> Self {
        Self
    }

    /// Validate and simulate one approved paper proposal at a supplied quote.
    ///
    /// The adapter deliberately accepts no signer or network client. The
    /// caller must first obtain the `PipelineEvaluation` from the policy,
    /// capability, risk, and authorization pipeline.
    pub fn execute(
        &self,
        evaluation: &PipelineEvaluation,
        registry: &NonceRegistry,
        now_epoch_seconds: u64,
        price_minor: u64,
        trusted_export_digest: &str,
        currently_revoked: bool,
    ) -> Result<PaperExecution, PaperAdapterError> {
        if evaluation.proposal.command.scope.venue != SOLANA_PAPER_VENUE {
            return Err(PaperAdapterError::WrongVenue);
        }
        if evaluation.proposal.command.scope.mode != crate::ExecutionMode::Paper {
            return Err(PaperAdapterError::WrongExecutionMode);
        }
        evaluation
            .proposal
            .validate(SupportedVersions::CURRENT)
            .map_err(|_| PaperAdapterError::InvalidProposal)?;
        if !matches!(evaluation.decision.outcome, DecisionOutcome::Approved) {
            return Err(PaperAdapterError::InvalidDecision);
        }
        evaluation
            .decision
            .validate_with_registry(
                SupportedVersions::CURRENT,
                &evaluation.proposal,
                now_epoch_seconds,
                registry,
            )
            .map_err(|_| PaperAdapterError::InvalidDecision)?;

        let order = match &evaluation.proposal.command.command {
            Command::SubmitOrder(order) => order,
        };
        if order.instrument != "SOL/USDC" {
            return Err(PaperAdapterError::InstrumentMismatch);
        }
        if price_minor == 0 {
            return Err(PaperAdapterError::PriceUnavailable);
        }
        if order
            .limit_price_minor
            .is_some_and(|limit| match order.side {
                OrderSide::Buy => price_minor > limit,
                OrderSide::Sell => price_minor < limit,
            })
        {
            return Err(PaperAdapterError::LimitPriceExceeded);
        }

        let fill = ExecutionOutcome {
            filled_quantity: order.quantity,
            average_price_minor: Some(price_minor),
        };
        let acceptance = evaluation.audit_event("paper-command-accepted");
        let execution = AuditEvent {
            schema_version: CURRENT_SCHEMA_VERSION,
            sequence: 2,
            event_id: "paper-command-accepted:execution".to_owned(),
            proposal_id: evaluation.proposal.proposal_id.clone(),
            decision_id: evaluation.decision.decision_id.clone(),
            command_id: evaluation.proposal.command.command_id.clone(),
            correlation_id: evaluation.proposal.correlation_id.clone(),
            scope: evaluation.proposal.command.scope.clone(),
            nonce: evaluation.proposal.command.nonce,
            command_digest: evaluation.proposal.command.command_digest.clone(),
            input_snapshot_digest: evaluation.proposal.command.input_snapshot_digest.clone(),
            preceding_acceptance: Some(AcceptanceEvidence {
                schema_version: acceptance.schema_version,
                event_id: acceptance.event_id.clone(),
                proposal_id: acceptance.proposal_id.clone(),
                decision_id: acceptance.decision_id.clone(),
                command_id: acceptance.command_id.clone(),
                correlation_id: acceptance.correlation_id.clone(),
                scope: acceptance.scope.clone(),
                nonce: acceptance.nonce,
                command_digest: acceptance.command_digest.clone(),
                input_snapshot_digest: acceptance.input_snapshot_digest.clone(),
            }),
            event: Event::ExecutionCompleted {
                schema_version: CURRENT_SCHEMA_VERSION,
                command_id: evaluation.proposal.command.command_id.clone(),
                correlation_id: evaluation.proposal.correlation_id.clone(),
                outcome: fill.clone(),
            },
        };
        let audit = AuditExport::new(
            "solana-paper-execution",
            evaluation.proposal.clone(),
            evaluation.decision.clone(),
            vec![acceptance, execution],
        );
        audit
            .validate(
                SupportedVersions::CURRENT,
                now_epoch_seconds,
                registry,
                trusted_export_digest,
                currently_revoked,
            )
            .map_err(|_| PaperAdapterError::InvalidAudit)?;

        Ok(PaperExecution { fill, audit })
    }
}
