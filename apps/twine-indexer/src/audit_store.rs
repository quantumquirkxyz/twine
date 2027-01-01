use anyhow::{Context, Result};
use sqlx::PgPool;
use twine_core::{LifecycleAuditStore, LifecycleEvent};

/// PostgreSQL-backed adapter for the core lifecycle audit contract. The core
/// store remains SQL-free; this adapter owns transactions and restart recovery.
pub struct PostgresLifecycleAuditStore {
    pool: PgPool,
    anchor_id: String,
}

impl PostgresLifecycleAuditStore {
    pub fn new(pool: PgPool, anchor_id: impl Into<String>) -> Self {
        Self {
            pool,
            anchor_id: anchor_id.into(),
        }
    }

    pub async fn append(&self, event: &LifecycleEvent) -> Result<()> {
        let payload = serde_json::to_value(event)?;
        let event_type = payload
            .as_object()
            .and_then(|fields| fields.keys().next())
            .cloned()
            .context("lifecycle event has no variant")?;
        let sequence = find_sequence(&payload).context("lifecycle event has no sequence")?;
        let digest = sha256_hex(&serde_json::to_vec(&payload)?);
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO lifecycle_audit_events
             (anchor_id, sequence, schema_version, event_type, payload, event_digest)
             VALUES ($1,$2,$3,$4,$5,$6)
             ON CONFLICT (anchor_id, sequence) DO NOTHING",
        )
        .bind(&self.anchor_id)
        .bind(i64::try_from(sequence)?)
        .bind(i16::try_from(event.schema_version())?)
        .bind(event_type)
        .bind(payload)
        .bind(&digest)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        let stored_digest: Option<String> = sqlx::query_scalar(
            "SELECT event_digest FROM lifecycle_audit_events WHERE anchor_id = $1 AND sequence = $2",
        )
        .bind(&self.anchor_id)
        .bind(i64::try_from(sequence)?)
        .fetch_one(&mut *tx)
        .await?;
        if stored_digest.as_deref() != Some(&digest) {
            anyhow::bail!("conflicting lifecycle event at sequence {sequence}");
        }
        sqlx::query(
            "INSERT INTO lifecycle_audit_anchors (anchor_id, event_count, export_digest)
             SELECT $1, COUNT(*), COALESCE(string_agg(event_digest, '' ORDER BY sequence), '')
             FROM lifecycle_audit_events
             ON CONFLICT (anchor_id) DO UPDATE
             SET event_count = EXCLUDED.event_count, export_digest = EXCLUDED.export_digest",
        )
        .bind(&self.anchor_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn replay_into(&self, store: &LifecycleAuditStore) -> Result<()> {
        let rows = sqlx::query_as::<_, (i64, serde_json::Value, String)>(
            "SELECT sequence, payload, event_digest FROM lifecycle_audit_events
             WHERE anchor_id = $1 ORDER BY sequence",
        )
        .bind(&self.anchor_id)
        .fetch_all(&self.pool)
        .await?;
        let mut digest_chain = String::new();
        for (_, payload, stored_digest) in &rows {
            let computed = sha256_hex(&serde_json::to_vec(payload)?);
            if &computed != stored_digest {
                anyhow::bail!("persisted lifecycle event digest mismatch");
            }
            digest_chain.push_str(stored_digest);
        }
        let anchor_digest: String = sqlx::query_scalar(
            "SELECT export_digest FROM lifecycle_audit_anchors WHERE anchor_id = $1",
        )
        .bind(&self.anchor_id)
        .fetch_one(&self.pool)
        .await?;
        if anchor_digest != digest_chain {
            anyhow::bail!("persisted lifecycle export anchor mismatch");
        }
        let encoded = serde_json::to_vec(
            &rows
                .into_iter()
                .map(|(_, payload, _)| payload)
                .collect::<Vec<_>>(),
        )?;
        store
            .replay(&encoded)
            .map_err(|error| anyhow::anyhow!(error))?;
        Ok(())
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn find_sequence(value: &serde_json::Value) -> Option<u64> {
    match value {
        serde_json::Value::Object(fields) => fields
            .get("sequence")
            .and_then(serde_json::Value::as_u64)
            .or_else(|| fields.values().find_map(find_sequence)),
        serde_json::Value::Array(values) => values.iter().find_map(find_sequence),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twine_core::LifecycleEvent;

    #[tokio::test]
    async fn postgres_round_trip_replays_after_store_restart() -> Result<()> {
        let url = std::env::var("DATABASE_URL")
            .context("DATABASE_URL must point to a disposable test database")?;
        let pool = PgPool::connect(&url).await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        let anchor = format!(
            "integration-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        );
        let adapter = PostgresLifecycleAuditStore::new(pool.clone(), anchor);
        adapter
            .append(&LifecycleEvent::ExposureUpdated {
                schema_version: 1,
                sequence: 1,
                account: "postgres-account".into(),
                delta: 1,
            })
            .await?;
        let restored = LifecycleAuditStore::new(10).map_err(|error| anyhow::anyhow!(error))?;
        adapter.replay_into(&restored).await?;
        assert!(!restored
            .snapshot()
            .map_err(|error| anyhow::anyhow!(error))?
            .is_empty());
        sqlx::query(
            "DO $$ BEGIN
                IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'twine_audit_unprivileged')
                THEN CREATE ROLE twine_audit_unprivileged;
                END IF;
             END $$",
        )
        .execute(&pool)
        .await?;
        let has_direct_access: bool = sqlx::query_scalar(
            "SELECT has_table_privilege('twine_audit_unprivileged', 'lifecycle_audit_events', 'SELECT')",
        )
        .fetch_one(&pool)
        .await?;
        assert!(!has_direct_access, "direct table access must fail closed");
        let exported: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM export_lifecycle_audit($1)")
            .bind(adapter.anchor_id.clone())
            .fetch_one(&pool)
            .await?;
        assert_eq!(exported, 1);
        sqlx::query(
            "UPDATE lifecycle_audit_events SET payload = '{\"tampered\":true}' WHERE anchor_id = $1",
        )
        .bind(&adapter.anchor_id)
        .execute(&pool)
        .await?;
        assert!(adapter.replay_into(&restored).await.is_err());
        pool.close().await;
        Ok(())
    }
}
