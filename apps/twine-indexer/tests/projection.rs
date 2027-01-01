use serde_json::json;
use sqlx::{postgres::PgConnection, Connection, PgPool};
use std::time::{SystemTime, UNIX_EPOCH};

#[tokio::test]
async fn migration_and_event_identity_are_idempotent() -> Result<(), Box<dyn std::error::Error>> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => {
            eprintln!("skipping projection database test: DATABASE_URL is not configured");
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    let pool = PgPool::connect(&database_url).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let cluster = format!("integration-{nonce}");
    let signature = format!("signature-{nonce}");
    let program_id = "Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b";
    let payload = json!({"kind":"InventoryMovementRecorded","delta":"3"});

    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO indexed_transactions (cluster, signature, slot, success, program_id) VALUES ($1,$2,1,TRUE,$3)",
    )
    .bind(&cluster)
    .bind(&signature)
    .bind(program_id)
    .execute(&mut *tx)
    .await?;

    let first = sqlx::query(
        "INSERT INTO inventory_events (cluster, signature, event_ordinal, slot, store_address, event_type, schema_version, payload) \
         VALUES ($1,$2,0,1,'store-test','InventoryMovementRecorded',1,$3)",
    )
    .bind(&cluster)
    .bind(&signature)
    .bind(payload.clone())
    .execute(&mut *tx)
    .await?;
    assert_eq!(first.rows_affected(), 1);

    let same = sqlx::query(
        "INSERT INTO inventory_events (cluster, signature, event_ordinal, slot, store_address, event_type, schema_version, payload) \
         VALUES ($1,$2,0,1,'store-test','InventoryMovementRecorded',1,$3) \
         ON CONFLICT (cluster, signature, event_ordinal) DO UPDATE \
         SET payload = inventory_events.payload WHERE inventory_events.payload = EXCLUDED.payload",
    )
    .bind(&cluster)
    .bind(&signature)
    .bind(payload.clone())
    .execute(&mut *tx)
    .await?;
    assert_eq!(same.rows_affected(), 1);

    let conflict = sqlx::query(
        "INSERT INTO inventory_events (cluster, signature, event_ordinal, slot, store_address, event_type, schema_version, payload) \
         VALUES ($1,$2,0,1,'store-test','InventoryMovementRecorded',1,$3) \
         ON CONFLICT (cluster, signature, event_ordinal) DO UPDATE \
         SET payload = inventory_events.payload WHERE inventory_events.payload = EXCLUDED.payload",
    )
    .bind(&cluster)
    .bind(&signature)
    .bind(json!({"kind":"InventoryMovementRecorded","delta":"999"}))
    .execute(&mut *tx)
    .await?;
    assert_eq!(conflict.rows_affected(), 0);

    tx.rollback().await?;

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM indexed_transactions WHERE cluster = $1 AND signature = $2",
    )
    .bind(&cluster)
    .bind(&signature)
    .fetch_one(&pool)
    .await?;
    assert_eq!(count, 0, "rolled-back event and transaction must not leak");

    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn advisory_lease_allows_only_one_indexer_for_a_cluster_program_pair(
) -> Result<(), Box<dyn std::error::Error>> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => {
            eprintln!("skipping projection database test: DATABASE_URL is not configured");
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let lock_key = format!("twine-indexer-lease-test-{nonce}");

    let mut leader = PgConnection::connect(&database_url).await?;
    let mut contender = PgConnection::connect(&database_url).await?;

    let leader_acquired: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1, 0))")
            .bind(&lock_key)
            .fetch_one(&mut leader)
            .await?;
    assert!(leader_acquired);

    let contender_acquired: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1, 0))")
            .bind(&lock_key)
            .fetch_one(&mut contender)
            .await?;
    assert!(
        !contender_acquired,
        "a second worker must not acquire the same lease"
    );

    let released: bool = sqlx::query_scalar("SELECT pg_advisory_unlock(hashtextextended($1, 0))")
        .bind(&lock_key)
        .fetch_one(&mut leader)
        .await?;
    assert!(released);

    let acquired_after_release: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1, 0))")
            .bind(&lock_key)
            .fetch_one(&mut contender)
            .await?;
    assert!(acquired_after_release);

    let _ = sqlx::query_scalar::<_, bool>("SELECT pg_advisory_unlock(hashtextextended($1, 0))")
        .bind(&lock_key)
        .fetch_one(&mut contender)
        .await?;

    leader.close().await?;
    contender.close().await?;
    Ok(())
}

#[tokio::test]
async fn terminating_lease_backend_rolls_back_projection_and_allows_takeover(
) -> Result<(), Box<dyn std::error::Error>> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => {
            eprintln!("skipping projection database test: DATABASE_URL is not configured");
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    let pool = PgPool::connect(&database_url).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let cluster = format!("integration-lease-failure-{nonce}");
    let program_id = "Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b";
    let signature = format!("signature-{nonce}");
    let lock_key = format!("twine-indexer-lease-failure-{nonce}");
    let payload = json!({"kind":"InventoryMovementRecorded","delta":"3"});

    let mut leader = PgConnection::connect(&database_url).await?;
    let mut contender = PgConnection::connect(&database_url).await?;
    let mut terminator = PgConnection::connect(&database_url).await?;

    let leader_acquired: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1, 0))")
            .bind(&lock_key)
            .fetch_one(&mut leader)
            .await?;
    assert!(leader_acquired);

    let contender_before_failure: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1, 0))")
            .bind(&lock_key)
            .fetch_one(&mut contender)
            .await?;
    assert!(!contender_before_failure);

    let backend_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut leader)
        .await?;
    let mut tx = leader.begin().await?;
    sqlx::query(
        "INSERT INTO indexed_transactions (cluster, signature, slot, success, program_id) VALUES ($1,$2,7,TRUE,$3)",
    )
    .bind(&cluster)
    .bind(&signature)
    .bind(program_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO inventory_events (cluster, signature, event_ordinal, slot, store_address, event_type, schema_version, payload) \
         VALUES ($1,$2,0,7,'store-test','InventoryMovementRecorded',1,$3)",
    )
    .bind(&cluster)
    .bind(&signature)
    .bind(payload)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO indexer_cursors (cluster, program_id, last_processed_slot, last_signature) \
         VALUES ($1,$2,7,$3)",
    )
    .bind(&cluster)
    .bind(program_id)
    .bind(&signature)
    .execute(&mut *tx)
    .await?;

    let terminated: bool = sqlx::query_scalar("SELECT pg_terminate_backend($1)")
        .bind(backend_pid)
        .fetch_one(&mut terminator)
        .await?;
    assert!(terminated, "the test backend must be terminated");

    let commit_result = tx.commit().await;
    assert!(
        commit_result.is_err(),
        "a transaction on the terminated lease backend must not commit"
    );

    let contender_after_failure: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1, 0))")
            .bind(&lock_key)
            .fetch_one(&mut contender)
            .await?;
    assert!(
        contender_after_failure,
        "the lease must be available after the owner backend terminates"
    );

    let transaction_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM indexed_transactions WHERE cluster = $1 AND signature = $2",
    )
    .bind(&cluster)
    .bind(&signature)
    .fetch_one(&pool)
    .await?;
    let event_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_events WHERE cluster = $1 AND signature = $2",
    )
    .bind(&cluster)
    .bind(&signature)
    .fetch_one(&pool)
    .await?;
    let cursor_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM indexer_cursors WHERE cluster = $1 AND program_id = $2",
    )
    .bind(&cluster)
    .bind(program_id)
    .fetch_one(&pool)
    .await?;
    assert_eq!(transaction_count, 0);
    assert_eq!(event_count, 0);
    assert_eq!(cursor_count, 0);

    let _ = sqlx::query_scalar::<_, bool>("SELECT pg_advisory_unlock(hashtextextended($1, 0))")
        .bind(&lock_key)
        .fetch_one(&mut contender)
        .await?;
    terminator.close().await?;
    pool.close().await;
    Ok(())
}
