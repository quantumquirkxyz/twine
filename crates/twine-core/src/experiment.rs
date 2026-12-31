//! Deterministic experiment inputs for backtest and paper research runs.
//!
//! This module records identities and assumptions; it does not load data,
//! execute strategies, or grant access to live-funds adapters.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;

use crate::contracts::ExecutionMode;

pub const EXPERIMENT_SCHEMA_VERSION: u16 = 1;
const MAX_TEXT_BYTES: usize = 256;
const MAX_ASSUMPTIONS: usize = 128;
pub const MAX_INPUT_JSON_BYTES: usize = 64 * 1024;

/// Immutable identities required to locate the exact inputs used by a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentProvenance {
    pub data_snapshot_id: String,
    pub data_snapshot_digest: String,
    pub configuration_digest: String,
    pub code_revision: String,
    pub adapter_fixture_digest: String,
}

/// The deterministic time interval and evaluation clock for an experiment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentClock {
    pub start_epoch_seconds: u64,
    pub end_epoch_seconds: u64,
    pub evaluation_epoch_seconds: u64,
}

/// A named assumption retained as part of the experiment identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentAssumption {
    pub name: String,
    pub value: String,
}

/// Explicit cost inputs; all values are deterministic integer minor units or
/// basis points, avoiding floating-point replay differences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentCosts {
    pub commission_bps: u64,
    pub slippage_bps: u64,
    pub fixed_cost_minor: u64,
}

/// The complete immutable input identity for one non-live experiment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentInput {
    pub schema_version: u16,
    pub experiment_id: String,
    pub strategy_id: String,
    pub mode: ExecutionMode,
    pub provenance: ExperimentProvenance,
    pub clock: ExperimentClock,
    pub randomness_seed: u64,
    pub costs: ExperimentCosts,
    pub assumptions: Vec<ExperimentAssumption>,
    pub input_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum ExperimentInputError {
    UnsupportedVersion { requested: u16 },
    MissingField { field: &'static str },
    FieldTooLong { field: &'static str },
    InvalidClock,
    TooManyAssumptions,
    UnorderedAssumptions,
    DuplicateAssumption { name: String },
    InvalidDigest,
}

impl fmt::Display for ExperimentInputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion { requested } => {
                write!(
                    formatter,
                    "unsupported experiment schema version {requested}"
                )
            }
            Self::MissingField { field } => write!(formatter, "missing experiment field {field}"),
            Self::FieldTooLong { field } => {
                write!(formatter, "experiment field {field} is too long")
            }
            Self::InvalidClock => write!(formatter, "experiment clock is not ordered"),
            Self::TooManyAssumptions => write!(formatter, "too many experiment assumptions"),
            Self::UnorderedAssumptions => write!(formatter, "experiment assumptions are unordered"),
            Self::DuplicateAssumption { name } => {
                write!(formatter, "duplicate experiment assumption {name}")
            }
            Self::InvalidDigest => write!(formatter, "experiment input digest does not match"),
        }
    }
}

impl std::error::Error for ExperimentInputError {}

impl ExperimentInput {
    /// Deserialize a bounded JSON input before allocating its fields.
    pub fn from_json_str(encoded: &str) -> Result<Self, serde_json::Error> {
        if encoded.len() > MAX_INPUT_JSON_BYTES {
            return Err(<serde_json::Error as serde::de::Error>::custom(
                "experiment input JSON exceeds the maximum size",
            ));
        }
        serde_json::from_str(encoded)
    }

    /// Construct an input and bind its digest to every supplied field.
    pub fn new(
        experiment_id: impl Into<String>,
        strategy_id: impl Into<String>,
        mode: ExecutionMode,
        provenance: ExperimentProvenance,
        clock: ExperimentClock,
        randomness_seed: u64,
        costs: ExperimentCosts,
        assumptions: Vec<ExperimentAssumption>,
    ) -> Self {
        let mut input = Self {
            schema_version: EXPERIMENT_SCHEMA_VERSION,
            experiment_id: experiment_id.into(),
            strategy_id: strategy_id.into(),
            mode,
            provenance,
            clock,
            randomness_seed,
            costs,
            assumptions,
            input_digest: String::new(),
        };
        input.input_digest = input.computed_input_digest();
        input
    }

    /// Compute the canonical SHA-256 identity without the stored digest.
    pub fn computed_input_digest(&self) -> String {
        #[derive(Serialize)]
        struct DigestInput<'a> {
            schema_version: u16,
            experiment_id: &'a str,
            strategy_id: &'a str,
            mode: ExecutionMode,
            provenance: &'a ExperimentProvenance,
            clock: ExperimentClock,
            randomness_seed: u64,
            costs: ExperimentCosts,
            assumptions: &'a [ExperimentAssumption],
        }

        let input = DigestInput {
            schema_version: self.schema_version,
            experiment_id: &self.experiment_id,
            strategy_id: &self.strategy_id,
            mode: self.mode,
            provenance: &self.provenance,
            clock: self.clock,
            randomness_seed: self.randomness_seed,
            costs: self.costs,
            assumptions: &self.assumptions,
        };
        let encoded = serde_json::to_vec(&input).expect("experiment digest input is serializable");
        Sha256::digest(encoded)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    pub fn validate(&self) -> Result<(), ExperimentInputError> {
        if self.schema_version != EXPERIMENT_SCHEMA_VERSION {
            return Err(ExperimentInputError::UnsupportedVersion {
                requested: self.schema_version,
            });
        }
        for (field, value) in [
            ("experiment_id", &self.experiment_id),
            ("strategy_id", &self.strategy_id),
            ("data_snapshot_id", &self.provenance.data_snapshot_id),
            (
                "data_snapshot_digest",
                &self.provenance.data_snapshot_digest,
            ),
            (
                "configuration_digest",
                &self.provenance.configuration_digest,
            ),
            ("code_revision", &self.provenance.code_revision),
            (
                "adapter_fixture_digest",
                &self.provenance.adapter_fixture_digest,
            ),
            ("input_digest", &self.input_digest),
        ] {
            if value.is_empty() {
                return Err(ExperimentInputError::MissingField { field });
            }
            if value.len() > MAX_TEXT_BYTES {
                return Err(ExperimentInputError::FieldTooLong { field });
            }
        }
        if self.clock.start_epoch_seconds > self.clock.end_epoch_seconds
            || self.clock.evaluation_epoch_seconds < self.clock.start_epoch_seconds
            || self.clock.evaluation_epoch_seconds > self.clock.end_epoch_seconds
        {
            return Err(ExperimentInputError::InvalidClock);
        }
        if self.assumptions.len() > MAX_ASSUMPTIONS {
            return Err(ExperimentInputError::TooManyAssumptions);
        }
        let mut previous_name: Option<&str> = None;
        for assumption in &self.assumptions {
            if assumption.name.is_empty() || assumption.value.is_empty() {
                return Err(ExperimentInputError::MissingField {
                    field: "assumption",
                });
            }
            if assumption.name.len() > MAX_TEXT_BYTES || assumption.value.len() > MAX_TEXT_BYTES {
                return Err(ExperimentInputError::FieldTooLong {
                    field: "assumption",
                });
            }
            if previous_name.is_some_and(|previous| previous >= assumption.name.as_str()) {
                if previous_name == Some(assumption.name.as_str()) {
                    return Err(ExperimentInputError::DuplicateAssumption {
                        name: assumption.name.clone(),
                    });
                }
                return Err(ExperimentInputError::UnorderedAssumptions);
            }
            previous_name = Some(&assumption.name);
        }
        if self.input_digest != self.computed_input_digest() {
            return Err(ExperimentInputError::InvalidDigest);
        }
        Ok(())
    }
}
