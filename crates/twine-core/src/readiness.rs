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
    pub live_enabled: bool,
}

impl ReadinessScope {
    fn validate(&self) -> Result<(), ReadinessReason> {
        if self.live_enabled
            || self.max_order_notional_minor == 0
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
            return Err(if self.live_enabled {
                ReadinessReason::LiveAuthorityDenied
            } else {
                ReadinessReason::InvalidScope
            });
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

impl EvidenceChecklist {
    fn is_complete(&self) -> bool {
        self.deployment_rollback
            && self.key_compromise
            && self.partial_fill
            && self.duplicate_submission
            && self.chain_reorganization
            && self.emergency_shutdown
            && self.observability
            && self.incident_response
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
    pub role: String,
    pub expires_at_epoch_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadinessEvidencePackage {
    pub schema_version: u16,
    pub package_id: String,
    pub scope: ReadinessScope,
    pub evidence: EvidenceChecklist,
    pub residual_risks: Vec<ResidualRisk>,
    pub owner_id: String,
    pub created_at_epoch_seconds: u64,
    pub expires_at_epoch_seconds: u64,
    pub approvals: Vec<ApprovalRecord>,
    pub package_digest: String,
}

impl ReadinessEvidencePackage {
    #[must_use]
    pub fn new(
        package_id: impl Into<String>,
        scope: ReadinessScope,
        evidence: EvidenceChecklist,
        residual_risks: Vec<ResidualRisk>,
        created_at_epoch_seconds: u64,
        expires_at_epoch_seconds: u64,
    ) -> Self {
        let mut package = Self {
            schema_version: READINESS_SCHEMA_VERSION,
            package_id: package_id.into(),
            scope,
            evidence,
            residual_risks,
            owner_id: "project-owner".to_owned(),
            created_at_epoch_seconds,
            expires_at_epoch_seconds,
            approvals: Vec::new(),
            package_digest: String::new(),
        };
        package.package_digest = package.computed_digest();
        package
    }

    #[must_use]
    pub fn computed_digest(&self) -> String {
        let mut canonical = self.clone();
        canonical.package_digest.clear();
        let bytes = serde_json::to_vec(&canonical).expect("readiness package is serializable");
        format!("{:x}", Sha256::digest(bytes))
    }

    pub fn refresh_digest(&mut self) {
        self.package_digest = self.computed_digest();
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
    pub fn evaluate(package: &ReadinessEvidencePackage, now: u64) -> Result<(), ReadinessReason> {
        package.scope.validate()?;
        if package.schema_version != READINESS_SCHEMA_VERSION
            || !bounded(&package.package_id)
            || !bounded(&package.owner_id)
            || package.created_at_epoch_seconds > package.expires_at_epoch_seconds
            || package.expires_at_epoch_seconds <= now
            || !package.evidence.is_complete()
            || package.residual_risks.is_empty()
        {
            return Err(if !package.evidence.is_complete() {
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
            if !bounded(&approval.approver_id) || !bounded(&approval.role) {
                return Err(ReadinessReason::InvalidScope);
            }
            if approval.expires_at_epoch_seconds <= now {
                return Err(ReadinessReason::ApprovalExpired);
            }
            approvers.insert(&approval.approver_id);
            roles.insert(approval.role.clone());
        }
        if approvers.len() < 2 {
            return Err(ReadinessReason::IndependentReviewRequired);
        }
        if !roles.contains("project_owner") || !roles.contains("security_reviewer") {
            return Err(ReadinessReason::ApprovalRoleDenied);
        }
        Ok(())
    }
}

fn bounded(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_READINESS_ID_BYTES
}
