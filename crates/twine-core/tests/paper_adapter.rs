use twine_core::{
    AcceptanceEvidence, AuditEvent, AuditExport, AuthorizationGrant, CapabilityGrant, Command,
    CommandEnvelope, CommandScope, DecisionPipeline, Event, ExecutionMode, ExecutionOutcome,
    DecisionOutcome, NonceRegistry, OrderSide, PolicyDecision, RejectionReason, RiskDecision,
    SubmitOrder, SupportedVersions,
    ValidationContext, CURRENT_SCHEMA_VERSION,
};

fn simulation_input(price_minor: u64) -> twine_core::PaperSimulationInput {
    twine_core::PaperSimulationInput::new(
        "fixture-sol-usdc",
        "paper-snapshot",
        vec![("fill-model".to_owned(), "top-of-book".to_owned())],
        price_minor,
    )
}

fn approved_evaluation() -> (twine_core::PipelineEvaluation, NonceRegistry) {
    let simulation = simulation_input(14_500);
    let mut command = CommandEnvelope {
        schema_version: CURRENT_SCHEMA_VERSION,
        command_id: "paper-command".to_owned(),
        correlation_id: "paper-correlation".to_owned(),
        scope: CommandScope {
            agent_id: "paper-agent".to_owned(),
            strategy_id: "paper-strategy".to_owned(),
            account: "paper-account".to_owned(),
            venue: "solana-paper".to_owned(),
            mode: ExecutionMode::Paper,
            snapshot_id: "paper-snapshot".to_owned(),
        },
        command_digest: String::new(),
        input_snapshot_digest: simulation.snapshot_digest.clone(),
        nonce: 7,
        expires_at_epoch_seconds: 2_000_000_000,
        command: Command::SubmitOrder(SubmitOrder {
            instrument: "SOL/USDC".to_owned(),
            side: OrderSide::Buy,
            quantity: 3,
            limit_price_minor: Some(15_000),
        }),
    };
    command.command_digest = command.computed_command_digest();
    let capability = CapabilityGrant {
        agent_id: "paper-agent".to_owned(),
        strategy_id: "paper-strategy".to_owned(),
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
        decision_id: "paper-policy".to_owned(),
        allowed: true,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let risk = RiskDecision {
        decision_id: "paper-risk".to_owned(),
        allowed: true,
        command_digest: command.command_digest.clone(),
        input_snapshot_digest: command.input_snapshot_digest.clone(),
        scope: command.scope.clone(),
        correlation_id: command.correlation_id.clone(),
        expires_at_epoch_seconds: 2_000_000_000,
        revoked: false,
    };
    let expected_command_digest = command.command_digest.clone();
    let context = ValidationContext {
        now_epoch_seconds: 1_900_000_000,
        expected_account: "paper-account",
        expected_venue: "solana-paper",
        expected_mode: ExecutionMode::Paper,
        expected_snapshot_digest: &simulation.snapshot_digest,
        expected_command_digest: &expected_command_digest,
        nonce_seen: false,
        revoked: false,
        policy: Some(&policy),
        risk: Some(&risk),
        capability: Some(&capability),
        authorization: Some(&authorization),
    };
    let registry = NonceRegistry::default();
    let evaluation = DecisionPipeline::new(SupportedVersions::CURRENT, context, &registry)
        .evaluate(command, "paper-proposal", "paper-decision");
    (evaluation, registry)
}

#[test]
fn approved_solana_paper_proposal_produces_simulated_fill_and_audit() {
    let (evaluation, registry) = approved_evaluation();
    let expected = expected_paper_audit(&evaluation, 14_500);
    let trusted_digest = expected.computed_export_digest();

    let result = twine_core::SolanaPaperAdapter::new()
        .execute(
            &evaluation,
            &registry,
            1_900_000_001,
            simulation_input(14_500),
            &trusted_digest,
            false,
        )
        .expect("approved paper proposal should execute");

    assert_eq!(result.fill.filled_quantity, 3);
    assert_eq!(result.fill.average_price_minor, Some(14_500));
    assert_eq!(result.audit, expected);
    assert_eq!(result.audit.events.len(), 2);
    assert!(result.audit.export_digest.len() > 10);
}

/// Independently reconstructs the audit export the adapter is expected to emit,
/// so the test supplies a store-trusted digest rather than trusting the
/// adapter's own embedded digest.
fn expected_paper_audit(
    evaluation: &twine_core::PipelineEvaluation,
    price_minor: u64,
) -> AuditExport {
    let acceptance = evaluation.audit_event("paper-command-accepted");
    let fill = ExecutionOutcome {
        filled_quantity: 3,
        average_price_minor: Some(price_minor),
    };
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
            outcome: fill,
        },
    };
    AuditExport::new(
        "solana-paper-execution",
        evaluation.proposal.clone(),
        evaluation.decision.clone(),
        vec![acceptance, execution],
    )
}

#[test]
fn paper_adapter_rejects_non_paper_mode() {
    let (mut evaluation, registry) = approved_evaluation();
    evaluation.proposal.command.scope.mode = ExecutionMode::Backtest;

    let error = twine_core::SolanaPaperAdapter::new()
        .execute(
            &evaluation,
            &registry,
            1_900_000_001,
            simulation_input(14_500),
            "unused-trusted-digest",
            false,
        )
        .expect_err("paper adapter must reject non-paper mode");

    assert_eq!(error, twine_core::PaperAdapterError::WrongExecutionMode);
}

#[test]
fn paper_adapter_rejects_policy_denied_proposal_before_simulation() {
    let (mut evaluation, registry) = approved_evaluation();
    evaluation.decision.outcome = DecisionOutcome::Rejected {
        reason: RejectionReason::PolicyDenied,
    };

    let error = twine_core::SolanaPaperAdapter::new()
        .execute(
            &evaluation,
            &registry,
            1_900_000_001,
            simulation_input(14_500),
            "unused-trusted-digest",
            false,
        )
        .expect_err("policy-denied paper proposal must not simulate");

    assert_eq!(error, twine_core::PaperAdapterError::InvalidDecision);
}

#[test]
fn paper_adapter_rejects_limit_price_and_malformed_decision() {
    let (evaluation, registry) = approved_evaluation();
    let error = twine_core::SolanaPaperAdapter::new()
        .execute(
            &evaluation,
            &registry,
            1_900_000_001,
            simulation_input(15_001),
            "unused-trusted-digest",
            false,
        )
        .expect_err("fill above a buy limit must be rejected");
    assert_eq!(error, twine_core::PaperAdapterError::LimitPriceExceeded);

    let mut malformed = evaluation;
    malformed.proposal.command.command_digest = "tampered".to_owned();
    let error = twine_core::SolanaPaperAdapter::new()
        .execute(
            &malformed,
            &registry,
            1_900_000_001,
            simulation_input(14_500),
            "unused-trusted-digest",
            false,
        )
        .expect_err("tampered proposals must fail closed");
    assert_eq!(error, twine_core::PaperAdapterError::InvalidProposal);
}

#[test]
fn paper_adapter_rejects_incorrect_trusted_digest() {
    let (evaluation, registry) = approved_evaluation();
    let wrong_digest = "0000000000000000000000000000000000000000000000000000000000000000";

    let error = twine_core::SolanaPaperAdapter::new()
        .execute(
            &evaluation,
            &registry,
            1_900_000_001,
            simulation_input(14_500),
            wrong_digest,
            false,
        )
        .expect_err("incorrect trusted digest must fail closed");
    assert_eq!(error, twine_core::PaperAdapterError::InvalidAudit);
}

#[test]
fn paper_adapter_rejects_revoked_adapter() {
    let (evaluation, registry) = approved_evaluation();
    let trusted_digest = expected_paper_audit(&evaluation, 14_500).computed_export_digest();

    let error = twine_core::SolanaPaperAdapter::new()
        .execute(
            &evaluation,
            &registry,
            1_900_000_001,
            simulation_input(14_500),
            &trusted_digest,
            true,
        )
        .expect_err("revoked adapter must fail closed");
    assert_eq!(error, twine_core::PaperAdapterError::InvalidAudit);
}

#[test]
fn paper_scenario_replays_audit_export_and_rejects_tampering() {
    let (evaluation, registry) = approved_evaluation();
    let expected = expected_paper_audit(&evaluation, 14_500);
    let trusted_digest = expected.computed_export_digest();
    let result = twine_core::SolanaPaperAdapter::new()
        .execute(
            &evaluation,
            &registry,
            1_900_000_001,
            simulation_input(14_500),
            &trusted_digest,
            false,
        )
        .expect("paper scenario should produce an audited fill");

    let encoded = serde_json::to_vec(&result.audit).expect("audit export should serialize");
    let replayed: AuditExport =
        serde_json::from_slice(&encoded).expect("audit export should deserialize");
    assert_eq!(replayed, result.audit);
    replayed
        .validate(
            SupportedVersions::CURRENT,
            1_900_000_001,
            &registry,
            &trusted_digest,
            false,
        )
        .expect("replayed paper evidence should validate");

    let mut tampered = replayed;
    tampered.events[1].event_id = "tampered-execution".to_owned();
    assert!(tampered
        .validate(
            SupportedVersions::CURRENT,
            1_900_000_001,
            &registry,
            &trusted_digest,
            false,
        )
        .is_err());
}

#[test]
fn paper_executions_require_equivalent_replay_evidence() {
    let (evaluation, registry) = approved_evaluation();
    let expected = expected_paper_audit(&evaluation, 14_500);
    let trusted_digest = expected.computed_export_digest();
    let adapter = twine_core::SolanaPaperAdapter::new();
    let first = adapter
        .execute(
            &evaluation,
            &registry,
            1_900_000_001,
            simulation_input(14_500),
            &trusted_digest,
            false,
        )
        .unwrap();
    let second = adapter
        .execute(
            &evaluation,
            &registry,
            1_900_000_001,
            simulation_input(14_500),
            &trusted_digest,
            false,
        )
        .unwrap();

    assert!(first.equivalent_to(&second, &registry, 1_900_000_001, &trusted_digest));
}

#[test]
fn paper_replay_equivalence_rejects_tampered_audit_evidence() {
    let (evaluation, registry) = approved_evaluation();
    let expected = expected_paper_audit(&evaluation, 14_500);
    let trusted_digest = expected.computed_export_digest();
    let adapter = twine_core::SolanaPaperAdapter::new();
    let first = adapter
        .execute(
            &evaluation,
            &registry,
            1_900_000_001,
            simulation_input(14_500),
            &trusted_digest,
            false,
        )
        .unwrap();
    let mut tampered = first.clone();
    tampered.audit.events[1].event_id = "tampered-execution".to_owned();

    assert!(!first.equivalent_to(&tampered, &registry, 1_900_000_001, &trusted_digest));
}

#[test]
fn paper_adapter_has_no_live_network_or_credential_boundary() {
    assert_eq!(
        std::mem::size_of::<twine_core::SolanaPaperAdapter>(),
        0,
        "paper adapter must remain a zero-state, keyless boundary"
    );
}
