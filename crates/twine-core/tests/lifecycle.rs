use std::collections::BTreeSet;

use twine_core::{
    Approval, ApprovalRequirement, CapabilityGrant, CapabilityLifecycle, CommandScope,
    ExecutionMode, LifecycleAuditExport, LifecycleEvent, LifecycleReason, RiskAction,
};

fn scope() -> CommandScope {
    CommandScope {
        agent_id: "agent-1".to_owned(),
        strategy_id: "strategy-1".to_owned(),
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        mode: ExecutionMode::Paper,
        snapshot_id: "snapshot-1".to_owned(),
    }
}

fn grant() -> CapabilityGrant {
    CapabilityGrant {
        agent_id: "agent-1".to_owned(),
        strategy_id: "strategy-1".to_owned(),
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: 2_000,
        revoked: false,
    }
}

fn action(requirement: ApprovalRequirement) -> RiskAction {
    RiskAction {
        action_id: "action-1".to_owned(),
        scope: scope(),
        action: "submit_order".to_owned(),
        expires_at_epoch_seconds: 1_500,
        approval_requirement: requirement,
        approvals: vec![],
        exposure_minor: 1,
        max_exposure_minor: 10_000,
        max_slippage_basis_points: 0,
        max_leverage_ratio_basis_points: 0,
        max_loss_minor: 0,
        max_concurrent_actions: 1,
        stale_data_max_age_seconds: 0,
    }
}

fn risk_action(requirement: ApprovalRequirement) -> RiskAction {
    let mut action = action(requirement);
    action.max_slippage_basis_points = 50;
    action.max_leverage_ratio_basis_points = 100;
    action.max_loss_minor = 1_000;
    action.stale_data_max_age_seconds = 300;
    action
}

#[test]
fn scoped_lifecycle_requires_approval_and_records_reasoned_rejection() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    let mut roles = BTreeSet::new();
    roles.insert("trader".to_owned());
    lifecycle
        .register_action(
            "root",
            action(ApprovalRequirement {
                quorum: 2,
                allowed_roles: roles,
                independent_review_required: true,
            }),
        )
        .unwrap();
    lifecycle.register_trusted_role("root", "trader").unwrap();
    lifecycle
        .register_trusted_operator("root", "operator-a")
        .unwrap();
    lifecycle
        .register_trusted_operator("root", "operator-b")
        .unwrap();
    lifecycle
        .register_trusted_operator("root", "operator-1")
        .unwrap();
    lifecycle
        .register_trusted_role("operator-a", "trader")
        .unwrap();
    lifecycle
        .register_trusted_role("operator-b", "trader")
        .unwrap();

    assert_eq!(
        lifecycle.authorize_attempt(
            "action-1",
            "attempt-1",
            "grant-1",
            1_000,
            None,
            None,
            None,
            None
        ),
        Err(LifecycleReason::IndependentReviewRequired)
    );
    lifecycle
        .approve(
            Approval {
                approval_id: "approval-1".to_owned(),
                action_id: "action-1".to_owned(),
                approver_id: "operator-a".to_owned(),
                role: "trader".to_owned(),
                expires_at_epoch_seconds: 1_400,
            },
            "first-review",
        )
        .unwrap();
    lifecycle
        .approve(
            Approval {
                approval_id: "approval-2".to_owned(),
                action_id: "action-1".to_owned(),
                approver_id: "operator-b".to_owned(),
                role: "trader".to_owned(),
                expires_at_epoch_seconds: 1_400,
            },
            "independent-review",
        )
        .unwrap();
    assert_eq!(
        lifecycle.authorize("action-1", "grant-1", 1_000, None, None, None, None),
        Ok(())
    );
    assert!(lifecycle
        .events("root")
        .unwrap()
        .iter()
        .any(|event| matches!(
            event,
            LifecycleEvent::ActionRejected {
                reason: LifecycleReason::IndependentReviewRequired,
                ..
            }
        )));
}

#[test]
fn revocation_and_kill_switch_block_retries_and_emit_evidence() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action("root", action(ApprovalRequirement::none()))
        .unwrap();
    lifecycle
        .register_trusted_operator("root", "operator-1")
        .unwrap();
    lifecycle
        .revoke("operator-1", "grant-1", "incident-revocation")
        .unwrap();
    assert_eq!(
        lifecycle.authorize("action-1", "grant-1", 1_000, None, None, None, None),
        Err(LifecycleReason::CapabilityRevoked)
    );

    lifecycle
        .issue("root", "grant-2", grant(), "replacement")
        .unwrap();
    lifecycle
        .activate_kill_switch("operator-1", "global", "emergency-stop")
        .unwrap();
    assert_eq!(
        lifecycle.authorize("action-1", "grant-2", 1_000, None, None, None, None),
        Err(LifecycleReason::KillSwitchActive)
    );
    assert!(lifecycle
        .events("root")
        .unwrap()
        .iter()
        .any(|event| matches!(
            event,
            LifecycleEvent::KillSwitchActivated { switch_id, .. } if switch_id == "global"
        )));
}

#[test]
fn delegation_cannot_expand_scope_or_lifetime() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "parent", grant(), "operator-issued")
        .unwrap();

    let mut child = grant();
    child.expires_at_epoch_seconds = 2_001;
    assert_eq!(
        lifecycle.delegate("root", "parent", "child", child, 1_000, "delegated"),
        Err(LifecycleReason::InvalidDelegation)
    );

    let mut expired = grant();
    expired.expires_at_epoch_seconds = 1_500;
    lifecycle
        .delegate("root", "parent", "child", expired, 1_000, "delegated")
        .unwrap();
    assert_eq!(
        lifecycle.authorize("missing-action", "child", 1_000, None, None, None, None),
        Err(LifecycleReason::UnknownAction)
    );
}

#[test]
fn duplicate_action_and_unbounded_capability_fail_closed() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .register_action("root", action(ApprovalRequirement::none()))
        .unwrap();
    assert_eq!(
        lifecycle.register_action("root", action(ApprovalRequirement::none())),
        Err(LifecycleReason::ActionAlreadyExists)
    );

    let mut unbounded = grant();
    unbounded.agent_id = "x".repeat(129);
    assert_eq!(
        lifecycle.issue("root", "unbounded", unbounded, "operator-issued"),
        Err(LifecycleReason::InvalidScope)
    );
}

#[test]
fn exposure_that_cannot_be_released_is_rejected_at_registration() {
    let lifecycle = CapabilityLifecycle::default();
    let mut oversized = action(ApprovalRequirement::none());
    oversized.exposure_minor = (i64::MAX as u64) + 1;

    assert_eq!(
        lifecycle.register_action("root", oversized),
        Err(LifecycleReason::InvalidScope)
    );
}

#[test]
fn lifecycle_export_validates_digest_and_schema_version() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    let events = lifecycle.events("root").unwrap();
    let export = LifecycleAuditExport::new("export-1", events.clone());

    assert_eq!(export.validate(None), Ok(()));
    assert_eq!(export.validate(Some(&export.export_digest)), Ok(()));

    // Tampered digest fails closed.
    let mut tampered = export.clone();
    tampered.export_digest = "0".repeat(64);
    assert_eq!(tampered.validate(None), Err(LifecycleReason::InvalidScope));
    assert_eq!(
        tampered.validate(Some(&export.export_digest)),
        Err(LifecycleReason::InvalidScope)
    );

    // Wrong trusted digest fails closed.
    assert_eq!(
        export.validate(Some("wrong-digest")),
        Err(LifecycleReason::InvalidScope)
    );
}

#[test]
fn lifecycle_export_can_be_redacted_and_revalidated() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    let export = lifecycle.export_events("root", "export-1").unwrap();

    let redacted = export.redacted("audit-salt").unwrap();
    assert_ne!(redacted.events, export.events);
    assert_ne!(redacted.export_digest, export.export_digest);
    assert_eq!(redacted.validate(Some(&redacted.export_digest)), Ok(()));
    assert!(!serde_json::to_string(&redacted)
        .unwrap()
        .contains("grant-1"));
}

#[test]
fn lifecycle_export_rejects_empty_events() {
    let export = LifecycleAuditExport::new("export-empty", vec![]);
    assert_eq!(export.validate(None), Err(LifecycleReason::InvalidScope));
}

#[test]
fn lifecycle_export_requires_trusted_operator_and_bounded_export_id() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();

    assert_eq!(
        lifecycle.export_events("untrusted", "export-1"),
        Err(LifecycleReason::OperatorNotTrusted)
    );
    assert_eq!(
        lifecycle.export_events("root", "x".repeat(129)),
        Err(LifecycleReason::InvalidScope)
    );

    let export = lifecycle.export_events("root", "export-1").unwrap();
    assert_eq!(export.validate(Some(&export.export_digest)), Ok(()));
}

#[test]
fn lifecycle_export_fails_closed_when_retention_bound_is_exceeded() {
    let lifecycle = CapabilityLifecycle::default();
    for sequence in 0..=twine_core::MAX_LIFECYCLE_EXPORT_EVENTS {
        lifecycle
            .update_exposure(
                "root",
                "paper-account",
                if sequence % 2 == 0 { 1 } else { -1 },
            )
            .unwrap();
    }

    assert_eq!(
        lifecycle.export_events("root", "export-too-large"),
        Err(LifecycleReason::ExportLimitExceeded)
    );
}

#[test]
fn lifecycle_failure_injection_rejects_tampered_retry_and_records_telemetry() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action("root", action(ApprovalRequirement::none()))
        .unwrap();
    let events = lifecycle.events("root").unwrap();
    let mut injected_failure = LifecycleAuditExport::new("failure-injection", events);
    injected_failure.events.reverse();

    assert_eq!(
        injected_failure.validate(None),
        Err(LifecycleReason::InvalidScope)
    );

    lifecycle.register_trusted_role("root", "trader").unwrap();
    lifecycle
        .register_trusted_operator("root", "operator-1")
        .unwrap();
    lifecycle
        .activate_kill_switch("operator-1", "global", "retry-failure")
        .unwrap();
    assert_eq!(
        lifecycle.authorize("action-1", "grant-1", 1_000, None, None, None, None),
        Err(LifecycleReason::KillSwitchActive)
    );
    assert!(matches!(
        lifecycle.events("root").unwrap().last(),
        Some(LifecycleEvent::ActionRejected {
            reason: LifecycleReason::KillSwitchActive,
            ..
        })
    ));
}

#[test]
fn slippage_above_limit_is_denied() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action("root", risk_action(ApprovalRequirement::none()))
        .unwrap();
    lifecycle.register_trusted_role("root", "trader").unwrap();
    assert_eq!(
        lifecycle.authorize(
            "action-1",
            "grant-1",
            1_000,
            Some(75),
            Some(100),
            Some(1_000),
            Some(300)
        ),
        Err(LifecycleReason::SlippageDenied)
    );
}

#[test]
fn slippage_at_or_below_limit_is_allowed() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action("root", risk_action(ApprovalRequirement::none()))
        .unwrap();
    lifecycle.register_trusted_role("root", "trader").unwrap();
    assert_eq!(
        lifecycle.authorize(
            "action-1",
            "grant-1",
            1_000,
            Some(50),
            Some(100),
            Some(1_000),
            Some(300)
        ),
        Ok(())
    );
    lifecycle.complete_action("root", "action-1").unwrap();
}

#[test]
fn leverage_above_limit_is_denied() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action("root", risk_action(ApprovalRequirement::none()))
        .unwrap();
    lifecycle.register_trusted_role("root", "trader").unwrap();
    assert_eq!(
        lifecycle.authorize(
            "action-1",
            "grant-1",
            1_000,
            Some(50),
            Some(150),
            Some(1_000),
            Some(300)
        ),
        Err(LifecycleReason::LeverageDenied)
    );
}

#[test]
fn loss_above_limit_is_denied() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action("root", risk_action(ApprovalRequirement::none()))
        .unwrap();
    lifecycle.register_trusted_role("root", "trader").unwrap();
    assert_eq!(
        lifecycle.authorize(
            "action-1",
            "grant-1",
            1_000,
            Some(50),
            Some(100),
            Some(1_500),
            Some(300)
        ),
        Err(LifecycleReason::LossLimitDenied)
    );
}

#[test]
fn stale_data_above_max_age_is_denied() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action("root", risk_action(ApprovalRequirement::none()))
        .unwrap();
    lifecycle.register_trusted_role("root", "trader").unwrap();
    assert_eq!(
        lifecycle.authorize(
            "action-1",
            "grant-1",
            1_000,
            Some(50),
            Some(100),
            Some(1_000),
            Some(400)
        ),
        Err(LifecycleReason::StaleDataDenied)
    );
}

#[test]
fn exposure_at_limit_is_denied() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action("root", action(ApprovalRequirement::none()))
        .unwrap();
    lifecycle.register_trusted_role("root", "trader").unwrap();
    // Fill exposure to the limit.
    lifecycle
        .update_exposure("root", "paper-account", 10_000)
        .unwrap();
    assert_eq!(
        lifecycle.authorize_attempt(
            "action-1",
            "attempt-1",
            "grant-1",
            1_000,
            None,
            None,
            None,
            None
        ),
        Err(LifecycleReason::ExposureDenied)
    );
}

#[test]
fn completing_an_action_releases_reserved_exposure() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    let mut first = action(ApprovalRequirement::none());
    first.max_exposure_minor = 1;
    first.exposure_minor = 1;
    lifecycle.register_action("root", first).unwrap();
    lifecycle.register_trusted_role("root", "trader").unwrap();

    lifecycle
        .authorize("action-1", "grant-1", 1_000, None, None, None, None)
        .unwrap();
    lifecycle.complete_action("root", "action-1").unwrap();

    let mut second = action(ApprovalRequirement::none());
    second.action_id = "action-2".to_owned();
    second.max_exposure_minor = 1;
    second.exposure_minor = 1;
    lifecycle.register_action("root", second).unwrap();
    assert_eq!(
        lifecycle.authorize("action-2", "grant-1", 1_000, None, None, None, None),
        Ok(())
    );
}

#[test]
fn concurrency_limit_is_per_action() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action("root", action(ApprovalRequirement::none()))
        .unwrap();
    lifecycle.register_trusted_role("root", "trader").unwrap();

    // First authorization succeeds.
    assert_eq!(
        lifecycle.authorize("action-1", "grant-1", 1_000, None, None, None, None),
        Ok(())
    );
    // Same action_id already consumed; replay is denied.
    assert_eq!(
        lifecycle.authorize("action-1", "grant-1", 1_000, None, None, None, None),
        Err(LifecycleReason::ActionConsumed)
    );
    lifecycle.complete_action("root", "action-1").unwrap();
}

#[test]
fn concurrent_authorizations_use_the_configured_action_limit() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    let mut configured = action(ApprovalRequirement::none());
    configured.max_concurrent_actions = 2;
    lifecycle.register_action("root", configured).unwrap();

    assert_eq!(
        lifecycle.authorize_attempt(
            "action-1",
            "attempt-1",
            "grant-1",
            1_000,
            None,
            None,
            None,
            None
        ),
        Ok(())
    );
    assert_eq!(
        lifecycle.authorize_attempt(
            "action-1",
            "attempt-2",
            "grant-1",
            1_000,
            None,
            None,
            None,
            None
        ),
        Ok(())
    );
    assert_eq!(
        lifecycle.authorize_attempt(
            "action-1",
            "attempt-3",
            "grant-1",
            1_000,
            None,
            None,
            None,
            None
        ),
        Err(LifecycleReason::ConcurrencyLimitDenied)
    );
    assert!(matches!(
        lifecycle.events("root").unwrap().last(),
        Some(LifecycleEvent::ActionRejected {
            reason: LifecycleReason::ConcurrencyLimitDenied,
            ..
        })
    ));
}

#[test]
fn kill_switch_blocks_retry_after_activation() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("root", "grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action("root", action(ApprovalRequirement::none()))
        .unwrap();
    lifecycle.register_trusted_role("root", "trader").unwrap();
    lifecycle
        .register_trusted_operator("root", "operator-1")
        .unwrap();
    // Authorize before kill switch.
    assert_eq!(
        lifecycle.authorize("action-1", "grant-1", 1_000, None, None, None, None),
        Ok(())
    );
    lifecycle.complete_action("root", "action-1").unwrap();
    // Activate kill switch; subsequent authorization fails closed.
    lifecycle
        .activate_kill_switch("operator-1", "global", "emergency-stop")
        .unwrap();
    // A new action under the same account is blocked by the kill switch.
    let mut action2 = action(ApprovalRequirement::none());
    action2.action_id = "action-2".to_owned();
    lifecycle.register_action("root", action2).unwrap();
    assert_eq!(
        lifecycle.authorize("action-2", "grant-1", 1_000, None, None, None, None),
        Err(LifecycleReason::KillSwitchActive)
    );
}
