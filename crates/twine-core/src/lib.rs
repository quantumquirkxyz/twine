//! Chain-agnostic domain primitives for Twine.
#![forbid(unsafe_code)]

pub mod adapter;
pub mod backtest;
pub mod buyer;
pub mod contracts;
pub mod experiment;
pub mod inventory;
pub mod lifecycle;
pub mod paper;
pub mod product;
pub mod readiness;
pub mod report;
pub mod sku;
pub mod store;

pub use adapter::{
    negotiate_api_version, Adapter, AdapterCapabilities, AdapterEndpoint, AdapterError,
    AdapterRequest, AdapterResponse, ApiVersion, CompatibilityError, ContentNegotiation,
    Credentials, HttpClient, HttpMethod, IdempotencyKey, PaperAdapter, RetryPolicy, VersionRange,
    WireError, SUBMIT_ENDPOINT,
};
pub use backtest::{
    BacktestError, BacktestFill, BacktestResult, BacktestRunner, DataSnapshot, LeakageChecks,
    MarketBar, OrderingChecks, ReproducibilityMetadata, SnapshotAvailability, Strategy,
    StrategyAction, StrategyContext, BACKTEST_RESULT_SCHEMA_VERSION, MAX_ACTIONS_PER_BAR,
    MAX_RESULT_FILLS, MAX_SNAPSHOT_BARS,
};
pub use buyer::WALK_IN_BUYER;
pub use contracts::{
    negotiate_version, AcceptanceEvidence, AuditEvent, AuditExport, AuthorizationGrant,
    CapabilityGrant, Command, CommandEnvelope, CommandScope, Decision, DecisionOutcome,
    DecisionPipeline, Event, ExecutionMode, ExecutionOutcome, InMemoryNonceStore, NonceRegistry,
    NonceStore, OrderSide, PipelineEvaluation, PolicyDecision, Proposal, RejectionEvidence,
    RejectionReason, RiskDecision, SubmitOrder, SupportedVersions, ValidationContext,
    CURRENT_SCHEMA_VERSION,
};
pub use experiment::{
    ExperimentAssumption, ExperimentClock, ExperimentCosts, ExperimentInput, ExperimentInputError,
    ExperimentProvenance, EXPERIMENT_SCHEMA_VERSION, MAX_INPUT_JSON_BYTES,
};
pub use inventory::{Inventory, InventoryError, InventoryItem};
pub use lifecycle::{
    Approval, ApprovalRequirement, CapabilityLifecycle, LifecycleAuditExport, LifecycleAuditStore,
    LifecycleEvent, LifecycleReason, RiskAction, MAX_LIFECYCLE_EXPORT_EVENTS,
};
pub use paper::{
    PaperAdapterError, PaperExecution, PaperSimulationInput, SolanaPaperAdapter, SOLANA_PAPER_VENUE,
};
pub use product::{Product, ProductError, MAX_PRODUCT_NAME_BYTES};
pub use readiness::{
    ApprovalRecord, EvidenceChecklist, EvidenceRecord, ReadinessEvidencePackage, ReadinessGate,
    ReadinessMode, ReadinessReason, ReadinessRole, ReadinessScope, RehearsalResult, ResidualRisk,
    READINESS_DEPLOYMENT_TARGET, READINESS_SCHEMA_VERSION,
};
pub use report::{InventoryReport, ProductReport, ReportError};
pub use sku::{Sku, SkuError, MAX_SKU_BYTES};
pub use store::{Store, StoreError, WalletAddress, MAX_MANAGERS};
