use twine_core::{
    ApprovalRecord, EvidenceChecklist, ReadinessEvidencePackage, ReadinessGate, ReadinessReason,
    ReadinessScope, ResidualRisk,
};

fn scope() -> ReadinessScope {
    ReadinessScope {
        deployment_target: "kubernetes/linux/self-hosted".to_owned(),
        strategy_id: "strategy-1".to_owned(),
        account: "paper-account".to_owned(),
        venue: "solana-paper".to_owned(),
        max_order_notional_minor: 10_000,
        live_enabled: false,
    }
}

fn package() -> ReadinessEvidencePackage {
    let mut package = ReadinessEvidencePackage::new(
        "package-1",
        scope(),
        EvidenceChecklist {
            deployment_rollback: true,
            key_compromise: true,
            partial_fill: true,
            duplicate_submission: true,
            chain_reorganization: true,
            emergency_shutdown: true,
            observability: true,
            incident_response: true,
        },
        vec![ResidualRisk {
            risk_id: "risk-1".to_owned(),
            owner_id: "risk-owner".to_owned(),
            description: "Paper-only rehearsal has no venue custody.".to_owned(),
            expires_at_epoch_seconds: 2_000,
        }],
        1_000,
        1_500,
    );
    package.approvals = vec![
        ApprovalRecord {
            approver_id: "owner".to_owned(),
            role: "project_owner".to_owned(),
            expires_at_epoch_seconds: 1_400,
        },
        ApprovalRecord {
            approver_id: "security".to_owned(),
            role: "security_reviewer".to_owned(),
            expires_at_epoch_seconds: 1_400,
        },
    ];
    package
}

#[test]
fn readiness_gate_requires_scoped_evidence_and_two_person_quorum() {
    let mut package = package();
    package.approvals.clear();
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_000),
        Err(ReadinessReason::ApprovalQuorumNotMet)
    );

    package.approvals = vec![
        ApprovalRecord {
            approver_id: "owner".to_owned(),
            role: "project_owner".to_owned(),
            expires_at_epoch_seconds: 1_400,
        },
        ApprovalRecord {
            approver_id: "security".to_owned(),
            role: "security_reviewer".to_owned(),
            expires_at_epoch_seconds: 1_400,
        },
    ];
    assert_eq!(ReadinessGate::evaluate(&package, 1_000), Ok(()));
}

#[test]
fn readiness_gate_fails_closed_for_incomplete_or_live_scopes() {
    let mut package = package();
    package.evidence.emergency_shutdown = false;
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_000),
        Err(ReadinessReason::EvidenceIncomplete)
    );

    let mut package = package();
    package.scope.live_enabled = true;
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_000),
        Err(ReadinessReason::LiveAuthorityDenied)
    );
}

#[test]
fn readiness_gate_rejects_expired_risk_and_duplicate_approvers() {
    let mut package = package();
    package.approvals = vec![
        ApprovalRecord {
            approver_id: "owner".to_owned(),
            role: "project_owner".to_owned(),
            expires_at_epoch_seconds: 1_400,
        },
        ApprovalRecord {
            approver_id: "owner".to_owned(),
            role: "security_reviewer".to_owned(),
            expires_at_epoch_seconds: 1_400,
        },
    ];
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_000),
        Err(ReadinessReason::IndependentReviewRequired)
    );

    let mut package = package();
    package.residual_risks[0].expires_at_epoch_seconds = 1_500;
    package.approvals = vec![
        ApprovalRecord {
            approver_id: "owner".to_owned(),
            role: "project_owner".to_owned(),
            expires_at_epoch_seconds: 1_400,
        },
        ApprovalRecord {
            approver_id: "security".to_owned(),
            role: "security_reviewer".to_owned(),
            expires_at_epoch_seconds: 1_400,
        },
    ];
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_600),
        Err(ReadinessReason::ResidualRiskExpired)
    );
}

#[test]
fn readiness_package_digest_detects_tampering() {
    let package = package();
    let digest = package.package_digest.clone();
    assert_eq!(package.validate(Some(&digest), 1_000), Ok(()));

    let mut tampered = package;
    tampered.scope.account = "other-account".to_owned();
    assert_eq!(
        tampered.validate(Some(&digest), 1_000),
        Err(ReadinessReason::EvidenceIntegrityFailure)
    );
}
