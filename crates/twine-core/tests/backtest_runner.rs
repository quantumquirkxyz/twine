use twine_core::{
    BacktestError, BacktestRunner, DataSnapshot, ExecutionMode, ExperimentAssumption,
    ExperimentClock, ExperimentCosts, ExperimentInput, ExperimentProvenance, MarketBar, OrderSide,
    Strategy, StrategyAction, StrategyContext,
};

fn snapshot() -> DataSnapshot {
    DataSnapshot::new(
        "bars-1",
        vec![
            MarketBar {
                epoch_seconds: 100,
                instrument: "BTC".to_owned(),
                price_minor: 10_000,
            },
            MarketBar {
                epoch_seconds: 200,
                instrument: "BTC".to_owned(),
                price_minor: 10_100,
            },
        ],
        100,
    )
}

fn input(snapshot: &DataSnapshot) -> ExperimentInput {
    ExperimentInput::new(
        "experiment-1",
        "test-strategy",
        ExecutionMode::Backtest,
        ExperimentProvenance {
            data_snapshot_id: snapshot.snapshot_id.clone(),
            data_snapshot_digest: snapshot.snapshot_digest.clone(),
            configuration_digest: "config".to_owned(),
            code_revision: "revision".to_owned(),
            adapter_fixture_digest: "fixture".to_owned(),
        },
        ExperimentClock {
            start_epoch_seconds: 100,
            end_epoch_seconds: 200,
            evaluation_epoch_seconds: 200,
        },
        7,
        ExperimentCosts {
            commission_bps: 10,
            slippage_bps: 5,
            fixed_cost_minor: 0,
        },
        vec![ExperimentAssumption {
            name: "currency".to_owned(),
            value: "USD".to_owned(),
        }],
    )
}

struct BuyOnFirstBar;

impl Strategy for BuyOnFirstBar {
    fn on_bar(
        &self,
        context: StrategyContext<'_>,
    ) -> Result<Box<dyn Iterator<Item = StrategyAction> + '_>, String> {
        assert_eq!(context.visible_bars.last().unwrap(), context.bar);
        assert!(context.visible_bars.len() <= 2);
        if context.visible_bars.len() == 1 {
            Ok(Box::new(
                vec![StrategyAction {
                    instrument: context.bar.instrument.clone(),
                    side: OrderSide::Buy,
                    quantity: 2,
                }]
                .into_iter(),
            ))
        } else {
            Ok(Box::new(std::iter::empty()))
        }
    }
}

#[test]
fn fixed_snapshot_replays_to_the_same_result_digest() {
    let data = snapshot();
    let experiment = input(&data);
    let first = BacktestRunner::run(&experiment, &data, "fixture", &mut BuyOnFirstBar).unwrap();
    let second = BacktestRunner::run(&experiment, &data, "fixture", &mut BuyOnFirstBar).unwrap();

    assert_eq!(first, second);
    assert!(first.equivalent_to(&second));
    assert_eq!(first.strategy_id, "test-strategy");
    assert_eq!(
        first.output_digest,
        "b6a57c223123ca6a91d4f6d3c447484fdfdd963fdd22b7eee78b239d9ef3d88d"
    );
    assert!(first.validate());
    assert_eq!(first.bars_processed, 2);
    assert_eq!(first.fills[0].gross_value_minor, 20_000);
}

#[test]
fn invalid_or_mutated_results_are_not_replay_equivalent() {
    let data = snapshot();
    let experiment = input(&data);
    let result = BacktestRunner::run(&experiment, &data, "fixture", &BuyOnFirstBar).unwrap();
    let mut mutated = result.clone();
    mutated.fills[0].quantity += 1;

    assert!(!result.equivalent_to(&mutated));
}

#[test]
fn stale_snapshot_is_rejected_before_strategy_execution() {
    let data = snapshot();
    let experiment = input(&data);
    let mut changed = data.clone();
    changed.bars[1].price_minor += 1;

    assert!(matches!(
        BacktestRunner::run(&experiment, &changed, "fixture", &mut BuyOnFirstBar),
        Err(BacktestError::StaleSnapshot { .. })
    ));
}

#[test]
fn unavailable_snapshot_fails_explicitly_before_strategy_execution() {
    let data = snapshot();
    let experiment = input(&data);

    assert!(matches!(
        BacktestRunner::run(
            &experiment,
            &DataSnapshot::unavailable("bars-unavailable"),
            "fixture",
            &BuyOnFirstBar
        ),
        Err(BacktestError::DataUnavailable)
    ));
}

#[test]
fn malformed_empty_digest_is_not_treated_as_unavailable() {
    let data = snapshot();
    let experiment = input(&data);
    let mut malformed = data.clone();
    malformed.snapshot_digest.clear();

    assert!(matches!(
        BacktestRunner::run(&experiment, &malformed, "fixture", &BuyOnFirstBar),
        Err(BacktestError::StaleSnapshot { .. })
    ));
}

#[test]
fn oversized_snapshot_is_rejected_as_a_resource_limit() {
    let data = DataSnapshot::new(
        "bars-too-large",
        vec![
            MarketBar {
                epoch_seconds: 100,
                instrument: "BTC".to_owned(),
                price_minor: 10_000,
            };
            100_001
        ],
        100,
    );
    let experiment = input(&snapshot());

    assert!(matches!(
        BacktestRunner::run(&experiment, &data, "fixture", &BuyOnFirstBar),
        Err(BacktestError::ResourceLimitExceeded {
            resource: "bars",
            ..
        })
    ));
}

#[test]
fn oversized_snapshot_identity_is_rejected_as_a_resource_limit() {
    let data = DataSnapshot::new("x".repeat(257), Vec::new(), 100);
    let experiment = input(&snapshot());

    assert!(matches!(
        BacktestRunner::run(&experiment, &data, "fixture", &BuyOnFirstBar),
        Err(BacktestError::ResourceLimitExceeded {
            resource: "snapshot text",
            ..
        })
    ));
}

#[test]
fn mismatched_adapter_fixture_is_rejected() {
    let data = snapshot();
    let experiment = input(&data);

    assert!(matches!(
        BacktestRunner::run(&experiment, &data, "different-fixture", &mut BuyOnFirstBar),
        Err(BacktestError::FixtureMismatch { .. })
    ));
}

#[test]
fn out_of_order_and_duplicate_bars_fail_closed() {
    let data = snapshot();
    let mut out_of_order = data.clone();
    out_of_order.bars.swap(0, 1);
    out_of_order.snapshot_digest = out_of_order.computed_digest();
    let experiment = input(&out_of_order);
    assert!(matches!(
        BacktestRunner::run(&experiment, &out_of_order, "fixture", &mut BuyOnFirstBar),
        Err(BacktestError::OutOfOrderData { .. })
    ));

    let mut duplicate = data.clone();
    duplicate.bars.push(duplicate.bars[1].clone());
    duplicate.snapshot_digest = duplicate.computed_digest();
    let experiment = input(&duplicate);
    assert!(matches!(
        BacktestRunner::run(&experiment, &duplicate, "fixture", &mut BuyOnFirstBar),
        Err(BacktestError::DuplicateBar { .. })
    ));
}

#[test]
fn future_bars_are_not_visible_to_strategy() {
    struct VisibilityProbe;
    impl Strategy for VisibilityProbe {
        fn on_bar(
            &self,
            context: StrategyContext<'_>,
        ) -> Result<Box<dyn Iterator<Item = StrategyAction> + '_>, String> {
            if context
                .visible_bars
                .iter()
                .any(|bar| bar.epoch_seconds > context.bar.epoch_seconds)
            {
                return Err("future bar leaked".to_owned());
            }
            Ok(Box::new(std::iter::empty()))
        }
    }

    let data = snapshot();
    let experiment = input(&data);
    let result = BacktestRunner::run(&experiment, &data, "fixture", &mut VisibilityProbe).unwrap();
    assert!(result.leakage_checks.future_bars_hidden);
}

#[test]
fn invalid_input_and_schema_versions_fail_closed() {
    let data = snapshot();
    let mut experiment = input(&data);
    experiment.schema_version += 1;
    assert!(matches!(
        BacktestRunner::run(&experiment, &data, "fixture", &mut BuyOnFirstBar),
        Err(BacktestError::InvalidInput(_))
    ));

    let result = BacktestRunner::run(&input(&data), &data, "fixture", &mut BuyOnFirstBar).unwrap();
    let mut changed_result = result;
    changed_result.schema_version += 1;
    assert!(!changed_result.validate());

    let mut invalid_fill_result =
        BacktestRunner::run(&input(&data), &data, "fixture", &BuyOnFirstBar).unwrap();
    invalid_fill_result.fills[0].quantity = 0;
    invalid_fill_result.output_digest = invalid_fill_result.computed_output_digest();
    assert!(!invalid_fill_result.validate());

    let mut invalid_identity_result =
        BacktestRunner::run(&input(&data), &data, "fixture", &BuyOnFirstBar).unwrap();
    invalid_identity_result.strategy_id.clear();
    invalid_identity_result.output_digest = invalid_identity_result.computed_output_digest();
    assert!(!invalid_identity_result.validate());
}

#[test]
fn missing_cadence_is_rejected() {
    let data = DataSnapshot::new(
        "bars-gap",
        vec![
            MarketBar {
                epoch_seconds: 100,
                instrument: "BTC".to_owned(),
                price_minor: 10_000,
            },
            MarketBar {
                epoch_seconds: 200,
                instrument: "BTC".to_owned(),
                price_minor: 10_100,
            },
        ],
        0,
    )
    .with_cadence(50);
    let experiment = input(&data);
    assert!(matches!(
        BacktestRunner::run(&experiment, &data, "fixture", &mut BuyOnFirstBar),
        Err(BacktestError::InvalidBar {
            reason: "missing bar cadence",
            ..
        })
    ));
}

#[test]
fn missing_cadence_is_rejected_per_instrument_when_bars_are_interleaved() {
    let data = DataSnapshot::new(
        "bars-interleaved-gap",
        vec![
            MarketBar {
                epoch_seconds: 100,
                instrument: "BTC".to_owned(),
                price_minor: 10_000,
            },
            MarketBar {
                epoch_seconds: 100,
                instrument: "ETH".to_owned(),
                price_minor: 2_000,
            },
            MarketBar {
                epoch_seconds: 200,
                instrument: "BTC".to_owned(),
                price_minor: 10_100,
            },
        ],
        0,
    )
    .with_cadence(50);
    let experiment = input(&data);
    assert!(matches!(
        BacktestRunner::run(&experiment, &data, "fixture", &mut BuyOnFirstBar),
        Err(BacktestError::InvalidBar {
            reason: "missing bar cadence",
            ..
        })
    ));
}

#[test]
fn each_instrument_must_cover_the_experiment_clock() {
    let data = DataSnapshot::new(
        "bars-boundary-gap",
        vec![
            MarketBar {
                epoch_seconds: 100,
                instrument: "BTC".to_owned(),
                price_minor: 10_000,
            },
            MarketBar {
                epoch_seconds: 200,
                instrument: "BTC".to_owned(),
                price_minor: 10_100,
            },
            MarketBar {
                epoch_seconds: 200,
                instrument: "ETH".to_owned(),
                price_minor: 2_000,
            },
        ],
        100,
    );
    let experiment = input(&data);
    assert!(matches!(
        BacktestRunner::run(&experiment, &data, "fixture", &BuyOnFirstBar),
        Err(BacktestError::InvalidBar {
            reason: "missing leading bar cadence",
            ..
        })
    ));
}
