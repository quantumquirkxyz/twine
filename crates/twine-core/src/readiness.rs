//! Deny-by-default evidence and approval boundary for scoped live readiness.
//!
//! This module records whether a narrowly scoped deployment has the evidence
//! needed for an independent readiness decision. It never enables live-funds
//! execution or creates an execution command.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt;

pub const READINESS_SCHEMA_VERSION: u16 = 1;
pub const MAX_READINESS_ID_BYTES: usize = 128;
pub const READINESS_DEPLOYMENT_TARGET: &str = "kubernetes/linux/self-hosted";

const REQUIRED_EVIDENCE: [&str; 8] = [
    "deployment_rollback",
    "key_compromise",
    "partial_fill",
    "duplicate_submission",
    "chain_reorganization",
    "emergency_shutdown",
    "observability",
    "incident_response",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessReason {
    InvalidScope,
    EvidenceIncomplete,
    EvidenceIntegrityFailure,
    ApprovalExpired,
    ApprovalRoleDenied,
    ApprovalQuorumNotMet,
    IndependentReviewRequired,
    ResidualRiskExpired,
    LiveAuthorityDenied,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessMode {
    Paper,
    Shadow,
}

#[derive(Debug, Clone, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessRole {
    ProjectOwner,
    SecurityReviewer,
}

impl fmt::Display for ReadinessReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = serde_json::to_string(self).expect("readiness reason is serializable");
        f.write_str(value.trim_matches('"'))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadinessScope {
    pub deployment_target: String,
    pub strategy_id: String,
    pub account: String,
    pub venue: String,
    pub max_order_notional_minor: u64,
    pub mode: ReadinessMode,
}

impl ReadinessScope {
    fn validate(&self) -> Result<(), ReadinessReason> {
        if self.max_order_notional_minor == 0
            || self.deployment_target != READINESS_DEPLOYMENT_TARGET
            || [
                &self.deployment_target,
                &self.strategy_id,
                &self.account,
                &self.venue,
            ]
            .iter()
            .any(|value| !bounded(value))
        {
            return Err(ReadinessReason::InvalidScope);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceChecklist {
    pub deployment_rollback: bool,
    pub key_compromise: bool,
    pub partial_fill: bool,
    pub duplicate_submission: bool,
    pub chain_reorganization: bool,
    pub emergency_shutdown: bool,
    pub observability: bool,
    pub incident_response: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceRecord {
    pub evidence_id: String,
    pub category: String,
    pub artifact_digest: String,
    pub source: String,
    pub reviewer_id: String,
    pub review_artifact_digest: String,
    pub reviewed_at_epoch_seconds: u64,
    pub independently_reviewed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RehearsalResult {
    pub category: String,
    pub mode: ReadinessMode,
    pub passed: bool,
    pub evidence_id: String,
}

impl RehearsalResult {
    fn validate(&self) -> bool {
        bounded(&self.category)
            && bounded(&self.evidence_id)
            && REQUIRED_EVIDENCE.contains(&self.category.as_str())
            && self.passed
    }
}

impl EvidenceChecklist {
    fn category_complete(&self, category: &str) -> bool {
        match category {
            "deployment_rollback" => self.deployment_rollback,
            "key_compromise" => self.key_compromise,
            "partial_fill" => self.partial_fill,
            "duplicate_submission" => self.duplicate_submission,
            "chain_reorganization" => self.chain_reorganization,
            "emergency_shutdown" => self.emergency_shutdown,
            "observability" => self.observability,
            "incident_response" => self.incident_response,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResidualRisk {
    pub risk_id: String,
    pub owner_id: String,
    pub description: String,
    pub expires_at_epoch_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRecord {
    pub approver_id: String,
    pub role: ReadinessRole,
    pub package_digest: String,
    pub expires_at_epoch_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadinessEvidencePackage {
    pub schema_version: u16,
    pub package_id: String,
    pub scope: ReadinessScope,
    pub evidence: EvidenceChecklist,
    pub linked_evidence: Vec<EvidenceRecord>,
    pub residual_risks: Vec<ResidualRisk>,
    pub owner_id: String,
    pub created_at_epoch_seconds: u64,
    pub expires_at_epoch_seconds: u64,
    pub approvals: Vec<ApprovalRecord>,
    pub rehearsals: Vec<RehearsalResult>,
    pub release_approval: Option<ApprovalRecord>,
    pub package_digest: String,
}

impl ReadinessEvidencePackage {
    #[must_use]
    pub fn new(
        package_id: impl Into<String>,
        scope: ReadinessScope,
        evidence: EvidenceChecklist,
        linked_evidence: Vec<EvidenceRecord>,
        residual_risks: Vec<ResidualRisk>,
        owner_id: impl Into<String>,
        created_at_epoch_seconds: u64,
        expires_at_epoch_seconds: u64,
    ) -> Self {
        let mut package = Self {
            schema_version: READINESS_SCHEMA_VERSION,
            package_id: package_id.into(),
            scope,
            evidence,
            linked_evidence,
            residual_risks,
            owner_id: owner_id.into(),
            created_at_epoch_seconds,
            expires_at_epoch_seconds,
            approvals: Vec::new(),
            rehearsals: Vec::new(),
            release_approval: None,
            package_digest: String::new(),
        };
        package.package_digest = package.computed_digest();
        package
    }

    #[must_use]
    pub fn computed_digest(&self) -> String {
        let mut canonical = self.clone();
        canonical.package_digest.clear();
        for approval in &mut canonical.approvals {
            approval.package_digest.clear();
        }
        if let Some(approval) = &mut canonical.release_approval {
            approval.package_digest.clear();
        }
        let bytes = serde_json::to_vec(&canonical).expect("readiness package is serializable");
        format!("{:x}", Sha256::digest(bytes))
    }

    pub fn refresh_digest(&mut self) {
        self.package_digest = self.computed_digest();
    }

    pub fn set_rehearsals(&mut self, rehearsals: Vec<RehearsalResult>) {
        self.rehearsals = rehearsals;
        self.refresh_digest();
    }

    pub fn set_release_approval(&mut self, mut approval: ApprovalRecord) {
        approval.package_digest.clear();
        self.release_approval = Some(approval);
        self.refresh_digest();
        for approval in &mut self.approvals {
            approval.package_digest = self.package_digest.clone();
        }
        if let Some(approval) = &mut self.release_approval {
            approval.package_digest = self.package_digest.clone();
        }
    }

    pub fn validate(&self, trusted_digest: Option<&str>, now: u64) -> Result<(), ReadinessReason> {
        if self.package_digest != self.computed_digest()
            || trusted_digest.is_some_and(|digest| digest != self.package_digest)
        {
            return Err(ReadinessReason::EvidenceIntegrityFailure);
        }
        ReadinessGate::evaluate(self, now)
    }
}

pub struct ReadinessGate;

impl ReadinessGate {
    pub fn validate_rehearsals(package: &ReadinessEvidencePackage) -> Result<(), ReadinessReason> {
        let rehearsals = &package.rehearsals;
        if rehearsals.is_empty() || rehearsals.iter().any(|rehearsal| !rehearsal.validate()) {
            return Err(ReadinessReason::EvidenceIncomplete);
        }

        let mode = &rehearsals[0].mode;
        if *mode != package.scope.mode || rehearsals.iter().any(|rehearsal| rehearsal.mode != *mode)
        {
            return Err(ReadinessReason::InvalidScope);
        }
        let categories = rehearsals
            .iter()
            .map(|rehearsal| rehearsal.category.as_str())
            .collect::<BTreeSet<_>>();
        if REQUIRED_EVIDENCE
            .iter()
            .any(|category| !categories.contains(category))
        {
            return Err(ReadinessReason::EvidenceIncomplete);
        }

        let evidence_ids = rehearsals
            .iter()
            .map(|rehearsal| rehearsal.evidence_id.as_str())
            .collect::<BTreeSet<_>>();
        if evidence_ids.len() != rehearsals.len()
            || rehearsals.iter().any(|rehearsal| {
                !package.linked_evidence.iter().any(|record| {
                    record.evidence_id == rehearsal.evidence_id
                        && record.category == rehearsal.category
                        && bounded(&record.artifact_digest)
                        && bounded(&record.source)
                        && bounded(&record.reviewer_id)
                        && bounded(&record.review_artifact_digest)
                        && record.reviewed_at_epoch_seconds > 0
                        && record.independently_reviewed
                })
            })
        {
            return Err(ReadinessReason::EvidenceIncomplete);
        }

        Ok(())
    }

    pub fn release_decision(
        package: &ReadinessEvidencePackage,
        now: u64,
    ) -> Result<(), ReadinessReason> {
        Self::evaluate(package, now)?;
        let approval = package
            .release_approval
            .as_ref()
            .ok_or(ReadinessReason::ApprovalQuorumNotMet)?;
        if !bounded(&approval.approver_id)
            || approval.package_digest != package.package_digest
            || approval.expires_at_epoch_seconds <= now
        {
            return Err(ReadinessReason::ApprovalExpired);
        }
        Ok(())
    }

    pub fn evaluate(package: &ReadinessEvidencePackage, now: u64) -> Result<(), ReadinessReason> {
        package.scope.validate()?;
        if package.package_digest != package.computed_digest() {
            return Err(ReadinessReason::EvidenceIntegrityFailure);
        }
        if Self::validate_rehearsals(package).is_err() {
            return Err(ReadinessReason::EvidenceIncomplete);
        }
        if package.schema_version != READINESS_SCHEMA_VERSION
            || !bounded(&package.package_id)
            || !bounded(&package.owner_id)
            || package.created_at_epoch_seconds > package.expires_at_epoch_seconds
            || package.expires_at_epoch_seconds <= now
            || !has_required_evidence(package)
            || package.residual_risks.is_empty()
        {
            return Err(if !has_required_evidence(package) {
                ReadinessReason::EvidenceIncomplete
            } else {
                ReadinessReason::InvalidScope
            });
        }

        for risk in &package.residual_risks {
            if !bounded(&risk.risk_id)
                || !bounded(&risk.owner_id)
                || !bounded(&risk.description)
                || risk.expires_at_epoch_seconds <= now
            {
                return Err(ReadinessReason::ResidualRiskExpired);
            }
        }

        if package.approvals.len() < 2 {
            return Err(ReadinessReason::ApprovalQuorumNotMet);
        }
        let mut approvers = BTreeSet::new();
        let mut roles = BTreeSet::new();
        for approval in &package.approvals {
            if !bounded(&approval.approver_id) || approval.package_digest != package.package_digest
            {
                return Err(ReadinessReason::InvalidScope);
            }
            if approval.expires_at_epoch_seconds <= now {
                return Err(ReadinessReason::ApprovalExpired);
            }
            if approval.role == ReadinessRole::ProjectOwner
                && approval.approver_id != package.owner_id
            {
                return Err(ReadinessReason::ApprovalRoleDenied);
            }
            approvers.insert(&approval.approver_id);
            roles.insert(approval.role.clone());
        }
        if approvers.len() < 2 {
            return Err(ReadinessReason::IndependentReviewRequired);
        }
        if !roles.contains(&ReadinessRole::ProjectOwner)
            || !roles.contains(&ReadinessRole::SecurityReviewer)
        {
            return Err(ReadinessReason::ApprovalRoleDenied);
        }
        Ok(())
    }
}

fn has_required_evidence(package: &ReadinessEvidencePackage) -> bool {
    REQUIRED_EVIDENCE.iter().all(|category| {
        package.evidence.category_complete(category)
            && package.linked_evidence.iter().any(|record| {
                bounded(&record.category)
                    && record.category == *category
                    && bounded(&record.evidence_id)
                    && bounded(&record.artifact_digest)
                    && bounded(&record.source)
                    && bounded(&record.reviewer_id)
                    && bounded(&record.review_artifact_digest)
                    && record.reviewed_at_epoch_seconds > 0
                    && record.independently_reviewed
            })
    })
}

fn bounded(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_READINESS_ID_BYTES
}
