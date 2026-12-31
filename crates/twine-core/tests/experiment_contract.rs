use twine_core::{
    ExecutionMode, ExperimentAssumption, ExperimentClock, ExperimentCosts, ExperimentInput,
    ExperimentInputError, ExperimentProvenance, EXPERIMENT_SCHEMA_VERSION,
};

fn input() -> ExperimentInput {
    ExperimentInput::new(
        "experiment-001",
        "mean-reversion-v1",
        ExecutionMode::Backtest,
        ExperimentProvenance {
            data_snapshot_id: "bars-2026-12-30".to_owned(),
            data_snapshot_digest: "sha256:data".to_owned(),
            configuration_digest: "sha256:config".to_owned(),
            code_revision: "git:abc123".to_owned(),
            adapter_fixture_digest: "sha256:fixture".to_owned(),
        },
        ExperimentClock {
            start_epoch_seconds: 1_700_000_000,
            end_epoch_seconds: 1_700_086_400,
            evaluation_epoch_seconds: 1_700_086_400,
        },
        42,
        ExperimentCosts {
            commission_bps: 10,
            slippage_bps: 5,
            fixed_cost_minor: 100,
        },
        vec![
            ExperimentAssumption {
                name: "currency".to_owned(),
                value: "USDC".to_owned(),
            },
            ExperimentAssumption {
                name: "warmup_bars".to_owned(),
                value: "20".to_owned(),
            },
        ],
    )
}

#[test]
fn fixed_input_round_trips_with_the_same_identity() {
    let original = input();
    let encoded = serde_json::to_string(&original).unwrap();
    let replayed = ExperimentInput::from_json_str(&encoded).unwrap();

    assert_eq!(original, replayed);
    assert_eq!(replayed.validate(), Ok(()));
    assert_eq!(
        replayed.computed_input_digest(),
        "f891ee55feb2c834774bec9558d37a22d8824be40ba811dbc3565fcb997c5d80"
    );
}

#[test]
fn error_variants_and_input_size_limit_are_json_safe() {
    let error = ExperimentInputError::MissingField {
        field: "experiment_id",
    };
    assert_eq!(
        serde_json::to_string(&error).unwrap(),
        r#"{"code":"missing_field","field":"experiment_id"}"#
    );

    let too_large = format!(r#"{{"experiment_id":"{}"}}"#, "x".repeat(70_000));
    assert!(ExperimentInput::from_json_str(&too_large).is_err());
}

#[test]
fn empty_and_boundary_fields_are_rejected() {
    let mut empty = input();
    empty.experiment_id.clear();
    empty.input_digest = empty.computed_input_digest();
    assert_eq!(
        empty.validate(),
        Err(ExperimentInputError::MissingField {
            field: "experiment_id"
        })
    );

    let mut at_limit = input();
    at_limit.experiment_id = "x".repeat(256);
    at_limit.input_digest = at_limit.computed_input_digest();
    assert_eq!(at_limit.validate(), Ok(()));

    let mut over_limit = at_limit;
    over_limit.experiment_id.push('x');
    over_limit.input_digest = over_limit.computed_input_digest();
    assert_eq!(
        over_limit.validate(),
        Err(ExperimentInputError::FieldTooLong {
            field: "experiment_id"
        })
    );
}

#[test]
fn assumption_count_boundary_is_enforced() {
    let mut at_limit = input();
    at_limit.assumptions = (0..128)
        .map(|index| ExperimentAssumption {
            name: format!("assumption-{index:03}"),
            value: "enabled".to_owned(),
        })
        .collect();
    at_limit.input_digest = at_limit.computed_input_digest();
    assert_eq!(at_limit.validate(), Ok(()));

    at_limit.assumptions.push(ExperimentAssumption {
        name: "assumption-128".to_owned(),
        value: "enabled".to_owned(),
    });
    at_limit.input_digest = at_limit.computed_input_digest();
    assert_eq!(
        at_limit.validate(),
        Err(ExperimentInputError::TooManyAssumptions)
    );
}

#[test]
fn changed_provenance_or_seed_invalidates_the_digest() {
    let original = input();
    let mut changed = original.clone();
    changed.provenance.code_revision = "git:def456".to_owned();
    assert_eq!(changed.validate(), Err(ExperimentInputError::InvalidDigest));

    let mut changed_seed = original;
    changed_seed.randomness_seed = 43;
    assert_eq!(
        changed_seed.validate(),
        Err(ExperimentInputError::InvalidDigest)
    );
}

#[test]
fn invalid_clock_and_unordered_assumptions_fail_explicitly() {
    let mut clock = input();
    clock.clock.evaluation_epoch_seconds = clock.clock.start_epoch_seconds - 1;
    clock.input_digest = clock.computed_input_digest();
    assert_eq!(clock.validate(), Err(ExperimentInputError::InvalidClock));

    let mut assumptions = input();
    assumptions.assumptions.swap(0, 1);
    assumptions.input_digest = assumptions.computed_input_digest();
    assert_eq!(
        assumptions.validate(),
        Err(ExperimentInputError::UnorderedAssumptions)
    );
}

#[test]
fn schema_changes_are_rejected_even_with_a_recomputed_digest() {
    let mut changed = input();
    changed.schema_version = EXPERIMENT_SCHEMA_VERSION + 1;
    changed.input_digest = changed.computed_input_digest();

    assert_eq!(
        changed.validate(),
        Err(ExperimentInputError::UnsupportedVersion {
            requested: EXPERIMENT_SCHEMA_VERSION + 1
        })
    );
}
