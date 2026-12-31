use twine_core::{
    AcceptanceEvidence, AuditEvent, AuthorizationGrant, CapabilityGrant, Command, CommandEnvelope,
    CommandScope, DecisionOutcome, DecisionPipeline, Event, ExecutionMode, NonceRegistry,
    OrderSide, PolicyDecision, Proposal, RiskDecision, SubmitOrder, SupportedVersions,
    ValidationContext, CURRENT_SCHEMA_VERSION,
};

fn command() -> CommandEnvelope {
    let mut command = CommandEnvelope {
        schema_version: CURRENT_SCHEMA_VERSION,
        command_id: "cmd-integration".to_owned(),
        correlation_id: "corr-integration".to_owned(),
        scope: CommandScope {
            agent_id: "agent-integration".to_owned(),
            strategy_id: "strategy-integration".to_owned(),
            account: "paper-account".to_owned(),
            venue: "solana-paper".to_owned(),
            mode: ExecutionMode::Paper,
            snapshot_id: "snapshot-integration".to_owned(),
        },
        command_digest: String::new(),
        input_snapshot_digest: "snapshot-digest-integration".to_owned(),
        nonce: 41,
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
fn complete_policy_pipeline_replays_deterministically() {
    let command = command();
    let capability = CapabilityGrant {
        agent_id: "agent-integration".to_owned(),
        strategy_id: "strategy-integration".to_owned(),
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let authorization = AuthorizationGrant {
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let policy = PolicyDecision {
        decision_id: "policy-integration".to_owned(),
        allowed: true,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let risk = RiskDecision {
        decision_id: "risk-integration".to_owned(),
        allowed: true,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let context = ValidationContext {
        now_epoch_seconds: 1_800_000_000,
        expected_account: "paper-account",
        expected_venue: "solana-paper",
        expected_mode: ExecutionMode::Paper,
        expected_snapshot_digest: "snapshot-digest-integration",
        expected_command_digest: &command.command_digest,
        nonce_seen: false,
        revoked: false,
        policy: Some(&policy),
        risk: Some(&risk),
        capability: Some(&capability),
        authorization: Some(&authorization),
    };
    let registry = NonceRegistry::default();
    let decision = command.validate_and_reserve(
        SupportedVersions::CURRENT,
        &context,
        &registry,
        "proposal-integration",
        "decision-integration",
    );
    let proposal = Proposal {
        schema_version: CURRENT_SCHEMA_VERSION,
        proposal_id: "proposal-integration".to_owned(),
        correlation_id: command.correlation_id.clone(),
        command,
    };
    let audit = AuditEvent {
        schema_version: CURRENT_SCHEMA_VERSION,
        sequence: 1,
        event_id: "event-integration".to_owned(),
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

    let replayed_proposal: Proposal =
        serde_json::from_str(&serde_json::to_string(&proposal).unwrap()).unwrap();
    let replayed_decision =
        serde_json::from_str(&serde_json::to_string(&decision).unwrap()).unwrap();
    let replayed_audit: AuditEvent =
        serde_json::from_str(&serde_json::to_string(&audit).unwrap()).unwrap();

    assert_eq!(
        replayed_proposal.command.computed_command_digest(),
        proposal.command.command_digest
    );
    assert_eq!(decision.outcome, DecisionOutcome::Approved);
    assert_eq!(
        replayed_audit.validate_against(
            SupportedVersions::CURRENT,
            &replayed_proposal,
            &replayed_decision,
            1_800_000_000,
            None,
            &registry
        ),
        Ok(())
    );
    let mut denied = decision.clone();
    denied.policy.allowed = false;
    assert_eq!(
        denied.validate(
            SupportedVersions::CURRENT,
            &replayed_proposal,
            1_800_000_000
        ),
        Err(twine_core::RejectionReason::PolicyDenied)
    );
    assert!(replayed_audit
        .validate_against(
            SupportedVersions::CURRENT,
            &replayed_proposal,
            &denied,
            1_800_000_000,
            Some(&audit),
            &registry
        )
        .is_err());

    let mut over_limit = audit.clone();
    over_limit.event = Event::ExecutionCompleted {
        schema_version: CURRENT_SCHEMA_VERSION,
        command_id: proposal.command.command_id.clone(),
        correlation_id: proposal.correlation_id.clone(),
        outcome: twine_core::ExecutionOutcome {
            filled_quantity: 1,
            average_price_minor: Some(99_000),
        },
    };
    assert!(over_limit
        .validate_against(
            SupportedVersions::CURRENT,
            &proposal,
            &decision,
            1_800_000_000,
            Some(&audit),
            &registry
        )
        .is_err());

    let mut filled = audit.clone();
    filled.sequence = 2;
    filled.event_id = "event-integration:execution".to_owned();
    filled.preceding_acceptance = Some(AcceptanceEvidence {
        schema_version: audit.schema_version,
        event_id: audit.event_id.clone(),
        proposal_id: proposal.proposal_id.clone(),
        decision_id: decision.decision_id.clone(),
        command_id: proposal.command.command_id.clone(),
        correlation_id: proposal.correlation_id.clone(),
        scope: proposal.command.scope.clone(),
        nonce: proposal.command.nonce,
        command_digest: proposal.command.command_digest.clone(),
        input_snapshot_digest: proposal.command.input_snapshot_digest.clone(),
    });
    filled.event = Event::ExecutionCompleted {
        schema_version: CURRENT_SCHEMA_VERSION,
        command_id: proposal.command.command_id.clone(),
        correlation_id: proposal.correlation_id.clone(),
        outcome: twine_core::ExecutionOutcome {
            filled_quantity: 1,
            average_price_minor: Some(14_000),
        },
    };
    let replayed_filled: AuditEvent =
        serde_json::from_str(&serde_json::to_string(&filled).unwrap()).unwrap();
    let filled_result = replayed_filled.validate_against(
        SupportedVersions::CURRENT,
        &proposal,
        &decision,
        1_800_000_000,
        Some(&audit),
        &registry,
    );
    assert_eq!(filled_result, Ok(()), "{filled_result:?}");
}

#[test]
fn decision_pipeline_derives_auditable_acceptance_from_one_input() {
    let command = command();
    let capability = CapabilityGrant {
        agent_id: "agent-integration".to_owned(),
        strategy_id: "strategy-integration".to_owned(),
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let authorization = AuthorizationGrant {
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let policy = PolicyDecision {
        decision_id: "policy-pipeline".to_owned(),
        allowed: true,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let risk = RiskDecision {
        decision_id: "risk-pipeline".to_owned(),
        allowed: true,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let context = ValidationContext {
        now_epoch_seconds: 1_800_000_000,
        expected_account: "paper-account",
        expected_venue: "solana-paper",
        expected_mode: ExecutionMode::Paper,
        expected_snapshot_digest: "snapshot-digest-integration",
        expected_command_digest: &command.command_digest,
        nonce_seen: false,
        revoked: false,
        policy: Some(&policy),
        risk: Some(&risk),
        capability: Some(&capability),
        authorization: Some(&authorization),
    };
    let registry = NonceRegistry::default();
    let result = DecisionPipeline::new(SupportedVersions::CURRENT, context, &registry).evaluate(
        command.clone(),
        "proposal-pipeline",
        "decision-pipeline",
    );
    let audit = result.audit_event("event-pipeline");

    assert_eq!(result.decision.outcome, DecisionOutcome::Approved);
    assert_eq!(
        audit.validate_against(
            SupportedVersions::CURRENT,
            &result.proposal,
            &result.decision,
            1_800_000_000,
            None,
            &registry,
        ),
        Ok(())
    );
    assert_eq!(audit.correlation_id, result.proposal.correlation_id);
}

#[test]
fn decision_pipeline_fails_closed_and_derives_matching_rejection_event() {
    let command = command();
    let capability = CapabilityGrant {
        agent_id: "agent-integration".to_owned(),
        strategy_id: "strategy-integration".to_owned(),
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let authorization = AuthorizationGrant {
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let risk = RiskDecision {
        decision_id: "risk-pipeline".to_owned(),
        allowed: true,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let context = ValidationContext {
        now_epoch_seconds: 1_800_000_000,
        expected_account: "paper-account",
        expected_venue: "solana-paper",
        expected_mode: ExecutionMode::Paper,
        expected_snapshot_digest: "snapshot-digest-integration",
        expected_command_digest: &command.command_digest,
        nonce_seen: false,
        revoked: false,
        policy: None,
        risk: Some(&risk),
        capability: Some(&capability),
        authorization: Some(&authorization),
    };
    let registry = NonceRegistry::default();
    let result = DecisionPipeline::new(SupportedVersions::CURRENT, context, &registry).evaluate(
        command.clone(),
        "proposal-denied",
        "decision-denied",
    );
    let audit = result.audit_event("event-denied");

    assert_eq!(
        result.decision.outcome,
        DecisionOutcome::Rejected {
            reason: twine_core::RejectionReason::PolicyDenied,
        }
    );
    assert_eq!(
        audit.validate_against(
            SupportedVersions::CURRENT,
            &result.proposal,
            &result.decision,
            1_800_000_000,
            None,
            &registry,
        ),
        Ok(())
    );
    assert!(audit.preceding_acceptance.is_none());
}

#[test]
fn rejected_policy_pipeline_produces_auditable_decision() {
    let command = command();
    let capability = CapabilityGrant {
        agent_id: "agent-integration".to_owned(),
        strategy_id: "strategy-integration".to_owned(),
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let authorization = AuthorizationGrant {
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let policy = PolicyDecision {
        decision_id: "policy-rejected".to_owned(),
        allowed: false,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let risk = RiskDecision {
        decision_id: "risk-rejected".to_owned(),
        allowed: true,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let context = ValidationContext {
        now_epoch_seconds: 1_800_000_000,
        expected_account: "paper-account",
        expected_venue: "solana-paper",
        expected_mode: ExecutionMode::Paper,
        expected_snapshot_digest: "snapshot-digest-integration",
        expected_command_digest: &command.command_digest,
        nonce_seen: false,
        revoked: false,
        policy: Some(&policy),
        risk: Some(&risk),
        capability: Some(&capability),
        authorization: Some(&authorization),
    };
    let registry = NonceRegistry::default();
    let decision = command.evaluate(
        SupportedVersions::CURRENT,
        &context,
        &registry,
        "proposal-rejected",
        "decision-rejected",
    );
    assert_eq!(
        decision.outcome,
        DecisionOutcome::Rejected {
            reason: twine_core::RejectionReason::PolicyDenied
        }
    );
    let proposal = Proposal {
        schema_version: CURRENT_SCHEMA_VERSION,
        proposal_id: "proposal-rejected".to_owned(),
        correlation_id: command.correlation_id.clone(),
        command,
    };
    let audit = AuditEvent {
        schema_version: CURRENT_SCHEMA_VERSION,
        sequence: 1,
        event_id: "event-rejected".to_owned(),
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
            reason: twine_core::RejectionReason::PolicyDenied,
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
