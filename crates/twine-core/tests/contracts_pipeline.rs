use twine_core::{
    AcceptanceEvidence, AuditEvent, AuditExport, AuthorizationGrant, CapabilityGrant, Command,
    CommandEnvelope, CommandScope, DecisionOutcome, DecisionPipeline, Event, ExecutionMode,
    NonceRegistry, OrderSide, PolicyDecision, Proposal, RejectionReason, RiskDecision, SubmitOrder,
    SupportedVersions, ValidationContext, CURRENT_SCHEMA_VERSION,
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
fn fixed_contract_fixture_is_reproducible_across_json_round_trips() {
    let original = command();
    let encoded = serde_json::to_string(&original).expect("command serializes");
    let decoded: CommandEnvelope = serde_json::from_str(&encoded).expect("command deserializes");

    assert_eq!(decoded, original);
    assert_eq!(decoded.computed_command_digest(), original.command_digest);

    let fixture = pipeline_fixture();
    let evaluation = evaluate_pipeline(
        &fixture,
        fixture.context(),
        "proposal-replay",
        "decision-replay",
    );
    let audit = evaluation.audit_event("event-replay");
    let replayed_audit: AuditEvent =
        serde_json::from_str(&serde_json::to_string(&audit).expect("audit serializes"))
            .expect("audit deserializes");
    assert_eq!(replayed_audit, audit);
    assert_eq!(
        replayed_audit.validate_against(
            SupportedVersions::CURRENT,
            &evaluation.proposal,
            &evaluation.decision,
            1_800_000_000,
            None,
            &fixture.registry,
        ),
        Ok(())
    );
}

#[test]
fn decision_pipeline_derives_auditable_acceptance_from_one_input() {
    let fixture = pipeline_fixture();
    let result = evaluate_pipeline(
        &fixture,
        fixture.context(),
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
            &fixture.registry,
        ),
        Ok(())
    );
    assert_eq!(audit.correlation_id, result.proposal.correlation_id);
}

struct PipelineFixture {
    command: CommandEnvelope,
    policy: PolicyDecision,
    risk: RiskDecision,
    capability: CapabilityGrant,
    authorization: AuthorizationGrant,
    registry: NonceRegistry,
}

fn pipeline_fixture() -> PipelineFixture {
    let command = command();
    PipelineFixture {
        policy: PolicyDecision {
            decision_id: "policy-pipeline".to_owned(),
            allowed: true,
            command_digest: command.command_digest.clone(),
            input_snapshot_digest: command.input_snapshot_digest.clone(),
            scope: command.scope.clone(),
            correlation_id: command.correlation_id.clone(),
            expires_at_epoch_seconds: 2_000_000_000,
            revoked: false,
        },
        risk: RiskDecision {
            decision_id: "risk-pipeline".to_owned(),
            allowed: true,
            command_digest: command.command_digest.clone(),
            input_snapshot_digest: command.input_snapshot_digest.clone(),
            scope: command.scope.clone(),
            correlation_id: command.correlation_id.clone(),
            expires_at_epoch_seconds: 2_000_000_000,
            revoked: false,
        },
        capability: CapabilityGrant {
            agent_id: "agent-integration".to_owned(),
            strategy_id: "strategy-integration".to_owned(),
            account: "paper-account".to_owned(),
            venue: "solana-paper".to_owned(),
            action: "submit_order".to_owned(),
            expires_at_epoch_seconds: 2_000_000_000,
            revoked: false,
        },
        authorization: AuthorizationGrant {
            account: "paper-account".to_owned(),
            venue: "solana-paper".to_owned(),
            action: "submit_order".to_owned(),
            expires_at_epoch_seconds: 2_000_000_000,
            revoked: false,
        },
        command,
        registry: NonceRegistry::default(),
    }
}

impl PipelineFixture {
    fn context(&self) -> ValidationContext<'_> {
        ValidationContext {
            now_epoch_seconds: 1_800_000_000,
            expected_account: "paper-account",
            expected_venue: "solana-paper",
            expected_mode: ExecutionMode::Paper,
            expected_snapshot_digest: "snapshot-digest-integration",
            expected_command_digest: &self.command.command_digest,
            nonce_seen: false,
            revoked: false,
            policy: Some(&self.policy),
            risk: Some(&self.risk),
            capability: Some(&self.capability),
            authorization: Some(&self.authorization),
        }
    }
}

fn evaluate_pipeline(
    fixture: &PipelineFixture,
    context: ValidationContext<'_>,
    proposal_id: &str,
    decision_id: &str,
) -> twine_core::PipelineEvaluation {
    DecisionPipeline::new(SupportedVersions::CURRENT, context, &fixture.registry).evaluate(
        fixture.command.clone(),
        proposal_id,
        decision_id,
    )
}

fn assert_pipeline_rejection(
    fixture: &PipelineFixture,
    context: ValidationContext<'_>,
    expected: RejectionReason,
    validation_now: u64,
) {
    let result = evaluate_pipeline(fixture, context, "proposal-rejected", "decision-rejected");
    let audit = result.audit_event("event-rejected");
    assert_eq!(
        result.decision.outcome,
        DecisionOutcome::Rejected {
            reason: expected.clone(),
        }
    );
    assert_eq!(
        audit.validate_against(
            SupportedVersions::CURRENT,
            &result.proposal,
            &result.decision,
            validation_now,
            None,
            &fixture.registry,
        ),
        Ok(())
    );
}

#[test]
fn decision_pipeline_fails_closed_for_integrity_and_authority_failures() {
    let fixture = pipeline_fixture();

    let mut context = fixture.context();
    context.now_epoch_seconds = 1_900_000_000;
    assert_pipeline_rejection(&fixture, context, RejectionReason::Expired, 1_900_000_000);

    let mut context = fixture.context();
    context.revoked = true;
    assert_pipeline_rejection(&fixture, context, RejectionReason::Revoked, 1_800_000_000);

    let mut context = fixture.context();
    context.expected_snapshot_digest = "other-snapshot";
    assert_pipeline_rejection(
        &fixture,
        context,
        RejectionReason::StaleSnapshot,
        1_800_000_000,
    );

    let mut context = fixture.context();
    context.expected_command_digest = "other-command";
    assert_pipeline_rejection(
        &fixture,
        context,
        RejectionReason::DigestMismatch,
        1_800_000_000,
    );

    let mut context = fixture.context();
    context.capability = None;
    assert_pipeline_rejection(
        &fixture,
        context,
        RejectionReason::CapabilityDenied,
        1_800_000_000,
    );

    let mut context = fixture.context();
    let mismatched_capability = CapabilityGrant {
        action: "cancel_order".to_owned(),
        ..fixture.capability.clone()
    };
    context.capability = Some(&mismatched_capability);
    let result = evaluate_pipeline(
        &fixture,
        context,
        "proposal-capability-mismatch",
        "decision-capability-mismatch",
    );
    assert_eq!(
        result.decision.outcome,
        DecisionOutcome::Rejected {
            reason: RejectionReason::CapabilityDenied,
        }
    );

    let mut context = fixture.context();
    let mismatched_authorization = AuthorizationGrant {
        venue: "other-venue".to_owned(),
        ..fixture.authorization.clone()
    };
    context.authorization = Some(&mismatched_authorization);
    let result = evaluate_pipeline(
        &fixture,
        context,
        "proposal-authorization-mismatch",
        "decision-authorization-mismatch",
    );
    assert_eq!(
        result.decision.outcome,
        DecisionOutcome::Rejected {
            reason: RejectionReason::AuthorizationDenied,
        }
    );

    let mut context = fixture.context();
    context.authorization = None;
    assert_pipeline_rejection(
        &fixture,
        context,
        RejectionReason::AuthorizationDenied,
        1_800_000_000,
    );

    let mut context = fixture.context();
    context.expected_account = "other-account";
    assert_pipeline_rejection(
        &fixture,
        context,
        RejectionReason::InvalidScope,
        1_800_000_000,
    );
}

#[test]
fn decision_pipeline_rejects_unsupported_versions_and_duplicate_nonces() {
    let fixture = pipeline_fixture();
    let mut unsupported = fixture.command.clone();
    unsupported.schema_version = CURRENT_SCHEMA_VERSION + 1;
    unsupported.command_digest = unsupported.computed_command_digest();
    let unsupported_result = DecisionPipeline::new(
        SupportedVersions::CURRENT,
        fixture.context(),
        &fixture.registry,
    )
    .evaluate(unsupported, "proposal-version", "decision-version");
    assert_eq!(
        unsupported_result.decision.outcome,
        DecisionOutcome::Rejected {
            reason: RejectionReason::UnsupportedVersion {
                requested: CURRENT_SCHEMA_VERSION + 1,
                supported_minimum: CURRENT_SCHEMA_VERSION,
                supported_maximum: CURRENT_SCHEMA_VERSION,
            },
        }
    );

    let first = evaluate_pipeline(
        &fixture,
        fixture.context(),
        "proposal-first",
        "decision-first",
    );
    assert_eq!(first.decision.outcome, DecisionOutcome::Approved);
    let second = evaluate_pipeline(
        &fixture,
        fixture.context(),
        "proposal-second",
        "decision-second",
    );
    assert_eq!(
        second.decision.outcome,
        DecisionOutcome::Rejected {
            reason: RejectionReason::DuplicateNonce,
        }
    );
}

#[test]
fn decision_pipeline_rejection_event_preserves_audit_correlation() {
    let fixture = pipeline_fixture();
    let mut context = fixture.context();
    context.policy = None;
    let result = evaluate_pipeline(&fixture, context, "proposal-denied", "decision-denied");
    let audit = result.audit_event("event-denied");
    assert_eq!(audit.correlation_id, result.proposal.correlation_id);
    assert!(audit.preceding_acceptance.is_none());
}

#[test]
fn rejected_policy_pipeline_produces_auditable_decision() {
    let fixture = pipeline_fixture();
    let mut context = fixture.context();
    context.policy = None;
    let result = evaluate_pipeline(&fixture, context, "proposal-rejected", "decision-rejected");
    let audit = result.audit_event("event-rejected");
    assert_eq!(
        result.decision.outcome,
        DecisionOutcome::Rejected {
            reason: RejectionReason::PolicyDenied,
        }
    );
    assert_eq!(
        audit.validate_against(
            SupportedVersions::CURRENT,
            &result.proposal,
            &result.decision,
            1_800_000_000,
            None,
            &fixture.registry,
        ),
        Ok(())
    );
}

#[test]
fn decision_pipeline_fails_closed_and_derives_matching_rejection_event() {
    let fixture = pipeline_fixture();
    let mut context = fixture.context();
    context.policy = None;
    assert_pipeline_rejection(
        &fixture,
        context,
        RejectionReason::PolicyDenied,
        1_800_000_000,
    );
}

#[test]
fn decision_pipeline_fixture_keeps_scope_bound_grants() {
    let fixture = pipeline_fixture();
    assert_eq!(fixture.capability.account, fixture.command.scope.account);
    assert_eq!(fixture.authorization.venue, fixture.command.scope.venue);
}

fn execution_audit_event(acceptance: &AuditEvent) -> AuditEvent {
    AuditEvent {
        schema_version: acceptance.schema_version,
        sequence: 2,
        event_id: format!("{}:execution", acceptance.event_id),
        proposal_id: acceptance.proposal_id.clone(),
        decision_id: acceptance.decision_id.clone(),
        command_id: acceptance.command_id.clone(),
        correlation_id: acceptance.correlation_id.clone(),
        scope: acceptance.scope.clone(),
        nonce: acceptance.nonce,
        command_digest: acceptance.command_digest.clone(),
        input_snapshot_digest: acceptance.input_snapshot_digest.clone(),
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
            schema_version: acceptance.schema_version,
            command_id: acceptance.command_id.clone(),
            correlation_id: acceptance.correlation_id.clone(),
            outcome: twine_core::ExecutionOutcome {
                filled_quantity: 1,
                average_price_minor: Some(14_000),
            },
        },
    }
}

#[test]
fn audit_export_replays_and_rejects_tampering() {
    let fixture = pipeline_fixture();
    let result = evaluate_pipeline(
        &fixture,
        fixture.context(),
        "proposal-export",
        "decision-export",
    );
    let acceptance = result.audit_event("event-export");
    let execution = execution_audit_event(&acceptance);
    let export = AuditExport::new(
        "export-integration",
        result.proposal.clone(),
        result.decision.clone(),
        vec![acceptance, execution],
    );
    assert_eq!(
        export.validate(
            SupportedVersions::CURRENT,
            1_800_000_000,
            &fixture.registry,
            &export.export_digest,
            false,
        ),
        Ok(())
    );

    let replayed: AuditExport =
        serde_json::from_str(&serde_json::to_string(&export).unwrap()).unwrap();
    assert_eq!(
        replayed.validate(
            SupportedVersions::CURRENT,
            1_800_000_000,
            &fixture.registry,
            &export.export_digest,
            false,
        ),
        Ok(())
    );

    let mut tampered = replayed;
    tampered.events[1].sequence = 3;
    assert_eq!(
        tampered.validate(
            SupportedVersions::CURRENT,
            1_800_000_000,
            &fixture.registry,
            &export.export_digest,
            false,
        ),
        Err(RejectionReason::DigestMismatch)
    );
    tampered.export_digest = tampered.computed_export_digest();
    assert_eq!(
        tampered.validate(
            SupportedVersions::CURRENT,
            1_800_000_000,
            &fixture.registry,
            &export.export_digest,
            false,
        ),
        Err(RejectionReason::DigestMismatch)
    );
}

#[test]
fn audit_export_rejects_duplicate_event_ids() {
    let fixture = pipeline_fixture();
    let result = evaluate_pipeline(
        &fixture,
        fixture.context(),
        "proposal-export-failure",
        "decision-export-failure",
    );
    let acceptance = result.audit_event("event-export-failure");
    let export = AuditExport::new(
        "export-duplicate",
        result.proposal,
        result.decision,
        vec![acceptance.clone(), acceptance],
    );
    assert_eq!(
        export.validate(
            SupportedVersions::CURRENT,
            1_800_000_000,
            &fixture.registry,
            &export.export_digest,
            false,
        ),
        Err(RejectionReason::DuplicateNonce)
    );
}

#[test]
fn audit_export_preserves_rejected_failure_evidence() {
    let fixture = pipeline_fixture();
    let mut context = fixture.context();
    context.policy = None;
    let result = evaluate_pipeline(
        &fixture,
        context,
        "proposal-export-rejected",
        "decision-export-rejected",
    );
    let audit = result.audit_event("event-export-rejected");
    let export = AuditExport::new(
        "export-rejected",
        result.proposal,
        result.decision,
        vec![audit],
    );

    assert_eq!(
        export.validate(
            SupportedVersions::CURRENT,
            1_800_000_000,
            &fixture.registry,
            &export.export_digest,
            false,
        ),
        Ok(())
    );
    assert_eq!(
        export.decision.outcome,
        DecisionOutcome::Rejected {
            reason: RejectionReason::PolicyDenied,
        }
    );
}

#[test]
fn audit_export_rejects_expired_approved_decisions() {
    let fixture = pipeline_fixture();
    let result = evaluate_pipeline(
        &fixture,
        fixture.context(),
        "proposal-export-expired",
        "decision-export-expired",
    );
    let audit = result.audit_event("event-export-expired");
    let execution = execution_audit_event(&audit);
    let export = AuditExport::new(
        "export-expired",
        result.proposal,
        result.decision,
        vec![audit, execution],
    );

    assert_eq!(
        export.validate(
            SupportedVersions::CURRENT,
            2_100_000_000,
            &fixture.registry,
            &export.export_digest,
            false,
        ),
        Err(RejectionReason::Expired)
    );
}

#[test]
fn audit_export_rejects_revocation_after_approval() {
    let fixture = pipeline_fixture();
    let result = evaluate_pipeline(
        &fixture,
        fixture.context(),
        "proposal-export-revoked",
        "decision-export-revoked",
    );
    let audit = result.audit_event("event-export-revoked");
    let execution = execution_audit_event(&audit);
    let export = AuditExport::new(
        "export-revoked",
        result.proposal,
        result.decision,
        vec![audit, execution],
    );

    assert_eq!(
        export.validate(
            SupportedVersions::CURRENT,
            1_800_000_000,
            &fixture.registry,
            &export.export_digest,
            false,
        ),
        Ok(())
    );
    assert_eq!(
        export.validate(
            SupportedVersions::CURRENT,
            1_800_000_000,
            &fixture.registry,
            &export.export_digest,
            true,
        ),
        Err(RejectionReason::Revoked)
    );
}

#[test]
fn audit_export_rejects_truncated_approved_history() {
    let fixture = pipeline_fixture();
    let result = evaluate_pipeline(
        &fixture,
        fixture.context(),
        "proposal-export-truncated",
        "decision-export-truncated",
    );
    let audit = result.audit_event("event-export-truncated");
    let export = AuditExport::new(
        "export-truncated",
        result.proposal,
        result.decision,
        vec![audit],
    );

    assert_eq!(
        export.validate(
            SupportedVersions::CURRENT,
            1_800_000_000,
            &fixture.registry,
            &export.export_digest,
            false,
        ),
        Err(RejectionReason::MalformedCommand)
    );
}
