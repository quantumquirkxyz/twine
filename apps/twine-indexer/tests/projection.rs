use serde_json::json;
use sqlx::PgPool;
use std::time::{SystemTime, UNIX_EPOCH};

#[tokio::test]
async fn migration_and_event_identity_are_idempotent() -> Result<(), Box<dyn std::error::Error>> {
    let database_url = std::env::var("DATABASE_URL")?;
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

    let insert_event = |payload: serde_json::Value| async {
        sqlx::query(
            "INSERT INTO inventory_events (cluster, signature, event_ordinal, slot, store_address, event_type, schema_version, payload) \
             VALUES ($1,$2,0,1,'store-test','InventoryMovementRecorded',1,$3) \
             ON CONFLICT (cluster, signature, event_ordinal) DO UPDATE \
             SET payload = inventory_events.payload WHERE inventory_events.payload = EXCLUDED.payload",
        )
        .bind(&cluster)
        .bind(&signature)
        .bind(payload)
        .execute(&pool)
        .await
    };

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

    let _ = insert_event; // Keep the SQL operation shape close to the production idempotency contract.
    pool.close().await;
    Ok(())
}
