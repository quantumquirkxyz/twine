use twine_core::{
    AuthorizationGrant, CapabilityGrant, Command, CommandEnvelope, CommandScope, DecisionPipeline,
    ExecutionMode, NonceRegistry, OrderSide, PolicyDecision, RiskDecision, SubmitOrder,
    SupportedVersions, ValidationContext, CURRENT_SCHEMA_VERSION,
};

fn approved_evaluation() -> (twine_core::PipelineEvaluation, NonceRegistry) {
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
        input_snapshot_digest: "paper-snapshot-digest".to_owned(),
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
        expected_snapshot_digest: "paper-snapshot-digest",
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
    let result = twine_core::SolanaPaperAdapter::new()
        .execute(&evaluation, &registry, 1_900_000_001, 14_500)
        .expect("approved paper proposal should execute");

    assert_eq!(result.fill.filled_quantity, 3);
    assert_eq!(result.fill.average_price_minor, Some(14_500));
    assert_eq!(result.audit.events.len(), 2);
    assert!(result.audit.export_digest.len() > 10);
}

#[test]
fn paper_adapter_rejects_live_mode_without_credentials_or_network() {
    let (mut evaluation, registry) = approved_evaluation();
    evaluation.proposal.command.scope.mode = ExecutionMode::Backtest;

    let error = twine_core::SolanaPaperAdapter::new()
        .execute(&evaluation, &registry, 1_900_000_001, 14_500)
        .expect_err("paper adapter must reject non-paper mode");

    assert_eq!(error, twine_core::PaperAdapterError::WrongExecutionMode);
}

#[test]
fn paper_adapter_rejects_limit_price_and_malformed_decision() {
    let (evaluation, registry) = approved_evaluation();
    let error = twine_core::SolanaPaperAdapter::new()
        .execute(&evaluation, &registry, 1_900_000_001, 15_001)
        .expect_err("fill above a buy limit must be rejected");
    assert_eq!(error, twine_core::PaperAdapterError::LimitPriceExceeded);

    let mut malformed = evaluation;
    malformed.proposal.command.command_digest = "tampered".to_owned();
    let error = twine_core::SolanaPaperAdapter::new()
        .execute(&malformed, &registry, 1_900_000_001, 14_500)
        .expect_err("tampered proposals must fail closed");
    assert_eq!(error, twine_core::PaperAdapterError::InvalidProposal);
}
