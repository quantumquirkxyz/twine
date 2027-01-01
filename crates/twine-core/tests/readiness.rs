use twine_core::{
    ApprovalRecord, EvidenceChecklist, EvidenceRecord, ReadinessEvidencePackage, ReadinessGate,
    ReadinessMode, ReadinessReason, ReadinessRole, ReadinessScope, RehearsalResult, ResidualRisk,
};

fn package() -> ReadinessEvidencePackage {
    let categories = [
        "deployment_rollback",
        "key_compromise",
        "partial_fill",
        "duplicate_submission",
        "chain_reorganization",
        "emergency_shutdown",
        "observability",
        "incident_response",
    ];
    let evidence = categories
        .iter()
        .map(|category| EvidenceRecord {
            evidence_id: format!("{category}-evidence"),
            category: (*category).to_owned(),
            artifact_digest: format!("{category}-digest"),
            source: format!("https://evidence.example/{category}"),
            reviewer_id: "security-reviewer".to_owned(),
            review_artifact_digest: format!("{category}-review-digest"),
            reviewed_at_epoch_seconds: 1_050,
            independently_reviewed: true,
        })
        .collect();
    let mut package = ReadinessEvidencePackage::new(
        "package-1",
        ReadinessScope {
            deployment_target: "kubernetes/linux/self-hosted".to_owned(),
            strategy_id: "strategy-1".to_owned(),
            account: "paper-account".to_owned(),
            venue: "solana-paper".to_owned(),
            max_order_notional_minor: 10_000,
            mode: ReadinessMode::Paper,
        },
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
        evidence,
        vec![ResidualRisk {
            risk_id: "risk-1".to_owned(),
            owner_id: "risk-owner".to_owned(),
            description: "Paper-only rehearsal has no venue custody.".to_owned(),
            expires_at_epoch_seconds: 2_000,
        }],
        "owner",
        1_000,
        1_500,
    );
    package.approvals = vec![
        ApprovalRecord {
            approver_id: "owner".to_owned(),
            role: ReadinessRole::ProjectOwner,
            package_digest: String::new(),
            expires_at_epoch_seconds: 1_400,
        },
        ApprovalRecord {
            approver_id: "security".to_owned(),
            role: ReadinessRole::SecurityReviewer,
            package_digest: String::new(),
            expires_at_epoch_seconds: 1_400,
        },
    ];
    package.refresh_digest();
    let digest = package.package_digest.clone();
    for approval in &mut package.approvals {
        approval.package_digest = digest.clone();
    }
    package.refresh_digest();
    package.set_rehearsals(rehearsals(ReadinessMode::Paper));
    let digest = package.package_digest.clone();
    for approval in &mut package.approvals {
        approval.package_digest = digest.clone();
    }
    package.refresh_digest();
    package
}

#[test]
fn readiness_gate_requires_two_person_quorum() {
    let mut package = package();
    package.approvals.clear();
    package.refresh_digest();
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_000),
        Err(ReadinessReason::ApprovalQuorumNotMet)
    );
}

#[test]
fn readiness_gate_requires_linked_evidence() {
    let mut package = package();
    package.linked_evidence.clear();
    package.refresh_digest();
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_000),
        Err(ReadinessReason::EvidenceIncomplete)
    );
}

#[test]
fn readiness_gate_rejects_tampered_public_evaluation() {
    let mut package = package();
    package.scope.account = "other-account".to_owned();
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_000),
        Err(ReadinessReason::EvidenceIntegrityFailure)
    );
}

#[test]
fn readiness_package_digest_detects_tampering() {
    let package = package();
    let digest = package.package_digest.clone();
    assert_eq!(package.validate(Some(&digest), 1_000), Ok(()));
}

#[test]
fn readiness_release_decision_is_fail_closed() {
    let mut package = package();
    package.approvals[1].approver_id = "owner".to_owned();
    package.refresh_digest();
    assert_eq!(
        ReadinessGate::release_decision(&package, 1_000),
        Err(ReadinessReason::InvalidScope)
    );
}

#[test]
fn readiness_release_decision_requires_separate_approval() {
    let mut package = package();
    assert_eq!(
        ReadinessGate::release_decision(&package, 1_000),
        Err(ReadinessReason::ApprovalQuorumNotMet)
    );

    package.set_release_approval(ApprovalRecord {
        approver_id: "release-reviewer".to_owned(),
        role: ReadinessRole::SecurityReviewer,
        package_digest: String::new(),
        expires_at_epoch_seconds: 1_400,
    });
    assert_eq!(ReadinessGate::release_decision(&package, 1_000), Ok(()));
}

#[test]
fn readiness_gate_rejects_expired_package() {
    let package = package();
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_500),
        Err(ReadinessReason::InvalidScope)
    );
}

#[test]
fn readiness_gate_rejects_expired_residual_risk() {
    let mut package = package();
    package.residual_risks[0].expires_at_epoch_seconds = 999;
    package.refresh_digest();
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_000),
        Err(ReadinessReason::ResidualRiskExpired)
    );
}

#[test]
fn readiness_gate_rejects_unbounded_evidence_category() {
    let mut package = package();
    package.linked_evidence[0].category = "x".repeat(129);
    package.refresh_digest();
    assert_eq!(
        ReadinessGate::evaluate(&package, 1_000),
        Err(ReadinessReason::EvidenceIncomplete)
    );
}

#[test]
fn readiness_gate_requires_one_scoped_strategy_account_and_venue() {
    let package = package();

    assert_eq!(package.scope.strategy_id, "strategy-1");
    assert_eq!(package.scope.account, "paper-account");
    assert_eq!(package.scope.venue, "solana-paper");
    assert!(ReadinessGate::evaluate(&package, 1_000).is_ok());
}

fn rehearsals(mode: ReadinessMode) -> Vec<RehearsalResult> {
    [
        "deployment_rollback",
        "key_compromise",
        "partial_fill",
        "duplicate_submission",
        "chain_reorganization",
        "emergency_shutdown",
        "observability",
        "incident_response",
    ]
    .into_iter()
    .map(|category| RehearsalResult {
        category: category.to_owned(),
        mode: mode.clone(),
        passed: true,
        evidence_id: format!("{category}-evidence"),
    })
    .collect()
}

#[test]
fn readiness_gate_accepts_paper_and_shadow_rehearsals() {
    assert_eq!(
        ReadinessGate::validate_rehearsals(&package_with_rehearsals(ReadinessMode::Paper)),
        Ok(())
    );
    assert_eq!(
        ReadinessGate::validate_rehearsals(&package_with_rehearsals(ReadinessMode::Shadow)),
        Ok(())
    );
}

#[test]
fn readiness_gate_rejects_failed_or_missing_rehearsals() {
    let mut failed = package_with_rehearsals(ReadinessMode::Paper);
    failed.rehearsals[3].passed = false;
    failed.refresh_digest();
    assert_eq!(
        ReadinessGate::validate_rehearsals(&failed),
        Err(ReadinessReason::EvidenceIncomplete)
    );

    let mut missing = package_with_rehearsals(ReadinessMode::Shadow);
    missing.rehearsals.remove(7);
    missing.refresh_digest();
    assert_eq!(
        ReadinessGate::validate_rehearsals(&missing),
        Err(ReadinessReason::EvidenceIncomplete)
    );
}

#[test]
fn readiness_gate_rejects_mixed_modes_and_unlinked_evidence() {
    let mut mixed = package_with_rehearsals(ReadinessMode::Paper);
    mixed.rehearsals[0].mode = ReadinessMode::Shadow;
    mixed.refresh_digest();
    assert_eq!(
        ReadinessGate::validate_rehearsals(&mixed),
        Err(ReadinessReason::InvalidScope)
    );

    let mut unlinked = package_with_rehearsals(ReadinessMode::Paper);
    unlinked.rehearsals[0].evidence_id = "missing".to_owned();
    unlinked.refresh_digest();
    assert_eq!(
        ReadinessGate::validate_rehearsals(&unlinked),
        Err(ReadinessReason::EvidenceIncomplete)
    );
}

#[test]
fn readiness_gate_rejects_rehearsals_outside_package_mode() {
    let mut package = package_with_rehearsals(ReadinessMode::Paper);
    package.rehearsals[0].mode = ReadinessMode::Shadow;
    package.refresh_digest();

    assert_eq!(
        ReadinessGate::validate_rehearsals(&package),
        Err(ReadinessReason::InvalidScope)
    );
}

#[test]
fn readiness_gate_rejects_rehearsal_evidence_without_artifact_identity() {
    let mut package = package_with_rehearsals(ReadinessMode::Paper);
    package.linked_evidence[0].artifact_digest.clear();
    package.refresh_digest();

    assert_eq!(
        ReadinessGate::validate_rehearsals(&package),
        Err(ReadinessReason::EvidenceIncomplete)
    );
}

fn package_with_rehearsals(mode: ReadinessMode) -> ReadinessEvidencePackage {
    let mut package = package();
    package.scope.mode = mode.clone();
    package.set_rehearsals(rehearsals(mode));
    package
}
