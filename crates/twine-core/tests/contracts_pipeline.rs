use twine_core::{
    AuditEvent, AuthorizationGrant, CapabilityGrant, Command, CommandEnvelope, CommandScope,
    DecisionOutcome, Event, ExecutionMode, NonceRegistry, OrderSide, PolicyDecision, Proposal,
    RiskDecision, SubmitOrder, SupportedVersions, ValidationContext, CURRENT_SCHEMA_VERSION,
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
    };
    let risk = RiskDecision {
        decision_id: "risk-integration".to_owned(),
        allowed: true,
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
    let decision = command
        .validate_and_reserve(
            SupportedVersions::CURRENT,
            &context,
            &registry,
            "proposal-integration",
            "decision-integration",
        )
        .unwrap();
    let proposal = Proposal {
        schema_version: CURRENT_SCHEMA_VERSION,
        proposal_id: "proposal-integration".to_owned(),
        correlation_id: command.correlation_id.clone(),
        command,
    };
    let audit = AuditEvent {
        schema_version: CURRENT_SCHEMA_VERSION,
        event_id: "event-integration".to_owned(),
        proposal_id: proposal.proposal_id.clone(),
        decision_id: decision.decision_id.clone(),
        command_id: proposal.command.command_id.clone(),
        correlation_id: proposal.correlation_id.clone(),
        scope: proposal.command.scope.clone(),
        nonce: proposal.command.nonce,
        command_digest: proposal.command.command_digest.clone(),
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
            1_800_000_000
        ),
        Ok(())
    );
}
