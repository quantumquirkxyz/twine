//! Deterministic, replayable backtest execution around [`ExperimentInput`].

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt;

use crate::contracts::{ExecutionMode, OrderSide};
use crate::experiment::ExperimentInput;

pub const BACKTEST_RESULT_SCHEMA_VERSION: u16 = 2;
pub const MAX_SNAPSHOT_BARS: usize = 100_000;
pub const MAX_ACTIONS_PER_BAR: usize = 1_024;
pub const MAX_RESULT_FILLS: usize = 1_000_000;
const MAX_SNAPSHOT_TEXT_BYTES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketBar {
    pub epoch_seconds: u64,
    pub instrument: String,
    pub price_minor: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapshotAvailability {
    Available,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSnapshot {
    pub snapshot_id: String,
    pub snapshot_digest: String,
    pub bars: Vec<MarketBar>,
    pub cadence_seconds: u64,
    pub availability: SnapshotAvailability,
}

impl DataSnapshot {
    /// Represent a source that could not provide a fixed snapshot.
    pub fn unavailable() -> Self {
        Self {
            snapshot_id: String::new(),
            snapshot_digest: String::new(),
            bars: Vec::new(),
            cadence_seconds: 0,
            availability: SnapshotAvailability::Unavailable,
        }
    }

    pub fn new(snapshot_id: impl Into<String>, bars: Vec<MarketBar>, cadence_seconds: u64) -> Self {
        let bar_count = bars.len();
        let mut snapshot = Self {
            snapshot_id: snapshot_id.into(),
            snapshot_digest: String::new(),
            bars,
            cadence_seconds,
            availability: SnapshotAvailability::Available,
        };
        snapshot.snapshot_digest = if bar_count <= MAX_SNAPSHOT_BARS {
            snapshot.computed_digest()
        } else {
            String::new()
        };
        snapshot
    }

    pub fn with_cadence(mut self, cadence_seconds: u64) -> Self {
        self.cadence_seconds = cadence_seconds;
        self.snapshot_digest = if self.bars.len() <= MAX_SNAPSHOT_BARS {
            self.computed_digest()
        } else {
            String::new()
        };
        self
    }

    pub fn computed_digest(&self) -> String {
        if self.bars.len() > MAX_SNAPSHOT_BARS
            || self.snapshot_id.len() > MAX_SNAPSHOT_TEXT_BYTES
            || self
                .bars
                .iter()
                .any(|bar| bar.instrument.len() > MAX_SNAPSHOT_TEXT_BYTES)
        {
            return String::new();
        }
        #[derive(Serialize)]
        struct DigestInput<'a> {
            snapshot_id: &'a str,
            bars: &'a [MarketBar],
            cadence_seconds: u64,
            availability: SnapshotAvailability,
        }
        let encoded = serde_json::to_vec(&DigestInput {
            snapshot_id: &self.snapshot_id,
            bars: &self.bars,
            cadence_seconds: self.cadence_seconds,
            availability: self.availability,
        })
        .expect("backtest snapshot is serializable");
        hex_digest(encoded)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrategyAction {
    pub instrument: String,
    pub side: OrderSide,
    pub quantity: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct StrategyContext<'a> {
    pub input: &'a ExperimentInput,
    pub bar: &'a MarketBar,
    /// This slice ends at `bar`; future bars are never made visible.
    pub visible_bars: &'a [MarketBar],
    /// Seed supplied by the fixed experiment input. Strategies must derive any
    /// random choices only from this seed and their visible prefix.
    pub randomness_seed: u64,
}

pub trait Strategy {
    fn on_bar(
        &self,
        context: StrategyContext<'_>,
    ) -> Result<Box<dyn Iterator<Item = StrategyAction> + '_>, String>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacktestFill {
    pub epoch_seconds: u64,
    pub instrument: String,
    pub side: OrderSide,
    pub quantity: u64,
    pub gross_value_minor: u64,
    pub commission_minor: u64,
    pub slippage_minor: u64,
    pub fixed_cost_minor: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacktestResult {
    pub schema_version: u16,
    pub experiment_id: String,
    pub strategy_id: String,
    pub input_digest: String,
    pub snapshot_digest: String,
    pub reproducibility: ReproducibilityMetadata,
    pub bars_processed: u64,
    pub fills: Vec<BacktestFill>,
    pub leakage_checks: LeakageChecks,
    pub ordering_checks: OrderingChecks,
    pub output_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReproducibilityMetadata {
    pub clock: crate::experiment::ExperimentClock,
    pub randomness_seed: u64,
    pub costs: crate::experiment::ExperimentCosts,
    pub assumptions: Vec<crate::experiment::ExperimentAssumption>,
    pub provenance: crate::experiment::ExperimentProvenance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeakageChecks {
    pub future_bars_hidden: bool,
    pub maximum_visible_epoch_seconds: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderingChecks {
    pub strictly_ordered: bool,
    pub duplicate_bars_rejected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BacktestError {
    InvalidInput(String),
    StaleSnapshot {
        expected_id: String,
        actual_id: String,
        expected_digest: String,
        actual_digest: String,
    },
    DataUnavailable,
    EmptySnapshot,
    InvalidBar {
        index: usize,
        reason: &'static str,
    },
    OutOfOrderData {
        previous: MarketBar,
        current: MarketBar,
    },
    DuplicateBar {
        bar: MarketBar,
    },
    BarOutsideClock {
        bar: MarketBar,
    },
    UnknownInstrument {
        instrument: String,
    },
    ZeroQuantity {
        instrument: String,
    },
    ArithmeticOverflow,
    ResourceLimitExceeded {
        resource: &'static str,
        limit: usize,
    },
    StrategyFailure {
        message: String,
    },
    FixtureMismatch {
        expected: String,
        actual: String,
    },
    UnsupportedMode {
        mode: ExecutionMode,
    },
}

impl fmt::Display for BacktestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(message) => write!(formatter, "invalid experiment input: {message}"),
            Self::StaleSnapshot { .. } => write!(formatter, "data snapshot is stale"),
            Self::DataUnavailable => write!(formatter, "data snapshot is unavailable"),
            Self::EmptySnapshot => write!(formatter, "data snapshot is empty"),
            Self::InvalidBar { index, reason } => {
                write!(formatter, "invalid bar {index}: {reason}")
            }
            Self::OutOfOrderData { .. } => write!(formatter, "data bars are out of order"),
            Self::DuplicateBar { .. } => {
                write!(formatter, "data snapshot contains a duplicate bar")
            }
            Self::BarOutsideClock { .. } => {
                write!(formatter, "bar is outside the experiment clock")
            }
            Self::UnknownInstrument { instrument } => {
                write!(formatter, "unknown instrument {instrument}")
            }
            Self::ZeroQuantity { instrument } => {
                write!(formatter, "zero quantity for {instrument}")
            }
            Self::ArithmeticOverflow => write!(formatter, "backtest cost arithmetic overflowed"),
            Self::ResourceLimitExceeded { resource, limit } => {
                write!(formatter, "backtest {resource} exceeds limit {limit}")
            }
            Self::StrategyFailure { message } => write!(formatter, "strategy failed: {message}"),
            Self::FixtureMismatch { .. } => write!(formatter, "adapter fixture digest mismatch"),
            Self::UnsupportedMode { mode } => {
                write!(formatter, "unsupported backtest mode: {mode:?}")
            }
        }
    }
}

impl std::error::Error for BacktestError {}

pub struct BacktestRunner;

impl BacktestRunner {
    pub fn run(
        input: &ExperimentInput,
        snapshot: &DataSnapshot,
        fixture_digest: &str,
        strategy: &dyn Strategy,
    ) -> Result<BacktestResult, BacktestError> {
        input
            .validate()
            .map_err(|error| BacktestError::InvalidInput(error.to_string()))?;
        if input.mode != ExecutionMode::Backtest {
            return Err(BacktestError::UnsupportedMode { mode: input.mode });
        }
        if fixture_digest != input.provenance.adapter_fixture_digest {
            return Err(BacktestError::FixtureMismatch {
                expected: input.provenance.adapter_fixture_digest.clone(),
                actual: fixture_digest.to_owned(),
            });
        }
        if snapshot.bars.len() > MAX_SNAPSHOT_BARS {
            return Err(BacktestError::ResourceLimitExceeded {
                resource: "bars",
                limit: MAX_SNAPSHOT_BARS,
            });
        }
        if snapshot.snapshot_id.len() > MAX_SNAPSHOT_TEXT_BYTES
            || snapshot
                .bars
                .iter()
                .any(|bar| bar.instrument.len() > MAX_SNAPSHOT_TEXT_BYTES)
        {
            return Err(BacktestError::ResourceLimitExceeded {
                resource: "snapshot text",
                limit: MAX_SNAPSHOT_TEXT_BYTES,
            });
        }
        if snapshot.availability == SnapshotAvailability::Unavailable {
            return Err(BacktestError::DataUnavailable);
        }
        Self::validate_snapshot(input, snapshot)?;

        let mut fills = Vec::new();
        for (index, bar) in snapshot.bars.iter().enumerate() {
            let actions = strategy
                .on_bar(StrategyContext {
                    input,
                    bar,
                    visible_bars: &snapshot.bars[..=index],
                    randomness_seed: input.randomness_seed,
                })
                .map_err(|message| BacktestError::StrategyFailure { message })?;
            for (action_index, action) in actions.enumerate() {
                if action_index >= MAX_ACTIONS_PER_BAR {
                    return Err(BacktestError::ResourceLimitExceeded {
                        resource: "actions per bar",
                        limit: MAX_ACTIONS_PER_BAR,
                    });
                }
                if action.quantity == 0 {
                    return Err(BacktestError::ZeroQuantity {
                        instrument: action.instrument,
                    });
                }
                if action.instrument != bar.instrument {
                    return Err(BacktestError::UnknownInstrument {
                        instrument: action.instrument,
                    });
                }
                let gross = bar
                    .price_minor
                    .checked_mul(action.quantity)
                    .ok_or(BacktestError::ArithmeticOverflow)?;
                let commission = gross
                    .checked_mul(input.costs.commission_bps)
                    .ok_or(BacktestError::ArithmeticOverflow)?
                    / 10_000;
                let slippage = gross
                    .checked_mul(input.costs.slippage_bps)
                    .ok_or(BacktestError::ArithmeticOverflow)?
                    / 10_000;
                if fills.len() >= MAX_RESULT_FILLS {
                    return Err(BacktestError::ResourceLimitExceeded {
                        resource: "fills",
                        limit: MAX_RESULT_FILLS,
                    });
                }
                fills.push(BacktestFill {
                    epoch_seconds: bar.epoch_seconds,
                    instrument: action.instrument,
                    side: action.side,
                    quantity: action.quantity,
                    gross_value_minor: gross,
                    commission_minor: commission,
                    slippage_minor: slippage,
                    fixed_cost_minor: input.costs.fixed_cost_minor,
                });
            }
        }

        let mut result = BacktestResult {
            schema_version: BACKTEST_RESULT_SCHEMA_VERSION,
            experiment_id: input.experiment_id.clone(),
            strategy_id: input.strategy_id.clone(),
            input_digest: input.input_digest.clone(),
            snapshot_digest: snapshot.snapshot_digest.clone(),
            reproducibility: ReproducibilityMetadata {
                clock: input.clock,
                randomness_seed: input.randomness_seed,
                costs: input.costs,
                assumptions: input.assumptions.clone(),
                provenance: input.provenance.clone(),
            },
            bars_processed: snapshot.bars.len() as u64,
            fills,
            leakage_checks: LeakageChecks {
                future_bars_hidden: true,
                maximum_visible_epoch_seconds: snapshot
                    .bars
                    .last()
                    .map_or(input.clock.start_epoch_seconds, |bar| bar.epoch_seconds),
            },
            ordering_checks: OrderingChecks {
                strictly_ordered: true,
                duplicate_bars_rejected: true,
            },
            output_digest: String::new(),
        };
        result.output_digest = result.computed_output_digest();
        Ok(result)
    }

    fn validate_snapshot(
        input: &ExperimentInput,
        snapshot: &DataSnapshot,
    ) -> Result<(), BacktestError> {
        if snapshot.snapshot_id != input.provenance.data_snapshot_id
            || snapshot.snapshot_digest != input.provenance.data_snapshot_digest
            || snapshot.snapshot_digest != snapshot.computed_digest()
        {
            return Err(BacktestError::StaleSnapshot {
                expected_id: input.provenance.data_snapshot_id.clone(),
                actual_id: snapshot.snapshot_id.clone(),
                expected_digest: input.provenance.data_snapshot_digest.clone(),
                actual_digest: snapshot.snapshot_digest.clone(),
            });
        }
        if snapshot.bars.is_empty() {
            return Err(BacktestError::EmptySnapshot);
        }
        let mut previous: Option<&MarketBar> = None;
        let mut first_by_instrument: HashMap<&str, u64> = HashMap::new();
        let mut previous_by_instrument: HashMap<&str, u64> = HashMap::new();
        for (index, bar) in snapshot.bars.iter().enumerate() {
            if bar.instrument.is_empty() {
                return Err(BacktestError::InvalidBar {
                    index,
                    reason: "instrument is empty",
                });
            }
            if bar.price_minor == 0 {
                return Err(BacktestError::InvalidBar {
                    index,
                    reason: "price is zero",
                });
            }
            if bar.epoch_seconds < input.clock.start_epoch_seconds
                || bar.epoch_seconds > input.clock.end_epoch_seconds
            {
                return Err(BacktestError::BarOutsideClock { bar: bar.clone() });
            }
            if let Some(previous) = previous {
                if (bar.epoch_seconds, &bar.instrument)
                    < (previous.epoch_seconds, &previous.instrument)
                {
                    return Err(BacktestError::OutOfOrderData {
                        previous: previous.clone(),
                        current: bar.clone(),
                    });
                }
                if bar.epoch_seconds == previous.epoch_seconds
                    && bar.instrument == previous.instrument
                {
                    return Err(BacktestError::DuplicateBar { bar: bar.clone() });
                }
                if let Some(previous_epoch) = previous_by_instrument.get(bar.instrument.as_str()) {
                    let expected_epoch = previous_epoch
                        .checked_add(snapshot.cadence_seconds)
                        .ok_or(BacktestError::ArithmeticOverflow)?;
                    if bar.epoch_seconds != expected_epoch {
                        return Err(BacktestError::InvalidBar {
                            index,
                            reason: "missing bar cadence",
                        });
                    }
                }
            }
            first_by_instrument
                .entry(&bar.instrument)
                .or_insert(bar.epoch_seconds);
            previous_by_instrument.insert(&bar.instrument, bar.epoch_seconds);
            previous = Some(bar);
        }
        for (instrument, first_epoch) in first_by_instrument {
            let last_epoch = previous_by_instrument[&instrument];
            if first_epoch != input.clock.start_epoch_seconds {
                return Err(BacktestError::InvalidBar {
                    index: 0,
                    reason: "missing leading bar cadence",
                });
            }
            if last_epoch != input.clock.end_epoch_seconds {
                return Err(BacktestError::InvalidBar {
                    index: snapshot.bars.len() - 1,
                    reason: "missing trailing bar cadence",
                });
            }
        }
        Ok(())
    }
}

impl BacktestResult {
    /// Compare two replay outputs under the parent experiment contract.
    ///
    /// Equivalence is deliberately strict: both results must be valid and all
    /// versioned output fields, including the canonical output digest, must
    /// match. Invalid or partially-mutated results are never equivalent.
    pub fn equivalent_to(&self, other: &Self) -> bool {
        self.validate() && other.validate() && self == other
    }

    pub fn computed_output_digest(&self) -> String {
        #[derive(Serialize)]
        struct DigestInput<'a> {
            schema_version: u16,
            experiment_id: &'a str,
            strategy_id: &'a str,
            input_digest: &'a str,
            snapshot_digest: &'a str,
            reproducibility: &'a ReproducibilityMetadata,
            bars_processed: u64,
            fills: &'a [BacktestFill],
            leakage_checks: LeakageChecks,
            ordering_checks: OrderingChecks,
        }
        let encoded = serde_json::to_vec(&DigestInput {
            schema_version: self.schema_version,
            experiment_id: &self.experiment_id,
            strategy_id: &self.strategy_id,
            input_digest: &self.input_digest,
            snapshot_digest: &self.snapshot_digest,
            reproducibility: &self.reproducibility,
            bars_processed: self.bars_processed,
            fills: &self.fills,
            leakage_checks: self.leakage_checks,
            ordering_checks: self.ordering_checks,
        })
        .expect("backtest result is serializable");
        hex_digest(encoded)
    }

    pub fn validate(&self) -> bool {
        let fills_are_valid = self.fills.windows(2).all(|pair| {
            (pair[0].epoch_seconds, &pair[0].instrument)
                <= (pair[1].epoch_seconds, &pair[1].instrument)
        }) && self
            .fills
            .iter()
            .all(|fill| !fill.instrument.is_empty() && fill.quantity > 0);
        self.schema_version == BACKTEST_RESULT_SCHEMA_VERSION
            && !self.experiment_id.is_empty()
            && !self.strategy_id.is_empty()
            && !self.input_digest.is_empty()
            && !self.snapshot_digest.is_empty()
            && self.bars_processed <= MAX_SNAPSHOT_BARS as u64
            && self.fills.len() <= MAX_RESULT_FILLS
            && fills_are_valid
            && self.leakage_checks.future_bars_hidden
            && self.ordering_checks.strictly_ordered
            && self.ordering_checks.duplicate_bars_rejected
            && self.output_digest == self.computed_output_digest()
    }
}

fn hex_digest(encoded: Vec<u8>) -> String {
    Sha256::digest(encoded)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
