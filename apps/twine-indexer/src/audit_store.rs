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
        let sequence = payload
            .get(&event_type)
            .and_then(|value| value.get("sequence"))
            .and_then(serde_json::Value::as_u64)
            .context("lifecycle event has no sequence")?;
        let digest = sha256_hex(&serde_json::to_vec(event)?);
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO lifecycle_audit_events
             (sequence, schema_version, event_type, payload, event_digest)
             VALUES ($1,$2,$3,$4,$5)
             ON CONFLICT (sequence) DO UPDATE SET payload = EXCLUDED.payload
             WHERE lifecycle_audit_events.event_digest = EXCLUDED.event_digest",
        )
        .bind(i64::try_from(sequence)?)
        .bind(i16::try_from(event.schema_version())?)
        .bind(event_type)
        .bind(payload)
        .bind(&digest)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO lifecycle_audit_anchors (anchor_id, event_count, export_digest)
             SELECT $1, COUNT(*), COALESCE(MAX(event_digest), '')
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
        let rows = sqlx::query_as::<_, (serde_json::Value,)>(
            "SELECT payload FROM export_lifecycle_audit($1)",
        )
        .bind(&self.anchor_id)
        .fetch_all(&self.pool)
        .await?;
        let encoded = serde_json::to_vec(
            &rows
                .into_iter()
                .map(|(payload,)| payload)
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
