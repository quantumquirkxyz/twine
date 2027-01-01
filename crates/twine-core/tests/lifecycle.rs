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
        max_exposure_minor: 10_000,
        max_slippage_basis_points: 50,
        max_leverage_ratio_basis_points: 100,
        max_loss_minor: 1_000,
        max_concurrent_actions: 5,
        stale_data_max_age_seconds: 300,
    }
}

#[test]
fn scoped_lifecycle_requires_approval_and_records_reasoned_rejection() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("grant-1", grant(), "operator-issued")
        .unwrap();
    let mut roles = BTreeSet::new();
    roles.insert("trader".to_owned());
    lifecycle
        .register_action(action(ApprovalRequirement {
            quorum: 2,
            allowed_roles: roles,
            independent_review_required: true,
        }))
        .unwrap();
    lifecycle.register_trusted_role("trader").unwrap();

    assert_eq!(
        lifecycle.authorize("action-1", "grant-1", 1_000),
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
    assert_eq!(lifecycle.authorize("action-1", "grant-1", 1_000), Ok(()));
    assert!(lifecycle.events().unwrap().iter().any(|event| matches!(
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
        .issue("grant-1", grant(), "operator-issued")
        .unwrap();
    lifecycle
        .register_action(action(ApprovalRequirement::none()))
        .unwrap();
    lifecycle.revoke("grant-1", "incident-revocation").unwrap();
    assert_eq!(
        lifecycle.authorize("action-1", "grant-1", 1_000),
        Err(LifecycleReason::CapabilityRevoked)
    );

    lifecycle.issue("grant-2", grant(), "replacement").unwrap();
    lifecycle
        .activate_kill_switch("global", "emergency-stop")
        .unwrap();
    assert_eq!(
        lifecycle.authorize("action-1", "grant-2", 1_000),
        Err(LifecycleReason::KillSwitchActive)
    );
    assert!(lifecycle.events().unwrap().iter().any(|event| matches!(
        event,
        LifecycleEvent::KillSwitchActivated { switch_id, .. } if switch_id == "global"
    )));
}

#[test]
fn delegation_cannot_expand_scope_or_lifetime() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("parent", grant(), "operator-issued")
        .unwrap();

    let mut child = grant();
    child.expires_at_epoch_seconds = 2_001;
    assert_eq!(
        lifecycle.delegate("parent", "child", child, 1_000, "delegated"),
        Err(LifecycleReason::InvalidDelegation)
    );

    let mut expired = grant();
    expired.expires_at_epoch_seconds = 1_500;
    lifecycle
        .delegate("parent", "child", expired, 1_000, "delegated")
        .unwrap();
    assert_eq!(
        lifecycle.authorize("missing-action", "child", 1_000),
        Err(LifecycleReason::UnknownAction)
    );
}

#[test]
fn duplicate_action_and_unbounded_capability_fail_closed() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .register_action(action(ApprovalRequirement::none()))
        .unwrap();
    assert_eq!(
        lifecycle.register_action(action(ApprovalRequirement::none())),
        Err(LifecycleReason::ActionAlreadyExists)
    );

    let mut unbounded = grant();
    unbounded.agent_id = "x".repeat(129);
    assert_eq!(
        lifecycle.issue("unbounded", unbounded, "operator-issued"),
        Err(LifecycleReason::InvalidScope)
    );
}

#[test]
fn lifecycle_export_validates_digest_and_schema_version() {
    let lifecycle = CapabilityLifecycle::default();
    lifecycle
        .issue("grant-1", grant(), "operator-issued")
        .unwrap();
    let events = lifecycle.events().unwrap();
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
fn lifecycle_export_rejects_empty_events() {
    let export = LifecycleAuditExport::new("export-empty", vec![]);
    assert_eq!(export.validate(None), Err(LifecycleReason::InvalidScope));
}
