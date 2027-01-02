//! Operational lifecycle for risk-bearing capabilities and actions.
//!
//! This module owns the small, stateful seam between a decision pipeline and
//! an execution adapter. It never creates an execution command and deliberately
//! has no live-funds mode.

use crate::{CapabilityGrant, CommandScope};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Mutex;

/// Maximum byte length for lifecycle identifiers and reasons.
pub const MAX_LIFECYCLE_ID_BYTES: usize = 128;
pub const MAX_LIFECYCLE_EXPORT_EVENTS: usize = 10_000;

/// The persistence boundary for lifecycle evidence. The store owns the
/// trusted digest; callers never get to establish trust by submitting an
/// export and its digest together.
#[derive(Debug, Default)]
pub struct LifecycleAuditStore {
    state: Mutex<AuditStoreState>,
}

#[derive(Debug, Default)]
struct AuditStoreState {
    events: Vec<LifecycleEvent>,
    trusted_digest: Option<String>,
    trusted_operators: BTreeSet<String>,
    retention_limit: usize,
}

impl LifecycleAuditStore {
    pub fn new(retention_limit: usize) -> Result<Self, LifecycleReason> {
        if retention_limit == 0 || retention_limit > MAX_LIFECYCLE_EXPORT_EVENTS {
            return Err(LifecycleReason::InvalidScope);
        }
        Ok(Self {
            state: Mutex::new(AuditStoreState {
                retention_limit,
                ..AuditStoreState::default()
            }),
        })
    }

    pub fn grant_export_access(&self, operator: &str) -> Result<(), LifecycleReason> {
        if !lifecycle_id_bounded(operator) {
            return Err(LifecycleReason::InvalidScope);
        }
        self.state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?
            .trusted_operators
            .insert(operator.to_owned());
        Ok(())
    }

    pub fn append(&self, event: LifecycleEvent) -> Result<(), LifecycleReason> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if event.schema_version() != LIFECYCLE_SCHEMA_VERSION
            || state.events.len() >= state.retention_limit
        {
            return Err(if state.events.len() >= state.retention_limit {
                LifecycleReason::ExportLimitExceeded
            } else {
                LifecycleReason::InvalidScope
            });
        }
        let expected = state.events.len() as u64 + 1;
        let sequence = lifecycle_event_sequence(&event);
        if sequence != expected {
            return Err(LifecycleReason::InvalidScope);
        }
        state.events.push(event);
        state.trusted_digest = Some(LifecycleAuditExport::events_digest(&state.events));
        Ok(())
    }

    pub fn export(
        &self,
        operator: &str,
        export_id: impl Into<String>,
        salt: Option<&str>,
    ) -> Result<LifecycleAuditExport, LifecycleReason> {
        let state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if !state.trusted_operators.contains(operator) {
            return Err(LifecycleReason::OperatorNotTrusted);
        }
        let export = LifecycleAuditExport::new(export_id, state.events.clone());
        export.validate(None)?;
        if state.trusted_digest.as_deref()
            != Some(LifecycleAuditExport::events_digest(&export.events).as_str())
        {
            return Err(LifecycleReason::InvalidScope);
        }
        match salt {
            Some(salt) => export.redacted(salt),
            None => Ok(export),
        }
    }

    /// Serialize the authoritative event log for durable storage. Replay
    /// validates ordering and schema before accepting any bytes.
    pub fn snapshot(&self) -> Result<Vec<u8>, LifecycleReason> {
        let state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        serde_json::to_vec(&state.events).map_err(|_| LifecycleReason::InvalidScope)
    }

    pub fn replay(&self, bytes: &[u8]) -> Result<(), LifecycleReason> {
        let events: Vec<LifecycleEvent> =
            serde_json::from_slice(bytes).map_err(|_| LifecycleReason::InvalidScope)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if events.len() > state.retention_limit {
            return Err(LifecycleReason::ExportLimitExceeded);
        }
        state.events.clear();
        state.trusted_digest = None;
        drop(state);
        for event in events {
            self.append(event)?;
        }
        Ok(())
    }
}

fn lifecycle_event_sequence(event: &LifecycleEvent) -> u64 {
    match event {
        LifecycleEvent::CapabilityIssued { sequence, .. }
        | LifecycleEvent::CapabilityDelegated { sequence, .. }
        | LifecycleEvent::CapabilityRevoked { sequence, .. }
        | LifecycleEvent::ApprovalRecorded { sequence, .. }
        | LifecycleEvent::KillSwitchActivated { sequence, .. }
        | LifecycleEvent::ActionAuthorized { sequence, .. }
        | LifecycleEvent::ActionRejected { sequence, .. }
        | LifecycleEvent::ActionCompleted { sequence, .. }
        | LifecycleEvent::ExposureUpdated { sequence, .. }
        | LifecycleEvent::ActionRegistered { sequence, .. } => *sequence,
    }
}

/// A stable reason code for lifecycle failures and observable rejections.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleReason {
    UnknownCapability,
    CapabilityAlreadyExists,
    ActionAlreadyExists,
    CapabilityRevoked,
    CapabilityExpired,
    InvalidDelegation,
    UnknownAction,
    ActionExpired,
    ActionConsumed,
    OperatorNotTrusted,
    ExposureDenied,
    ConcurrencyLimitDenied,
    SlippageDenied,
    LeverageDenied,
    LossLimitDenied,
    StaleDataDenied,
    KillSwitchActive,
    ApprovalRequired,
    ApprovalExpired,
    ApprovalRoleDenied,
    ApprovalAlreadyRecorded,
    ApprovalQuorumNotMet,
    IndependentReviewRequired,
    ExportLimitExceeded,
    InvalidScope,
}

impl fmt::Display for LifecycleReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = serde_json::to_string(self).expect("lifecycle reason is serializable");
        f.write_str(value.trim_matches('"'))
    }
}

/// Approval requirements attached to a registered action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequirement {
    pub quorum: u16,
    pub allowed_roles: BTreeSet<String>,
    pub independent_review_required: bool,
}

impl ApprovalRequirement {
    pub fn none() -> Self {
        Self {
            quorum: 0,
            allowed_roles: BTreeSet::new(),
            independent_review_required: false,
        }
    }

    fn is_satisfied_by(&self, approvals: &[Approval], now: u64) -> Result<(), LifecycleReason> {
        if self.quorum == 0 {
            return Ok(());
        }
        let valid: Vec<_> = approvals
            .iter()
            .filter(|approval| approval.expires_at_epoch_seconds > now)
            .collect();
        if valid.len() < approvals.len() {
            return Err(LifecycleReason::ApprovalExpired);
        }
        if valid
            .iter()
            .any(|approval| !self.allowed_roles.contains(&approval.role))
        {
            return Err(LifecycleReason::ApprovalRoleDenied);
        }
        if self.independent_review_required && valid.len() < 2 {
            return Err(LifecycleReason::IndependentReviewRequired);
        }
        if valid.len() < usize::from(self.quorum) {
            return Err(LifecycleReason::ApprovalQuorumNotMet);
        }
        Ok(())
    }
}

/// A named approval bound to one action and one approver role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub approval_id: String,
    pub action_id: String,
    pub approver_id: String,
    pub role: String,
    pub expires_at_epoch_seconds: u64,
}

/// A risk-bearing action registered before authorization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskAction {
    pub action_id: String,
    pub scope: CommandScope,
    pub action: String,
    pub expires_at_epoch_seconds: u64,
    pub approval_requirement: ApprovalRequirement,
    pub approvals: Vec<Approval>,
    pub exposure_minor: u64,
    pub max_exposure_minor: u64,
    pub max_slippage_basis_points: u64,
    pub max_leverage_ratio_basis_points: u64,
    pub max_loss_minor: u64,
    pub max_concurrent_actions: u64,
    pub stale_data_max_age_seconds: u64,
}

/// Schema version for lifecycle events.
pub const LIFECYCLE_SCHEMA_VERSION: u16 = 1;

/// Lifecycle events are the operational evidence for every state transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LifecycleEvent {
    CapabilityIssued {
        schema_version: u16,
        sequence: u64,
        grant_id: String,
        reason: String,
    },
    CapabilityDelegated {
        schema_version: u16,
        sequence: u64,
        grant_id: String,
        parent_grant_id: String,
        reason: String,
    },
    CapabilityRevoked {
        schema_version: u16,
        sequence: u64,
        grant_id: String,
        reason: String,
    },
    ApprovalRecorded {
        schema_version: u16,
        sequence: u64,
        action_id: String,
        approval_id: String,
        reason: String,
    },
    KillSwitchActivated {
        schema_version: u16,
        sequence: u64,
        switch_id: String,
        reason: String,
    },
    ActionAuthorized {
        schema_version: u16,
        sequence: u64,
        action_id: String,
    },
    ActionRejected {
        schema_version: u16,
        sequence: u64,
        action_id: String,
        reason: LifecycleReason,
    },
    ActionCompleted {
        schema_version: u16,
        sequence: u64,
        action_id: String,
    },
    ExposureUpdated {
        schema_version: u16,
        sequence: u64,
        account: String,
        delta: i64,
    },
    ActionRegistered {
        schema_version: u16,
        sequence: u64,
        action_id: String,
    },
}

impl LifecycleEvent {
    pub const fn schema_version(&self) -> u16 {
        match self {
            Self::CapabilityIssued { schema_version, .. }
            | Self::CapabilityDelegated { schema_version, .. }
            | Self::CapabilityRevoked { schema_version, .. }
            | Self::ApprovalRecorded { schema_version, .. }
            | Self::KillSwitchActivated { schema_version, .. }
            | Self::ActionAuthorized { schema_version, .. }
            | Self::ActionRejected { schema_version, .. }
            | Self::ActionCompleted { schema_version, .. }
            | Self::ExposureUpdated { schema_version, .. }
            | Self::ActionRegistered { schema_version, .. } => *schema_version,
        }
    }
}

#[derive(Default)]
struct LifecycleState {
    grants: BTreeMap<String, CapabilityGrant>,
    parent_grants: BTreeMap<String, String>,
    actions: BTreeMap<String, RiskAction>,
    consumed_actions: BTreeSet<String>,
    active_actions: BTreeMap<String, u64>,
    kill_switches: BTreeSet<String>,
    trusted_roles: BTreeSet<String>,
    role_operators: BTreeMap<String, BTreeSet<String>>,
    trusted_operators: BTreeSet<String>,
    exposure_by_account: BTreeMap<String, u64>,
    events: Vec<LifecycleEvent>,
    next_sequence: u64,
}

/// In-process lifecycle registry. Production callers should place the same
/// transitions behind their durable transaction/event store.
pub struct CapabilityLifecycle {
    state: Mutex<LifecycleState>,
    root_operator: String,
}

impl Default for CapabilityLifecycle {
    fn default() -> Self {
        Self::new("root")
    }
}

fn lifecycle_id_bounded(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_LIFECYCLE_ID_BYTES
}

impl CapabilityLifecycle {
    pub fn new(root_operator: impl Into<String>) -> Self {
        let root_operator = root_operator.into();
        Self {
            state: Mutex::new(LifecycleState::default()),
            root_operator: if lifecycle_id_bounded(&root_operator) {
                root_operator
            } else {
                String::new()
            },
        }
    }
    fn next_sequence(state: &mut LifecycleState) -> Result<u64, LifecycleReason> {
        state.next_sequence = state
            .next_sequence
            .checked_add(1)
            .ok_or(LifecycleReason::InvalidScope)?;
        Ok(state.next_sequence)
    }

    pub fn issue(
        &self,
        operator: &str,
        grant_id: impl Into<String>,
        grant: CapabilityGrant,
        reason: impl Into<String>,
    ) -> Result<(), LifecycleReason> {
        let grant_id = grant_id.into();
        let reason = reason.into();
        if !lifecycle_id_bounded(&reason) {
            return Err(LifecycleReason::InvalidScope);
        }
        if !lifecycle_id_bounded(operator)
            || !lifecycle_id_bounded(&grant_id)
            || !lifecycle_id_bounded(&reason)
            || !grant.is_bounded()
            || grant.expires_at_epoch_seconds == 0
            || grant.revoked
        {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if operator != self.root_operator && !state.trusted_operators.contains(operator) {
            return Err(LifecycleReason::OperatorNotTrusted);
        }
        if state.grants.contains_key(&grant_id) {
            return Err(LifecycleReason::CapabilityAlreadyExists);
        }
        state.grants.insert(grant_id.clone(), grant);
        let sequence = Self::next_sequence(&mut state)?;
        state.events.push(LifecycleEvent::CapabilityIssued {
            schema_version: LIFECYCLE_SCHEMA_VERSION,
            sequence,
            grant_id,
            reason,
        });
        Ok(())
    }

    pub fn delegate(
        &self,
        operator: &str,
        parent_grant_id: &str,
        grant_id: impl Into<String>,
        grant: CapabilityGrant,
        now: u64,
        reason: impl Into<String>,
    ) -> Result<(), LifecycleReason> {
        let grant_id = grant_id.into();
        let reason = reason.into();
        if !lifecycle_id_bounded(operator)
            || !lifecycle_id_bounded(parent_grant_id)
            || !lifecycle_id_bounded(&grant_id)
            || !lifecycle_id_bounded(&reason)
        {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if operator != self.root_operator && !state.trusted_operators.contains(operator) {
            return Err(LifecycleReason::OperatorNotTrusted);
        }
        let parent = state
            .grants
            .get(parent_grant_id)
            .ok_or(LifecycleReason::UnknownCapability)?;
        if parent.revoked || parent.expires_at_epoch_seconds <= now {
            return Err(LifecycleReason::CapabilityExpired);
        }
        if grant.agent_id != parent.agent_id
            || grant.strategy_id != parent.strategy_id
            || grant.account != parent.account
            || grant.venue != parent.venue
            || grant.action != parent.action
            || grant.expires_at_epoch_seconds > parent.expires_at_epoch_seconds
        {
            return Err(LifecycleReason::InvalidDelegation);
        }
        if state.grants.contains_key(&grant_id) {
            return Err(LifecycleReason::CapabilityAlreadyExists);
        }
        state.grants.insert(grant_id.clone(), grant);
        state
            .parent_grants
            .insert(grant_id.clone(), parent_grant_id.to_owned());
        let sequence = Self::next_sequence(&mut state)?;
        state.events.push(LifecycleEvent::CapabilityDelegated {
            schema_version: LIFECYCLE_SCHEMA_VERSION,
            sequence,
            grant_id,
            parent_grant_id: parent_grant_id.to_owned(),
            reason,
        });
        Ok(())
    }

    pub fn revoke(
        &self,
        operator: &str,
        grant_id: &str,
        reason: impl Into<String>,
    ) -> Result<(), LifecycleReason> {
        let reason = reason.into();
        if !lifecycle_id_bounded(operator)
            || !lifecycle_id_bounded(grant_id)
            || !lifecycle_id_bounded(&reason)
        {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if operator != self.root_operator && !state.trusted_operators.contains(operator) {
            return Err(LifecycleReason::InvalidScope);
        }
        let grant = state
            .grants
            .get_mut(grant_id)
            .ok_or(LifecycleReason::UnknownCapability)?;
        grant.revoked = true;
        let mut revoked_ids = vec![grant_id.to_owned()];
        let mut cascade: Vec<String> = state
            .parent_grants
            .iter()
            .filter(|(_, parent)| **parent == grant_id)
            .map(|(child, _)| child.clone())
            .collect();
        while let Some(child) = cascade.pop() {
            if let Some(child_grant) = state.grants.get_mut(&child) {
                if !child_grant.revoked {
                    child_grant.revoked = true;
                    revoked_ids.push(child.clone());
                    cascade.extend(
                        state
                            .parent_grants
                            .iter()
                            .filter(|(_, parent)| **parent == child)
                            .map(|(grandchild, _)| grandchild.clone()),
                    );
                }
            }
        }
        for revoked_id in revoked_ids {
            let sequence = Self::next_sequence(&mut state)?;
            state.events.push(LifecycleEvent::CapabilityRevoked {
                schema_version: LIFECYCLE_SCHEMA_VERSION,
                sequence,
                grant_id: revoked_id,
                reason: reason.clone(),
            });
        }
        Ok(())
    }

    pub fn register_action(
        &self,
        operator: &str,
        action: RiskAction,
    ) -> Result<(), LifecycleReason> {
        if !lifecycle_id_bounded(operator)
            || !lifecycle_id_bounded(&action.action_id)
            || !lifecycle_id_bounded(&action.action)
            || action.expires_at_epoch_seconds == 0
            || !action.approvals.is_empty()
            || !action.scope.is_bounded()
            || i64::try_from(action.exposure_minor).is_err()
            || action.approval_requirement.allowed_roles.len() > 16
            || action
                .approval_requirement
                .allowed_roles
                .iter()
                .any(|role| !lifecycle_id_bounded(role))
        {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if operator != self.root_operator && !state.trusted_operators.contains(operator) {
            return Err(LifecycleReason::OperatorNotTrusted);
        }
        if state.actions.contains_key(&action.action_id) {
            return Err(LifecycleReason::ActionAlreadyExists);
        }
        let action_id = action.action_id.clone();
        state.actions.insert(action_id.clone(), action);
        let sequence = Self::next_sequence(&mut state)?;
        state.events.push(LifecycleEvent::ActionRegistered {
            schema_version: LIFECYCLE_SCHEMA_VERSION,
            sequence,
            action_id,
        });
        Ok(())
    }

    pub fn register_trusted_role(&self, operator: &str, role: &str) -> Result<(), LifecycleReason> {
        if !lifecycle_id_bounded(operator) || !lifecycle_id_bounded(role) {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if operator != self.root_operator && !state.trusted_operators.contains(operator) {
            return Err(LifecycleReason::OperatorNotTrusted);
        }
        state.trusted_roles.insert(role.to_owned());
        state
            .role_operators
            .entry(role.to_owned())
            .or_default()
            .insert(operator.to_owned());
        Ok(())
    }

    pub fn register_trusted_operator(
        &self,
        actor: &str,
        operator: &str,
    ) -> Result<(), LifecycleReason> {
        if !lifecycle_id_bounded(actor) || !lifecycle_id_bounded(operator) {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if actor != self.root_operator && !state.trusted_operators.contains(actor) {
            return Err(LifecycleReason::OperatorNotTrusted);
        }
        state.trusted_operators.insert(operator.to_owned());
        Ok(())
    }

    pub fn approve(
        &self,
        approval: Approval,
        reason: impl Into<String>,
    ) -> Result<(), LifecycleReason> {
        if !lifecycle_id_bounded(&approval.approval_id)
            || !lifecycle_id_bounded(&approval.approver_id)
            || !lifecycle_id_bounded(&approval.role)
            || !lifecycle_id_bounded(&approval.action_id)
            || approval.expires_at_epoch_seconds == 0
        {
            return Err(LifecycleReason::InvalidScope);
        }
        let reason = reason.into();
        if !lifecycle_id_bounded(&reason) {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if !state.trusted_roles.contains(&approval.role) {
            return Err(LifecycleReason::ApprovalRoleDenied);
        }
        if !state.trusted_operators.contains(&approval.approver_id) {
            return Err(LifecycleReason::OperatorNotTrusted);
        }
        if !state
            .role_operators
            .get(&approval.role)
            .is_some_and(|operators| operators.contains(&approval.approver_id))
        {
            return Err(LifecycleReason::ApprovalRoleDenied);
        }
        let action = state
            .actions
            .get_mut(&approval.action_id)
            .ok_or(LifecycleReason::UnknownAction)?;
        if action.approvals.iter().any(|existing| {
            existing.approver_id == approval.approver_id
                || existing.approval_id == approval.approval_id
        }) {
            return Err(LifecycleReason::ApprovalAlreadyRecorded);
        }
        action.approvals.push(approval.clone());
        let sequence = Self::next_sequence(&mut state)?;
        state.events.push(LifecycleEvent::ApprovalRecorded {
            schema_version: LIFECYCLE_SCHEMA_VERSION,
            sequence,
            action_id: approval.action_id,
            approval_id: approval.approval_id,
            reason,
        });
        Ok(())
    }

    pub fn activate_kill_switch(
        &self,
        operator: &str,
        switch_id: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<(), LifecycleReason> {
        let switch_id = switch_id.into();
        let reason = reason.into();
        if !lifecycle_id_bounded(operator)
            || !lifecycle_id_bounded(&switch_id)
            || !lifecycle_id_bounded(&reason)
        {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if operator != self.root_operator && !state.trusted_operators.contains(operator) {
            return Err(LifecycleReason::InvalidScope);
        }
        state.kill_switches.insert(switch_id.clone());
        let sequence = Self::next_sequence(&mut state)?;
        state.events.push(LifecycleEvent::KillSwitchActivated {
            schema_version: LIFECYCLE_SCHEMA_VERSION,
            sequence,
            switch_id,
            reason,
        });
        Ok(())
    }

    pub fn authorize(
        &self,
        action_id: &str,
        grant_id: &str,
        now: u64,
        slippage_basis_points: Option<u64>,
        leverage_ratio_basis_points: Option<u64>,
        loss_minor: Option<u64>,
        data_age_seconds: Option<u64>,
    ) -> Result<(), LifecycleReason> {
        self.authorize_internal(
            action_id,
            action_id,
            grant_id,
            now,
            slippage_basis_points,
            leverage_ratio_basis_points,
            loss_minor,
            data_age_seconds,
        )
    }

    pub fn authorize_attempt(
        &self,
        action_id: &str,
        attempt_id: &str,
        grant_id: &str,
        now: u64,
        slippage_basis_points: Option<u64>,
        leverage_ratio_basis_points: Option<u64>,
        loss_minor: Option<u64>,
        data_age_seconds: Option<u64>,
    ) -> Result<(), LifecycleReason> {
        if !lifecycle_id_bounded(attempt_id) {
            return Err(LifecycleReason::InvalidScope);
        }
        self.authorize_internal(
            action_id,
            &serde_json::to_string(&(action_id, attempt_id))
                .map_err(|_| LifecycleReason::InvalidScope)?,
            grant_id,
            now,
            slippage_basis_points,
            leverage_ratio_basis_points,
            loss_minor,
            data_age_seconds,
        )
    }

    fn authorize_internal(
        &self,
        action_id: &str,
        replay_key: &str,
        grant_id: &str,
        now: u64,
        slippage_basis_points: Option<u64>,
        leverage_ratio_basis_points: Option<u64>,
        loss_minor: Option<u64>,
        data_age_seconds: Option<u64>,
    ) -> Result<(), LifecycleReason> {
        if !lifecycle_id_bounded(action_id) || !lifecycle_id_bounded(grant_id) {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        let action = state
            .actions
            .get(action_id)
            .ok_or(LifecycleReason::UnknownAction)?;
        let action_account = action.scope.account.clone();
        if state.consumed_actions.contains(replay_key) {
            return Self::reject(&mut state, action_id, LifecycleReason::ActionConsumed);
        }
        let active_count = state.active_actions.get(action_id).copied().unwrap_or(0);
        if action.max_concurrent_actions > 0 && active_count >= action.max_concurrent_actions {
            return Self::reject(
                &mut state,
                action_id,
                LifecycleReason::ConcurrencyLimitDenied,
            );
        }
        let current_exposure = state
            .exposure_by_account
            .get(&action.scope.account)
            .copied()
            .unwrap_or(0);
        let new_exposure = current_exposure
            .checked_add(action.exposure_minor)
            .ok_or(LifecycleReason::ExposureDenied)?;
        if new_exposure > action.max_exposure_minor {
            return Self::reject(&mut state, action_id, LifecycleReason::ExposureDenied);
        }
        if action.max_slippage_basis_points > 0 && slippage_basis_points.is_none() {
            return Self::reject(&mut state, action_id, LifecycleReason::SlippageDenied);
        }
        if let Some(slippage) = slippage_basis_points {
            if action.max_slippage_basis_points > 0 && slippage > action.max_slippage_basis_points {
                return Self::reject(&mut state, action_id, LifecycleReason::SlippageDenied);
            }
        }
        if action.max_leverage_ratio_basis_points > 0 && leverage_ratio_basis_points.is_none() {
            return Self::reject(&mut state, action_id, LifecycleReason::LeverageDenied);
        }
        if let Some(leverage) = leverage_ratio_basis_points {
            if action.max_leverage_ratio_basis_points > 0
                && leverage > action.max_leverage_ratio_basis_points
            {
                return Self::reject(&mut state, action_id, LifecycleReason::LeverageDenied);
            }
        }
        if action.max_loss_minor > 0 && loss_minor.is_none() {
            return Self::reject(&mut state, action_id, LifecycleReason::LossLimitDenied);
        }
        if let Some(loss) = loss_minor {
            if action.max_loss_minor > 0 && loss > action.max_loss_minor {
                return Self::reject(&mut state, action_id, LifecycleReason::LossLimitDenied);
            }
        }
        if action.stale_data_max_age_seconds > 0 && data_age_seconds.is_none() {
            return Self::reject(&mut state, action_id, LifecycleReason::StaleDataDenied);
        }
        if let Some(age) = data_age_seconds {
            if action.stale_data_max_age_seconds > 0 && age > action.stale_data_max_age_seconds {
                return Self::reject(&mut state, action_id, LifecycleReason::StaleDataDenied);
            }
        }
        if state.kill_switches.iter().any(|switch| {
            switch == "global" || switch == &action.scope.account || switch == &action.scope.venue
        }) {
            return Self::reject(&mut state, action_id, LifecycleReason::KillSwitchActive);
        }
        if action.expires_at_epoch_seconds <= now {
            return Self::reject(&mut state, action_id, LifecycleReason::ActionExpired);
        }
        let grant = match state.grants.get(grant_id) {
            Some(grant) => grant,
            None => return Self::reject(&mut state, action_id, LifecycleReason::UnknownCapability),
        };
        if grant.revoked {
            return Self::reject(&mut state, action_id, LifecycleReason::CapabilityRevoked);
        }
        if grant.expires_at_epoch_seconds <= now {
            return Self::reject(&mut state, action_id, LifecycleReason::CapabilityExpired);
        }
        if !grant.allows(&action.scope, &action.action, now) {
            return Self::reject(&mut state, action_id, LifecycleReason::InvalidScope);
        }
        if let Err(reason) = action
            .approval_requirement
            .is_satisfied_by(&action.approvals, now)
        {
            return Self::reject(&mut state, action_id, reason);
        }
        let sequence = Self::next_sequence(&mut state)?;
        let next_active = state
            .active_actions
            .get(action_id)
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(LifecycleReason::InvalidScope)?;
        state
            .active_actions
            .insert(action_id.to_owned(), next_active);
        state.events.push(LifecycleEvent::ActionAuthorized {
            schema_version: LIFECYCLE_SCHEMA_VERSION,
            sequence,
            action_id: action_id.to_owned(),
        });
        state.consumed_actions.insert(replay_key.to_owned());
        state
            .exposure_by_account
            .insert(action_account, new_exposure);
        Ok(())
    }

    /// Completes an in-flight action, releasing its concurrency slot.
    pub fn complete_action(&self, operator: &str, action_id: &str) -> Result<(), LifecycleReason> {
        if !lifecycle_id_bounded(operator) || !lifecycle_id_bounded(action_id) {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if operator != self.root_operator && !state.trusted_operators.contains(operator) {
            return Err(LifecycleReason::OperatorNotTrusted);
        }
        let count = state.active_actions.get(action_id).copied().unwrap_or(0);
        if count == 0 {
            return Err(LifecycleReason::UnknownAction);
        }
        let action = state
            .actions
            .get(action_id)
            .ok_or(LifecycleReason::UnknownAction)?;
        let account = action.scope.account.clone();
        let exposure = action.exposure_minor;
        let exposure_delta = i64::try_from(exposure).map_err(|_| LifecycleReason::InvalidScope)?;
        let current_exposure = state
            .exposure_by_account
            .get(&account)
            .copied()
            .unwrap_or(0);
        let remaining_exposure = current_exposure
            .checked_sub(exposure)
            .ok_or(LifecycleReason::InvalidScope)?;
        let sequence = state
            .next_sequence
            .checked_add(1)
            .ok_or(LifecycleReason::InvalidScope)?;
        let exposure_sequence = sequence
            .checked_add(1)
            .ok_or(LifecycleReason::InvalidScope)?;
        state.next_sequence = exposure_sequence;
        if count == 1 {
            state.active_actions.remove(action_id);
        } else {
            *state.active_actions.get_mut(action_id).unwrap() -= 1;
        }
        state.events.push(LifecycleEvent::ActionCompleted {
            schema_version: LIFECYCLE_SCHEMA_VERSION,
            sequence,
            action_id: action_id.to_owned(),
        });
        state
            .exposure_by_account
            .insert(account.clone(), remaining_exposure);
        state.events.push(LifecycleEvent::ExposureUpdated {
            schema_version: LIFECYCLE_SCHEMA_VERSION,
            sequence: exposure_sequence,
            account,
            delta: -exposure_delta,
        });
        Ok(())
    }

    pub fn update_exposure(
        &self,
        operator: &str,
        account: &str,
        delta: i64,
    ) -> Result<(), LifecycleReason> {
        if !lifecycle_id_bounded(operator) || !lifecycle_id_bounded(account) {
            return Err(LifecycleReason::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if operator != self.root_operator && !state.trusted_operators.contains(operator) {
            return Err(LifecycleReason::OperatorNotTrusted);
        }
        let current = state.exposure_by_account.get(account).copied().unwrap_or(0);
        let new_value = current
            .checked_add_signed(delta)
            .ok_or(LifecycleReason::InvalidScope)?;
        let sequence = Self::next_sequence(&mut state)?;
        state
            .exposure_by_account
            .insert(account.to_owned(), new_value);
        state.events.push(LifecycleEvent::ExposureUpdated {
            schema_version: LIFECYCLE_SCHEMA_VERSION,
            sequence,
            account: account.to_owned(),
            delta,
        });
        Ok(())
    }

    fn reject(
        state: &mut LifecycleState,
        action_id: &str,
        reason: LifecycleReason,
    ) -> Result<(), LifecycleReason> {
        let sequence = Self::next_sequence(state)?;
        state.events.push(LifecycleEvent::ActionRejected {
            schema_version: LIFECYCLE_SCHEMA_VERSION,
            sequence,
            action_id: action_id.to_owned(),
            reason: reason.clone(),
        });
        Err(reason)
    }

    pub fn events(&self, operator: &str) -> Result<Vec<LifecycleEvent>, LifecycleReason> {
        if !lifecycle_id_bounded(operator) {
            return Err(LifecycleReason::InvalidScope);
        }
        self.state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)
            .and_then(|state| {
                if operator != self.root_operator && !state.trusted_operators.contains(operator) {
                    return Err(LifecycleReason::OperatorNotTrusted);
                }
                Ok(state.events.clone())
            })
    }
}

/// A tamper-evident export of lifecycle events, bound to a trusted digest retained
/// by the consuming audit store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleAuditExport {
    pub export_id: String,
    pub events: Vec<LifecycleEvent>,
    pub export_digest: String,
}

impl LifecycleAuditExport {
    /// Packages lifecycle events into a deterministic export. The digest covers the
    /// export ID, event count, and every event; it is only a corruption check,
    /// not authenticated tamper evidence without a trusted digest retained by the
    /// audit store.
    pub fn new(export_id: impl Into<String>, events: Vec<LifecycleEvent>) -> Self {
        let export_id = export_id.into();
        let export_digest = Self::compute_digest(&export_id, &events);
        Self {
            export_id,
            events,
            export_digest,
        }
    }

    /// Returns a digest-preserving-shape export with operator-controlled fields
    /// replaced by deterministic redaction tokens. The redacted export has a new
    /// digest and must be trusted separately from the original export.
    pub fn redacted(&self, salt: &str) -> Result<Self, LifecycleReason> {
        if !lifecycle_id_bounded(salt) {
            return Err(LifecycleReason::InvalidScope);
        }
        let events = self
            .events
            .iter()
            .map(|event| {
                let mut value =
                    serde_json::to_value(event).map_err(|_| LifecycleReason::InvalidScope)?;
                redact_lifecycle_fields(&mut value, salt);
                serde_json::from_value(value).map_err(|_| LifecycleReason::InvalidScope)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self::new(self.export_id.clone(), events))
    }

    fn compute_digest(export_id: &str, events: &[LifecycleEvent]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(export_id.as_bytes());
        hasher.update((events.len() as u64).to_le_bytes());
        for event in events {
            let encoded = serde_json::to_vec(event).expect("lifecycle event is serializable");
            hasher.update(&encoded);
        }
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn events_digest(events: &[LifecycleEvent]) -> String {
        let mut hasher = Sha256::new();
        hasher.update((events.len() as u64).to_le_bytes());
        for event in events {
            let encoded = serde_json::to_vec(event).expect("lifecycle event is serializable");
            hasher.update(&encoded);
        }
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// Validates schema version, event ordering, digest, and (when provided)
    /// the trusted digest retained by the audit store. Returns `Ok(())` only
    /// when all checks pass.
    pub fn validate(&self, trusted_digest: Option<&str>) -> Result<(), LifecycleReason> {
        if self.events.is_empty() {
            return Err(LifecycleReason::InvalidScope);
        }
        for (index, event) in self.events.iter().enumerate() {
            if event.schema_version() != LIFECYCLE_SCHEMA_VERSION {
                return Err(LifecycleReason::InvalidScope);
            }
            let sequence = match event {
                LifecycleEvent::CapabilityIssued { sequence, .. }
                | LifecycleEvent::CapabilityDelegated { sequence, .. }
                | LifecycleEvent::CapabilityRevoked { sequence, .. }
                | LifecycleEvent::ApprovalRecorded { sequence, .. }
                | LifecycleEvent::KillSwitchActivated { sequence, .. }
                | LifecycleEvent::ActionAuthorized { sequence, .. }
                | LifecycleEvent::ActionRejected { sequence, .. }
                | LifecycleEvent::ActionCompleted { sequence, .. }
                | LifecycleEvent::ExposureUpdated { sequence, .. }
                | LifecycleEvent::ActionRegistered { sequence, .. } => *sequence,
            };
            if sequence != (index as u64) + 1 {
                return Err(LifecycleReason::InvalidScope);
            }
        }
        let expected = Self::compute_digest(&self.export_id, &self.events);
        if expected != self.export_digest {
            return Err(LifecycleReason::InvalidScope);
        }
        if let Some(trusted) = trusted_digest {
            if trusted != self.export_digest {
                return Err(LifecycleReason::InvalidScope);
            }
        }
        Ok(())
    }
}

fn redact_lifecycle_fields(value: &mut serde_json::Value, salt: &str) {
    match value {
        serde_json::Value::Object(fields) => {
            for (key, child) in fields.iter_mut() {
                if matches!(
                    key.as_str(),
                    "grant_id"
                        | "parent_grant_id"
                        | "approval_id"
                        | "action_id"
                        | "switch_id"
                        | "account"
                ) {
                    if let serde_json::Value::String(raw) = child {
                        let mut hasher = Sha256::new();
                        hasher.update(salt.as_bytes());
                        hasher.update(raw.as_bytes());
                        *child = serde_json::Value::String(
                            hasher
                                .finalize()
                                .iter()
                                .map(|byte| format!("{byte:02x}"))
                                .collect(),
                        );
                    }
                } else {
                    redact_lifecycle_fields(child, salt);
                }
            }
        }
        serde_json::Value::Array(values) => {
            for child in values {
                redact_lifecycle_fields(child, salt);
            }
        }
        _ => {}
    }
}

impl CapabilityLifecycle {
    /// Exports the current lifecycle event stream as a tamper-evident record.
    pub fn export_events(
        &self,
        operator: &str,
        export_id: impl Into<String>,
    ) -> Result<LifecycleAuditExport, LifecycleReason> {
        if !lifecycle_id_bounded(operator) {
            return Err(LifecycleReason::InvalidScope);
        }
        let export_id = export_id.into();
        if !lifecycle_id_bounded(&export_id) {
            return Err(LifecycleReason::InvalidScope);
        }
        let state = self
            .state
            .lock()
            .map_err(|_| LifecycleReason::InvalidScope)?;
        if operator != self.root_operator && !state.trusted_operators.contains(operator) {
            return Err(LifecycleReason::OperatorNotTrusted);
        }
        if state.events.len() > MAX_LIFECYCLE_EXPORT_EVENTS {
            return Err(LifecycleReason::ExportLimitExceeded);
        }
        Ok(LifecycleAuditExport::new(export_id, state.events.clone()))
    }
}
