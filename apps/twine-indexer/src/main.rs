use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use solana_sdk::pubkey::Pubkey;
use sqlx::{
    postgres::{PgConnection, PgPoolOptions},
    Connection, PgPool, Postgres, Transaction,
};
use std::{
    collections::VecDeque,
    env,
    error::Error as StdError,
    fmt,
    str::FromStr,
    time::{Duration, Instant},
};
use tokio::time::sleep;
use tracing::{error, info, warn};
mod audit_store;

const PAGE_SIZE: usize = 1_000;
const DEFAULT_MAX_SIGNATURES_PER_CYCLE: usize = 1_000;
const MAX_MAX_SIGNATURES_PER_CYCLE: usize = 10_000;
const DEFAULT_MAX_RECONCILIATION_ACCOUNTS: usize = 10_000;
const MAX_MAX_RECONCILIATION_ACCOUNTS: usize = 100_000;
const MAX_EXTERNAL_REFERENCE_BYTES: usize = 64;
const MAX_DECODED_STRING_BYTES: usize = 4_096;

#[derive(Clone, Debug)]
struct Config {
    rpc_url: String,
    database_url: String,
    program_id: String,
    cluster: String,
    start_slot: u64,
    poll_interval: Duration,
    max_signatures_per_cycle: usize,
    max_reconciliation_accounts: usize,
}

#[derive(Debug, Deserialize, Clone)]
struct SignatureInfo {
    signature: String,
    slot: u64,
    err: Option<Value>,
}

#[derive(Debug, Clone)]
struct CursorState {
    last_processed_slot: u64,
    last_signature: Option<String>,
}

fn retain_oldest_signature(
    window: &mut VecDeque<SignatureInfo>,
    info: SignatureInfo,
    limit: usize,
) {
    window.push_front(info);
    if window.len() > limit {
        window.pop_back();
    }
}

#[derive(Debug)]
struct EventRecord {
    event_type: &'static str,
    store_address: String,
    product_address: Option<String>,
    sku: Option<String>,
    schema_version: i16,
    actor_wallet: Option<String>,
    quantity_delta: Option<String>,
    resulting_stock: Option<String>,
    reason_code: Option<String>,
    external_reference: Option<String>,
    payload: Value,
}

#[derive(Debug)]
struct EventDecodeFailure {
    ordinal: i32,
    discriminator: Option<String>,
    payload_hash: String,
    reason: String,
}

impl fmt::Display for EventDecodeFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "event ordinal {}: {}", self.ordinal, self.reason)
    }
}

impl StdError for EventDecodeFailure {}

fn payload_hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Debug)]
struct LeaseLivenessError(sqlx::Error);

impl fmt::Display for LeaseLivenessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "indexer leader lease connection was lost: {}", self.0)
    }
}

impl StdError for LeaseLivenessError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(&self.0)
    }
}

async fn ensure_lease_alive(connection: &mut PgConnection) -> Result<(), LeaseLivenessError> {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(connection)
        .await
        .map(|_| ())
        .map_err(LeaseLivenessError)
}

struct Decoder<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .offset
            .checked_add(count)
            .context("event offset overflow")?;
        let value = self
            .bytes
            .get(self.offset..end)
            .context("truncated event payload")?;
        self.offset = end;
        Ok(value)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn bool(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => bail!("invalid Borsh bool discriminant {other}"),
        }
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into()?))
    }

    fn i128(&mut self) -> Result<i128> {
        Ok(i128::from_le_bytes(self.take(16)?.try_into()?))
    }

    fn pubkey(&mut self) -> Result<String> {
        Ok(bs58::encode(self.take(32)?).into_string())
    }

    fn string(&mut self) -> Result<String> {
        let len = usize::try_from(self.u32()?)?;
        if len > MAX_DECODED_STRING_BYTES {
            bail!("Borsh string length {len} exceeds the decoder limit");
        }
        let bytes = self.take(len)?;
        Ok(std::str::from_utf8(bytes)?.to_owned())
    }

    fn optional_string(&mut self) -> Result<Option<String>> {
        if self.bool()? {
            Ok(Some(self.string()?))
        } else {
            Ok(None)
        }
    }

    fn finish(self) -> Result<()> {
        if self.offset != self.bytes.len() {
            bail!(
                "event payload has {} trailing bytes",
                self.bytes.len() - self.offset
            );
        }
        Ok(())
    }

    fn finish_zero_padding(self) -> Result<()> {
        if self.bytes[self.offset..].iter().any(|byte| *byte != 0) {
            bail!("account data contains non-zero trailing bytes");
        }
        Ok(())
    }
}

fn is_before_start_slot(slot: u64, start_slot: u64) -> bool {
    slot < start_slot
}

fn event_discriminator(name: &str) -> [u8; 8] {
    let digest = Sha256::digest(format!("event:{name}").as_bytes());
    digest[..8]
        .try_into()
        .expect("SHA-256 prefix has eight bytes")
}

fn decode_event(data: &[u8]) -> Result<Option<EventRecord>> {
    if data.len() < 8 {
        bail!("event payload is shorter than the 8-byte discriminator");
    }
    let discriminator: [u8; 8] = data[..8].try_into()?;
    let body = &data[8..];
    let mut decoder = Decoder::new(body);

    if discriminator == event_discriminator("InventoryMovementRecorded") {
        let schema_version = decoder.u8()?;
        if schema_version != 1 {
            bail!("unsupported InventoryMovementRecorded schema version {schema_version}");
        }
        let store = decoder.pubkey()?;
        let sku = decoder.string()?;
        let actor = decoder.pubkey()?;
        let delta = decoder.i128()?;
        let resulting_stock = decoder.u64()?;
        let reason = match decoder.u8()? {
            0 => "legacy_unspecified",
            1 => "purchase",
            2 => "sale",
            3 => "return",
            4 => "damage",
            5 => "transfer_in",
            6 => "transfer_out",
            7 => "correction",
            other => bail!("unknown movement reason discriminant {other}"),
        };
        let external_reference = decoder.optional_string()?;
        decoder.finish()?;
        if external_reference.as_ref().is_some_and(|value| {
            value.trim().is_empty() || value.len() > MAX_EXTERNAL_REFERENCE_BYTES
        }) {
            bail!("decoded external reference violates the on-chain size contract");
        }
        return Ok(Some(EventRecord {
            event_type: "InventoryMovementRecorded",
            store_address: store.clone(),
            product_address: None,
            sku: Some(sku.clone()),
            schema_version: i16::from(schema_version),
            actor_wallet: Some(actor.clone()),
            quantity_delta: Some(delta.to_string()),
            resulting_stock: Some(resulting_stock.to_string()),
            reason_code: Some(reason.to_owned()),
            external_reference: external_reference.clone(),
            payload: json!({
                "schema_version": schema_version,
                "store": store,
                "sku": sku,
                "actor": actor,
                "delta": delta.to_string(),
                "resulting_stock": resulting_stock.to_string(),
                "reason": reason,
                "external_reference": external_reference,
            }),
        }));
    }

    if discriminator == event_discriminator("StockChanged") {
        let store = decoder.pubkey()?;
        let sku = decoder.string()?;
        let delta = decoder.i128()?;
        let new_stock = decoder.u64()?;
        let legacy_buyer = decoder.pubkey()?;
        decoder.finish()?;
        return Ok(Some(EventRecord {
            event_type: "StockChanged",
            store_address: store.clone(),
            product_address: None,
            sku: Some(sku.clone()),
            schema_version: 1,
            actor_wallet: None,
            quantity_delta: Some(delta.to_string()),
            resulting_stock: Some(new_stock.to_string()),
            reason_code: Some("legacy_unspecified".to_owned()),
            external_reference: None,
            payload: json!({
                "store": store,
                "sku": sku,
                "delta": delta.to_string(),
                "new_stock": new_stock.to_string(),
                "legacy_buyer": legacy_buyer,
            }),
        }));
    }

    if discriminator == event_discriminator("ProductRegistered") {
        let store = decoder.pubkey()?;
        let sku = decoder.string()?;
        let price = decoder.u64()?;
        decoder.finish()?;
        return Ok(Some(EventRecord {
            event_type: "ProductRegistered",
            store_address: store.clone(),
            product_address: None,
            sku: Some(sku.clone()),
            schema_version: 1,
            actor_wallet: None,
            quantity_delta: None,
            resulting_stock: None,
            reason_code: None,
            external_reference: None,
            payload: json!({"store": store, "sku": sku, "price_minor": price.to_string()}),
        }));
    }

    if discriminator == event_discriminator("ProductUpdated") {
        let store = decoder.pubkey()?;
        let sku = decoder.string()?;
        let name = decoder.string()?;
        let price = decoder.u64()?;
        decoder.finish()?;
        return Ok(Some(EventRecord {
            event_type: "ProductUpdated",
            store_address: store.clone(),
            product_address: None,
            sku: Some(sku.clone()),
            schema_version: 1,
            actor_wallet: None,
            quantity_delta: None,
            resulting_stock: None,
            reason_code: None,
            external_reference: None,
            payload: json!({"store": store, "sku": sku, "name": name, "price_minor": price.to_string()}),
        }));
    }

    if discriminator == event_discriminator("ProductDeleted") {
        let store = decoder.pubkey()?;
        let sku = decoder.string()?;
        decoder.finish()?;
        return Ok(Some(EventRecord {
            event_type: "ProductDeleted",
            store_address: store.clone(),
            product_address: None,
            sku: Some(sku.clone()),
            schema_version: 1,
            actor_wallet: None,
            quantity_delta: None,
            resulting_stock: None,
            reason_code: None,
            external_reference: None,
            payload: json!({"store": store, "sku": sku}),
        }));
    }

    if discriminator == event_discriminator("ManagerChanged") {
        let store = decoder.pubkey()?;
        let manager = decoder.pubkey()?;
        let added = decoder.bool()?;
        decoder.finish()?;
        return Ok(Some(EventRecord {
            event_type: "ManagerChanged",
            store_address: store.clone(),
            product_address: None,
            sku: None,
            schema_version: 1,
            actor_wallet: None,
            quantity_delta: None,
            resulting_stock: None,
            reason_code: None,
            external_reference: None,
            payload: json!({"store": store, "manager": manager, "added": added}),
        }));
    }

    if discriminator == event_discriminator("StoreInitialized") {
        let store = decoder.pubkey()?;
        let owner = decoder.pubkey()?;
        decoder.finish()?;
        return Ok(Some(EventRecord {
            event_type: "StoreInitialized",
            store_address: store.clone(),
            product_address: None,
            sku: None,
            schema_version: 1,
            actor_wallet: Some(owner.clone()),
            quantity_delta: None,
            resulting_stock: None,
            reason_code: None,
            external_reference: None,
            payload: json!({"store": store, "owner": owner}),
        }));
    }

    bail!(
        "unsupported event discriminator {}",
        format_args!("{discriminator:02x?}")
    )
}

fn decode_program_logs(logs: &[String], program_id: &str) -> Result<Vec<(i32, EventRecord)>> {
    let program_key = Pubkey::from_str(program_id).context("invalid configured program ID")?;
    let mut stack: Vec<String> = Vec::new();
    let mut ordinal = 0_i32;
    let mut events = Vec::new();

    for line in logs {
        if let Some(rest) = line.strip_prefix("Program ") {
            if let Some((program, _)) = rest.split_once(" invoke [") {
                stack.push(program.to_owned());
                continue;
            }
            if rest.ends_with(" success") || rest.contains(" failed: ") {
                stack.pop();
                continue;
            }
        }

        if stack.last().is_some_and(|active| active == program_id) {
            if let Some(encoded) = line.strip_prefix("Program data: ") {
                let current_ordinal = ordinal;
                ordinal = ordinal.checked_add(1).context("event ordinal overflow")?;
                let bytes = match BASE64.decode(encoded) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        return Err(EventDecodeFailure {
                            ordinal: current_ordinal,
                            discriminator: None,
                            payload_hash: payload_hash(encoded.as_bytes()),
                            reason: format!("invalid base64 event data: {error}"),
                        }
                        .into())
                    }
                };
                let decoded = match decode_event(&bytes) {
                    Ok(decoded) => decoded,
                    Err(error) => {
                        return Err(EventDecodeFailure {
                            ordinal: current_ordinal,
                            discriminator: bytes.get(..8).map(|value| {
                                value.iter().map(|byte| format!("{byte:02x}")).collect()
                            }),
                            payload_hash: payload_hash(&bytes),
                            reason: error.to_string(),
                        }
                        .into())
                    }
                };
                if let Some(mut event) = decoded {
                    if let Some(sku) = event.sku.as_deref() {
                        let store = Pubkey::from_str(&event.store_address)
                            .context("event contained an invalid Store address")?;
                        let (product, _) = Pubkey::find_program_address(
                            &[b"product", store.as_ref(), sku.as_bytes()],
                            &program_key,
                        );
                        event.product_address = Some(product.to_string());
                    }
                    event.payload["raw_event_base64"] = json!(encoded);
                    events.push((current_ordinal, event));
                }
            }
        }
    }
    Ok(events)
}

const RPC_MAX_ATTEMPTS: usize = 4;

async fn rpc_call(client: &Client, url: &str, method: &str, params: Value) -> Result<Value> {
    for attempt in 0..RPC_MAX_ATTEMPTS {
        let response = match client
            .post(url)
            .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
            .send()
            .await
        {
            Ok(response) => response,
            Err(error) => {
                let retryable = error.is_timeout() || error.is_connect();
                if !retryable || attempt + 1 == RPC_MAX_ATTEMPTS {
                    return Err(error).with_context(|| format!("RPC request {method} failed"));
                }
                let delay_ms = 200_u64
                    .saturating_mul(1_u64 << attempt)
                    .saturating_add((attempt as u64 * 73) % 101);
                warn!(
                    %method,
                    attempt = attempt + 1,
                    %error,
                    delay_ms,
                    "transient Solana RPC transport error; retrying"
                );
                sleep(Duration::from_millis(delay_ms)).await;
                continue;
            }
        };

        let status = response.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            if attempt + 1 == RPC_MAX_ATTEMPTS {
                bail!(
                    "Solana RPC {method} remained unavailable after {RPC_MAX_ATTEMPTS} attempts (HTTP {status})"
                );
            }
            let delay_ms = 200_u64
                .saturating_mul(1_u64 << attempt)
                .saturating_add((attempt as u64 * 73) % 101);
            warn!(
                %method,
                attempt = attempt + 1,
                %status,
                delay_ms,
                "transient Solana RPC HTTP response; retrying"
            );
            sleep(Duration::from_millis(delay_ms)).await;
            continue;
        }
        if !status.is_success() {
            bail!("Solana RPC {method} returned HTTP {status}");
        }

        let response: Value = response
            .json()
            .await
            .with_context(|| format!("RPC response {method} was not valid JSON"))?;
        if let Some(error) = response.get("error") {
            bail!("Solana RPC {method} returned error: {error}");
        }
        return response
            .get("result")
            .cloned()
            .context("RPC response omitted result");
    }

    bail!("Solana RPC {method} exhausted its retry budget")
}

async fn fetch_signatures(
    client: &Client,
    config: &Config,
    before: Option<&str>,
) -> Result<Vec<SignatureInfo>> {
    let mut options = json!({"commitment":"confirmed","limit":PAGE_SIZE});
    if let Some(signature) = before {
        options["before"] = json!(signature);
    }
    let result = rpc_call(
        client,
        &config.rpc_url,
        "getSignaturesForAddress",
        json!([config.program_id, options]),
    )
    .await?;
    Ok(serde_json::from_value(result)?)
}

async fn fetch_transaction(client: &Client, config: &Config, signature: &str) -> Result<Value> {
    let result = rpc_call(
        client,
        &config.rpc_url,
        "getTransaction",
        json!([signature, {
            "encoding": "json",
            "commitment": "confirmed",
            "maxSupportedTransactionVersion": 0
        }]),
    )
    .await?;
    if result.is_null() {
        bail!("transaction {signature} is not available at confirmed commitment yet");
    }
    Ok(result)
}

async fn load_cursor(connection: &mut PgConnection, config: &Config) -> Result<CursorState> {
    let row = sqlx::query_as::<_, (i64, Option<String>)>(
        "SELECT last_processed_slot, last_signature FROM indexer_cursors WHERE cluster = $1 AND program_id = $2",
    )
    .bind(&config.cluster)
    .bind(&config.program_id)
    .fetch_optional(&mut *connection)
    .await?;
    match row {
        Some((slot, signature)) => Ok(CursorState {
            last_processed_slot: u64::try_from(slot)?,
            last_signature: signature,
        }),
        None => Ok(CursorState {
            last_processed_slot: config.start_slot,
            last_signature: None,
        }),
    }
}

async fn discover_unprocessed(
    client: &Client,
    config: &Config,
    cursor: &CursorState,
) -> Result<Vec<SignatureInfo>> {
    let mut before: Option<String> = None;
    let mut discovered = VecDeque::with_capacity(config.max_signatures_per_cycle);
    let mut reached_cursor = false;

    loop {
        let page = fetch_signatures(client, config, before.as_deref()).await?;
        if page.is_empty() {
            break;
        }

        for info in &page {
            if cursor.last_signature.as_deref() == Some(info.signature.as_str()) {
                reached_cursor = true;
                break;
            }
            if cursor.last_signature.is_none() && is_before_start_slot(info.slot, config.start_slot)
            {
                reached_cursor = true;
                break;
            }
            if cursor.last_signature.is_some() && info.slot < cursor.last_processed_slot {
                bail!(
                    "stored cursor signature {} was not found before slot {}; refusing to skip a possible gap",
                    cursor.last_signature.as_deref().unwrap_or_default(),
                    info.slot
                );
            }
            // Pages arrive newest-first. Prepending and evicting from the
            // back retains the oldest bounded suffix seen so far.
            retain_oldest_signature(
                &mut discovered,
                info.clone(),
                config.max_signatures_per_cycle,
            );
        }

        if reached_cursor || page.len() < PAGE_SIZE {
            break;
        }
        before = page.last().map(|item| item.signature.clone());
    }

    if cursor.last_signature.is_some() && !reached_cursor {
        bail!(
            "stored cursor signature is no longer discoverable; manual cursor recovery is required"
        );
    }

    Ok(discovered.into_iter().collect())
}

async fn persist_cursor(
    tx: &mut Transaction<'_, Postgres>,
    config: &Config,
    slot: u64,
    signature: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO indexer_cursors (cluster, program_id, last_processed_slot, last_signature) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (cluster, program_id) DO UPDATE SET \
         last_processed_slot = EXCLUDED.last_processed_slot, \
         last_signature = EXCLUDED.last_signature, updated_at = NOW()",
    )
    .bind(&config.cluster)
    .bind(&config.program_id)
    .bind(i64::try_from(slot)?)
    .bind(signature)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn persist_transaction(
    connection: &mut PgConnection,
    config: &Config,
    info: &SignatureInfo,
    transaction: &Value,
) -> Result<()> {
    let slot = transaction
        .get("slot")
        .and_then(Value::as_u64)
        .unwrap_or(info.slot);
    let meta = transaction
        .get("meta")
        .context("transaction response omitted meta")?;
    if !meta.get("err").is_none_or(Value::is_null) {
        let mut tx = connection.begin().await?;
        persist_cursor(&mut tx, config, info.slot, &info.signature).await?;
        tx.commit().await?;
        return Ok(());
    }

    let block_time = transaction
        .get("blockTime")
        .and_then(Value::as_i64)
        .and_then(|seconds| DateTime::<Utc>::from_timestamp(seconds, 0));

    let logs: Vec<String> = meta
        .get("logMessages")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let events = match decode_program_logs(&logs, &config.program_id) {
        Ok(events) => events,
        Err(error) => {
            if let Some(failure) = error.downcast_ref::<EventDecodeFailure>() {
                let mut quarantine_tx = connection.begin().await?;
                sqlx::query(
                    "INSERT INTO unsupported_indexer_events \
                     (cluster, program_id, signature, slot, event_ordinal, discriminator, payload_hash, error) \
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8) \
                     ON CONFLICT (cluster, program_id, signature, event_ordinal) DO UPDATE SET \
                     discriminator = EXCLUDED.discriminator, payload_hash = EXCLUDED.payload_hash, \
                     error = EXCLUDED.error, last_seen_at = NOW(), observations = unsupported_indexer_events.observations + 1",
                )
                .bind(&config.cluster)
                .bind(&config.program_id)
                .bind(&info.signature)
                .bind(i64::try_from(slot)?)
                .bind(failure.ordinal)
                .bind(&failure.discriminator)
                .bind(&failure.payload_hash)
                .bind(&failure.reason)
                .execute(&mut *quarantine_tx)
                .await?;
                quarantine_tx.commit().await?;
            }
            return Err(error)
                .with_context(|| format!("failed to decode events in {}", info.signature));
        }
    };

    let mut tx = connection.begin().await?;
    sqlx::query(
        "INSERT INTO indexed_transactions (cluster, signature, slot, block_time, success, program_id) \
         VALUES ($1, $2, $3, $4, TRUE, $5) \
         ON CONFLICT (cluster, signature) DO NOTHING",
    )
    .bind(&config.cluster)
    .bind(&info.signature)
    .bind(i64::try_from(slot)?)
    .bind(block_time)
    .bind(&config.program_id)
    .execute(&mut *tx)
    .await?;

    for (ordinal, event) in &events {
        if event.event_type == "StockChanged" {
            let has_versioned_movement = events.iter().any(|(_, candidate)| {
                candidate.event_type == "InventoryMovementRecorded"
                    && candidate.store_address == event.store_address
                    && candidate.sku == event.sku
                    && candidate.quantity_delta == event.quantity_delta
                    && candidate.resulting_stock == event.resulting_stock
            });
            if has_versioned_movement {
                // The legacy event is emitted alongside the canonical event
                // for compatibility. Do not double-count it in the history API.
                continue;
            }
        }
        persist_event(
            &mut tx,
            &config.cluster,
            &info.signature,
            slot,
            *ordinal,
            clone_event_record(event),
        )
        .await?;
    }

    persist_cursor(&mut tx, config, slot, &info.signature).await?;
    tx.commit().await?;
    Ok(())
}

fn clone_event_record(event: &EventRecord) -> EventRecord {
    EventRecord {
        event_type: event.event_type,
        store_address: event.store_address.clone(),
        product_address: event.product_address.clone(),
        sku: event.sku.clone(),
        schema_version: event.schema_version,
        actor_wallet: event.actor_wallet.clone(),
        quantity_delta: event.quantity_delta.clone(),
        resulting_stock: event.resulting_stock.clone(),
        reason_code: event.reason_code.clone(),
        external_reference: event.external_reference.clone(),
        payload: event.payload.clone(),
    }
}

async fn persist_event(
    tx: &mut Transaction<'_, Postgres>,
    cluster: &str,
    signature: &str,
    slot: u64,
    ordinal: i32,
    event: EventRecord,
) -> Result<()> {
    let result = sqlx::query(
        "INSERT INTO inventory_events \
         (cluster, signature, event_ordinal, slot, store_address, product_address, sku, event_type, \
          schema_version, actor_wallet, quantity_delta, resulting_stock, reason_code, external_reference, payload) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11::numeric,$12::numeric,$13,$14,$15) \
         ON CONFLICT (cluster, signature, event_ordinal) DO UPDATE \
         SET payload = inventory_events.payload \
         WHERE inventory_events.payload = EXCLUDED.payload",
    )
    .bind(cluster)
    .bind(signature)
    .bind(ordinal)
    .bind(i64::try_from(slot)?)
    .bind(event.store_address)
    .bind(event.product_address)
    .bind(event.sku)
    .bind(event.event_type)
    .bind(event.schema_version)
    .bind(event.actor_wallet)
    .bind(event.quantity_delta)
    .bind(event.resulting_stock)
    .bind(event.reason_code)
    .bind(event.external_reference)
    .bind(event.payload)
    .execute(&mut **tx)
    .await?;

    if result.rows_affected() == 0 {
        bail!("event identity collision with a different payload at ordinal {ordinal}");
    }
    Ok(())
}

#[derive(Debug)]
struct ProductSnapshot {
    address: String,
    store_address: String,
    sku: String,
    name: String,
    price_minor: u64,
    stock: u64,
}

fn decode_product_account(
    address: &str,
    encoded_data: &str,
    program_id: &Pubkey,
) -> Result<ProductSnapshot> {
    let bytes = BASE64.decode(encoded_data)?;
    let discriminator = Sha256::digest(b"account:Product");
    if bytes.len() < 8 || bytes[..8] != discriminator[..8] {
        bail!("invalid Product account discriminator at {address}");
    }
    let mut decoder = Decoder::new(&bytes[8..]);
    let store_address = decoder.pubkey()?;
    let sku = decoder.string()?;
    let name = decoder.string()?;
    let price_minor = decoder.u64()?;
    let stock = decoder.u64()?;
    let bump = decoder.u8()?;
    decoder.finish_zero_padding()?;
    if sku.is_empty()
        || sku.trim() != sku
        || sku.as_bytes().len() > 32
        || sku.chars().any(char::is_control)
        || sku
            .chars()
            .any(|ch| ch.to_uppercase().to_string() != ch.to_string())
        || name.trim().is_empty()
        || name.as_bytes().len() > 64
        || price_minor == 0
    {
        bail!("Product account {address} violates stored domain constraints");
    }
    let store = Pubkey::from_str(&store_address)?;
    let (expected, expected_bump) =
        Pubkey::find_program_address(&[b"product", store.as_ref(), sku.as_bytes()], program_id);
    if expected.to_string() != address || bump != expected_bump {
        bail!("Product account address or bump does not match Store/SKU PDA: {address}");
    }
    Ok(ProductSnapshot {
        address: address.to_owned(),
        store_address,
        sku,
        name,
        price_minor,
        stock,
    })
}

async fn reconcile_products(
    client: &Client,
    config: &Config,
    connection: &mut PgConnection,
) -> Result<(u64, usize, i64)> {
    ensure_lease_alive(connection).await?;
    let program_id = Pubkey::from_str(&config.program_id)?;
    let discriminator = Sha256::digest(b"account:Product");
    let result = rpc_call(
        client,
        &config.rpc_url,
        "getProgramAccounts",
        json!([config.program_id, {
            "encoding": "base64",
            "commitment": "confirmed",
            "withContext": true,
            "filters": [{
                "memcmp": {
                    "offset": 0,
                    "bytes": bs58::encode(&discriminator[..8]).into_string()
                }
            }]
        }]),
    )
    .await?;
    let (slot, accounts) = complete_program_accounts_snapshot(&result)?;
    if accounts.len() > config.max_reconciliation_accounts {
        bail!(
            "getProgramAccounts returned {} accounts, exceeding TWINE_INDEXER_MAX_RECONCILIATION_ACCOUNTS={}",
            accounts.len(),
            config.max_reconciliation_accounts
        );
    }
    let mut products = Vec::with_capacity(accounts.len());
    for account in accounts {
        let address = account
            .get("pubkey")
            .and_then(Value::as_str)
            .context("program account omitted pubkey")?;
        let encoded_data = account
            .get("account")
            .and_then(|value| value.get("data"))
            .and_then(Value::as_array)
            .and_then(|value| value.first())
            .and_then(Value::as_str)
            .context("program account omitted base64 data")?;
        products.push(decode_product_account(address, encoded_data, &program_id)?);
    }

    let mut tx = connection.begin().await?;
    for product in &products {
        sqlx::query(
            "INSERT INTO product_projection (cluster, product_address, store_address, sku, name, price_minor, stock, observed_slot) \
             VALUES ($1,$2,$3,$4,$5,$6::numeric,$7::numeric,$8) \
             ON CONFLICT (cluster, product_address) DO UPDATE SET \
             store_address=EXCLUDED.store_address, sku=EXCLUDED.sku, name=EXCLUDED.name, \
             price_minor=EXCLUDED.price_minor, stock=EXCLUDED.stock, observed_slot=EXCLUDED.observed_slot, updated_at=NOW() \
             WHERE EXCLUDED.observed_slot >= product_projection.observed_slot",
        )
        .bind(&config.cluster)
        .bind(&product.address)
        .bind(&product.store_address)
        .bind(&product.sku)
        .bind(&product.name)
        .bind(product.price_minor.to_string())
        .bind(product.stock.to_string())
        .bind(i64::try_from(slot)?)
        .execute(&mut *tx)
        .await?;
    }

    // `getProgramAccounts` does not provide a completeness proof for this
    // snapshot. Never delete projection rows merely because they were absent
    // from one response: a truncated, provider-limited, or otherwise partial
    // snapshot must not erase valid historical state. Pruning requires a
    // separately verified complete snapshot/reconciliation protocol.

    let mismatches: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM ( \
           SELECT DISTINCT ON (store_address, sku) store_address, sku, resulting_stock \
           FROM inventory_events WHERE cluster = $1 AND sku IS NOT NULL AND resulting_stock IS NOT NULL \
           ORDER BY store_address, sku, slot DESC, event_ordinal DESC, id DESC \
         ) latest \
         JOIN product_projection p ON p.cluster = $1 AND p.store_address = latest.store_address AND p.sku = latest.sku \
         WHERE p.stock <> latest.resulting_stock",
    )
    .bind(&config.cluster)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO indexer_health (cluster, program_id, observed_slot, last_reconciled_slot, event_projection_mismatches, last_reconciled_at, reconciliation_error) \
         VALUES ($1,$2,$3,$3,$4,NOW(),NULL) \
         ON CONFLICT (cluster, program_id) DO UPDATE SET observed_slot=EXCLUDED.observed_slot, \
         last_reconciled_slot=EXCLUDED.last_reconciled_slot, \
         event_projection_mismatches=EXCLUDED.event_projection_mismatches, \
         last_reconciled_at=NOW(), reconciliation_error=NULL, updated_at=NOW()",
    )
    .bind(&config.cluster)
    .bind(&config.program_id)
    .bind(i64::try_from(slot)?)
    .bind(mismatches)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    ensure_lease_alive(connection).await?;
    Ok((slot, products.len(), mismatches))
}

/// Return the account list only when the RPC response has the complete,
/// non-paginated shape expected by reconciliation.  Reconciliation is allowed
/// to delete projections only from such a snapshot.  Providers that expose a
/// partial-response or pagination marker are rejected fail-closed; the caller
/// records the error in indexer health and leaves existing projections intact.
fn complete_program_accounts_snapshot(result: &Value) -> Result<(u64, &Vec<Value>)> {
    let slot = result
        .get("context")
        .and_then(|value| value.get("slot"))
        .and_then(Value::as_u64)
        .context("getProgramAccounts omitted context slot")?;
    let accounts = result
        .get("value")
        .and_then(Value::as_array)
        .context("getProgramAccounts omitted account list")?;

    for marker in [
        "truncated",
        "incomplete",
        "hasMore",
        "has_more",
        "nextCursor",
        "next_cursor",
    ] {
        if result.get(marker).is_some_and(|value| match value {
            Value::Bool(flag) => *flag,
            Value::String(cursor) => !cursor.is_empty(),
            Value::Null => false,
            _ => true,
        }) {
            bail!("getProgramAccounts did not provide a complete snapshot: {marker}");
        }
    }

    Ok((slot, accounts))
}

async fn process_signature(
    client: &Client,
    config: &Config,
    connection: &mut PgConnection,
    info: &SignatureInfo,
) -> Result<()> {
    ensure_lease_alive(connection).await?;
    if info.err.is_some() {
        let mut tx = connection.begin().await?;
        sqlx::query(
            "INSERT INTO indexed_transactions (cluster, signature, slot, block_time, success, program_id) \
             VALUES ($1, $2, $3, NULL, FALSE, $4) \
             ON CONFLICT (cluster, signature) DO NOTHING",
        )
        .bind(&config.cluster)
        .bind(&info.signature)
        .bind(i64::try_from(info.slot)?)
        .bind(&config.program_id)
        .execute(&mut *tx)
        .await?;
        persist_cursor(&mut tx, config, info.slot, &info.signature).await?;
        tx.commit().await?;
        return Ok(());
    }
    let transaction = fetch_transaction(client, config, &info.signature).await?;
    persist_transaction(connection, config, info, &transaction).await
}

async fn run_once(
    client: &Client,
    config: &Config,
    connection: &mut PgConnection,
) -> Result<usize> {
    ensure_lease_alive(connection).await?;
    let cursor = load_cursor(connection, config).await?;
    let signatures = discover_unprocessed(client, config, &cursor).await?;
    let mut processed = 0;
    for info in &signatures {
        process_signature(client, config, connection, info)
            .await
            .with_context(|| format!("failed processing signature {}", info.signature))?;
        processed += 1;
    }
    ensure_lease_alive(connection).await?;
    Ok(processed)
}

async fn record_indexer_poll_success(connection: &mut PgConnection, config: &Config) -> Result<()> {
    sqlx::query(
        "UPDATE indexer_health SET last_indexed_at = NOW(), indexing_error = NULL, \
         last_error = CASE WHEN reconciliation_error IS NULL THEN NULL ELSE last_error END, \
         updated_at = NOW() WHERE cluster = $1 AND program_id = $2",
    )
    .bind(&config.cluster)
    .bind(&config.program_id)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

async fn record_indexer_error(
    connection: &mut PgConnection,
    config: &Config,
    stage: &str,
    message: &str,
) -> Result<()> {
    let message: String = message.chars().take(512).collect();
    let query = match stage {
        "indexing" => {
            "INSERT INTO indexer_health (cluster, program_id, last_error, indexing_error) \
             VALUES ($1, $2, $3, $3) ON CONFLICT (cluster, program_id) DO UPDATE SET \
             last_error = EXCLUDED.last_error, indexing_error = EXCLUDED.indexing_error, updated_at = NOW()"
        }
        "reconciliation" => {
            "INSERT INTO indexer_health (cluster, program_id, last_error, reconciliation_error) \
             VALUES ($1, $2, $3, $3) ON CONFLICT (cluster, program_id) DO UPDATE SET \
             last_error = EXCLUDED.last_error, reconciliation_error = EXCLUDED.reconciliation_error, updated_at = NOW()"
        }
        _ => bail!("unknown indexer health stage: {stage}"),
    };
    sqlx::query(query)
        .bind(&config.cluster)
        .bind(&config.program_id)
        .bind(message)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

fn config_from_env() -> Result<Config> {
    let rpc_url = env::var("TWINE_RPC_URL").unwrap_or_else(|_| "http://127.0.0.1:8899".to_owned());
    let database_url = env::var("DATABASE_URL").context("DATABASE_URL is required")?;
    let program_id = env::var("TWINE_PROGRAM_ID")
        .unwrap_or_else(|_| "Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b".to_owned());
    let cluster = env::var("TWINE_CLUSTER").unwrap_or_else(|_| "localnet".to_owned());
    let start_slot = env::var("TWINE_INDEXER_START_SLOT")
        .unwrap_or_else(|_| "0".to_owned())
        .parse()?;
    let poll_interval_ms = env::var("TWINE_INDEXER_POLL_INTERVAL_MS")
        .unwrap_or_else(|_| "2000".to_owned())
        .parse::<u64>()?;
    if poll_interval_ms < 250 {
        bail!("TWINE_INDEXER_POLL_INTERVAL_MS must be at least 250");
    }
    let max_signatures_per_cycle = parse_max_signatures_per_cycle(
        env::var("TWINE_INDEXER_MAX_SIGNATURES_PER_CYCLE")
            .ok()
            .as_deref(),
    )?;
    let max_reconciliation_accounts = parse_bounded_positive_env(
        "TWINE_INDEXER_MAX_RECONCILIATION_ACCOUNTS",
        env::var("TWINE_INDEXER_MAX_RECONCILIATION_ACCOUNTS")
            .ok()
            .as_deref(),
        DEFAULT_MAX_RECONCILIATION_ACCOUNTS,
        MAX_MAX_RECONCILIATION_ACCOUNTS,
    )?;
    Ok(Config {
        rpc_url,
        database_url,
        program_id,
        cluster,
        start_slot,
        poll_interval: Duration::from_millis(poll_interval_ms),
        max_signatures_per_cycle,
        max_reconciliation_accounts,
    })
}

fn parse_bounded_positive_env(
    name: &str,
    value: Option<&str>,
    default: usize,
    maximum: usize,
) -> Result<usize> {
    let value = match value {
        Some(value) => value
            .parse::<usize>()
            .with_context(|| format!("{name} must be a positive integer"))?,
        None => default,
    };
    if value == 0 || value > maximum {
        bail!("{name} must be between 1 and {maximum}");
    }
    Ok(value)
}

fn parse_max_signatures_per_cycle(value: Option<&str>) -> Result<usize> {
    let value = match value {
        Some(value) => value
            .parse::<usize>()
            .context("TWINE_INDEXER_MAX_SIGNATURES_PER_CYCLE must be a positive integer")?,
        None => DEFAULT_MAX_SIGNATURES_PER_CYCLE,
    };
    if value == 0 || value > MAX_MAX_SIGNATURES_PER_CYCLE {
        bail!("TWINE_INDEXER_MAX_SIGNATURES_PER_CYCLE must be between 1 and {MAX_MAX_SIGNATURES_PER_CYCLE}");
    }
    Ok(value)
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            env::var("RUST_LOG").unwrap_or_else(|_| "twine_indexer=info,warn".to_owned()),
        )
        .init();

    let config = config_from_env()?;
    let client = Client::builder().timeout(Duration::from_secs(30)).build()?;
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&config.database_url)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    // Hold a dedicated PostgreSQL session for the worker lifetime. This
    // session-level advisory lock prevents replicas racing the same cursor.
    let mut leader_connection = PgConnection::connect(&config.database_url).await?;
    let lock_key = format!("twine-indexer:{}:{}", config.cluster, config.program_id);
    let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1, 0))")
        .bind(&lock_key)
        .fetch_one(&mut leader_connection)
        .await?;
    if !acquired {
        bail!("another indexer instance already holds the lease for {lock_key}");
    }

    info!(
        program_id = %config.program_id,
        cluster = %config.cluster,
        start_slot = config.start_slot,
        max_signatures_per_cycle = config.max_signatures_per_cycle,
        "Twine indexer started"
    );

    let mut last_reconciliation = Instant::now() - Duration::from_secs(60);
    loop {
        // A disconnected PostgreSQL session releases its advisory lock. Stop
        // instead of continuing if the lease connection cannot be verified.
        ensure_lease_alive(&mut leader_connection).await?;

        match run_once(&client, &config, &mut leader_connection).await {
            Ok(count) => {
                if let Err(heartbeat_error) =
                    record_indexer_poll_success(&mut leader_connection, &config).await
                {
                    error!(%heartbeat_error, "failed to persist successful indexer poll heartbeat");
                }
                if count > 0 {
                    info!(count, "indexed confirmed transactions");
                }
            }
            Err(error) => {
                if error.downcast_ref::<LeaseLivenessError>().is_some() {
                    return Err(error);
                }
                error!(%error, "indexing cycle failed; cursor remains at last committed transaction");
                if let Err(storage_error) = record_indexer_error(
                    &mut leader_connection,
                    &config,
                    "indexing",
                    &error.to_string(),
                )
                .await
                {
                    error!(%storage_error, "failed to persist indexer health error");
                }
            }
        }
        if last_reconciliation.elapsed() >= Duration::from_secs(60) {
            ensure_lease_alive(&mut leader_connection).await?;
            match reconcile_products(&client, &config, &mut leader_connection).await {
                Ok((slot, products, mismatches)) => info!(
                    slot,
                    products, mismatches, "reconciled Product PDAs against PostgreSQL projection"
                ),
                Err(error) => {
                    if error.downcast_ref::<LeaseLivenessError>().is_some() {
                        return Err(error);
                    }
                    error!(%error, "Product PDA reconciliation failed");
                    if let Err(storage_error) = record_indexer_error(
                        &mut leader_connection,
                        &config,
                        "reconciliation",
                        &error.to_string(),
                    )
                    .await
                    {
                        error!(%storage_error, "failed to persist indexer health error");
                    }
                }
            }
            last_reconciliation = Instant::now();
        }
        tokio::select! {
            _ = sleep(config.poll_interval) => {}
            signal = tokio::signal::ctrl_c() => {
                signal.context("failed to listen for shutdown signal")?;
                warn!("shutdown requested");
                break;
            }
        }
    }
    pool.close().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn borsh_string(value: &str, output: &mut Vec<u8>) {
        output.extend_from_slice(&(value.len() as u32).to_le_bytes());
        output.extend_from_slice(value.as_bytes());
    }

    fn event_bytes(name: &str, body: &[u8]) -> Vec<u8> {
        let mut result = event_discriminator(name).to_vec();
        result.extend_from_slice(body);
        result
    }

    #[test]
    fn borsh_decoder_rejects_oversized_strings_before_allocation() {
        let encoded_length = (MAX_DECODED_STRING_BYTES as u32 + 1).to_le_bytes().to_vec();
        let mut decoder = Decoder::new(&encoded_length);
        assert!(decoder.string().is_err());
    }

    #[test]
    fn initial_backfill_includes_the_configured_start_slot() {
        assert!(is_before_start_slot(99, 100));
        assert!(!is_before_start_slot(100, 100));
        assert!(!is_before_start_slot(101, 100));
    }

    #[test]
    fn signature_cycle_limit_has_safe_bounds() {
        assert_eq!(
            parse_max_signatures_per_cycle(None).unwrap(),
            DEFAULT_MAX_SIGNATURES_PER_CYCLE
        );
        assert_eq!(parse_max_signatures_per_cycle(Some("37")).unwrap(), 37);
        assert!(parse_max_signatures_per_cycle(Some("0")).is_err());
        assert!(parse_max_signatures_per_cycle(Some("10001")).is_err());
    }

    #[test]
    fn bounded_discovery_retains_oldest_prefix_in_processing_order() {
        let mut window = VecDeque::new();
        for slot in (1..=100).rev() {
            retain_oldest_signature(
                &mut window,
                SignatureInfo {
                    signature: format!("sig-{slot}"),
                    slot,
                    err: None,
                },
                10,
            );
        }

        let slots: Vec<_> = window.into_iter().map(|info| info.slot).collect();
        assert_eq!(slots, (1..=10).collect::<Vec<_>>());
    }

    #[test]
    fn decodes_versioned_movement_event_and_reason() {
        let store = [7_u8; 32];
        let actor = [8_u8; 32];
        let mut body = vec![1_u8];
        body.extend_from_slice(&store);
        borsh_string("SKU-1", &mut body);
        body.extend_from_slice(&actor);
        body.extend_from_slice(&(-4_i128).to_le_bytes());
        body.extend_from_slice(&9_u64.to_le_bytes());
        body.push(2); // Sale
        body.push(1); // Some(reference)
        borsh_string("ORDER-42", &mut body);

        let event = decode_event(&event_bytes("InventoryMovementRecorded", &body))
            .unwrap()
            .unwrap();
        assert_eq!(event.event_type, "InventoryMovementRecorded");
        assert_eq!(event.quantity_delta.as_deref(), Some("-4"));
        assert_eq!(event.resulting_stock.as_deref(), Some("9"));
        assert_eq!(event.reason_code.as_deref(), Some("sale"));
        assert_eq!(event.external_reference.as_deref(), Some("ORDER-42"));
    }

    #[test]
    fn rejects_unknown_movement_schema_and_trailing_bytes() {
        let mut body = vec![2_u8];
        body.extend_from_slice(&[0_u8; 32]);
        borsh_string("SKU-1", &mut body);
        body.extend_from_slice(&[0_u8; 32]);
        body.extend_from_slice(&1_i128.to_le_bytes());
        body.extend_from_slice(&1_u64.to_le_bytes());
        body.push(1);
        body.push(0);
        assert!(decode_event(&event_bytes("InventoryMovementRecorded", &body)).is_err());

        let mut valid = vec![1_u8];
        valid.extend_from_slice(&[0_u8; 32]);
        borsh_string("SKU-1", &mut valid);
        valid.extend_from_slice(&[0_u8; 32]);
        valid.extend_from_slice(&1_i128.to_le_bytes());
        valid.extend_from_slice(&1_u64.to_le_bytes());
        valid.push(1);
        valid.push(0);
        valid.push(99);
        assert!(decode_event(&event_bytes("InventoryMovementRecorded", &valid)).is_err());
    }

    #[test]
    fn product_account_decoder_validates_layout_and_pda() {
        let program_id = Pubkey::new_unique();
        let store = Pubkey::new_unique();
        let sku = "SKU-9";
        let (product, bump) = Pubkey::find_program_address(
            &[b"product", store.as_ref(), sku.as_bytes()],
            &program_id,
        );
        let mut body = store.to_bytes().to_vec();
        borsh_string(sku, &mut body);
        borsh_string("Widget Nine", &mut body);
        body.extend_from_slice(&250_u64.to_le_bytes());
        body.extend_from_slice(&7_u64.to_le_bytes());
        body.push(bump);
        body.resize(153, 0);
        let mut account = Sha256::digest(b"account:Product")[..8].to_vec();
        account.extend_from_slice(&body);
        let encoded = BASE64.encode(account);

        let decoded = decode_product_account(&product.to_string(), &encoded, &program_id).unwrap();
        assert_eq!(decoded.store_address, store.to_string());
        assert_eq!(decoded.sku, sku);
        assert_eq!(decoded.name, "Widget Nine");
        assert_eq!(decoded.price_minor, 250);
        assert_eq!(decoded.stock, 7);
        assert!(
            decode_product_account(&Pubkey::new_unique().to_string(), &encoded, &program_id)
                .is_err()
        );

        let mut invalid_bump_body = body.clone();
        invalid_bump_body[72] = bump.wrapping_add(1);
        let mut invalid_bump_account = Sha256::digest(b"account:Product")[..8].to_vec();
        invalid_bump_account.extend_from_slice(&invalid_bump_body);
        assert!(decode_product_account(
            &product.to_string(),
            &BASE64.encode(invalid_bump_account),
            &program_id
        )
        .is_err());
    }

    #[test]
    fn unknown_top_level_events_fail_but_cpi_data_is_ignored() {
        let target = "Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b";
        let nested = "11111111111111111111111111111111";
        let mut body = vec![1_u8];
        body.extend_from_slice(&[7_u8; 32]);
        borsh_string("SKU-1", &mut body);
        body.extend_from_slice(&[8_u8; 32]);
        body.extend_from_slice(&3_i128.to_le_bytes());
        body.extend_from_slice(&3_u64.to_le_bytes());
        body.push(1);
        body.push(0);
        let movement = BASE64.encode(event_bytes("InventoryMovementRecorded", &body));
        let logs = vec![
            format!("Program {target} invoke [1]"),
            format!("Program {nested} invoke [2]"),
            format!("Program data: {movement}"),
            format!("Program {nested} success"),
            format!("Program data: {movement}"),
            format!("Program {target} success"),
        ];
        let events = decode_program_logs(&logs, target).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, 0);
        assert_eq!(events[0].1.event_type, "InventoryMovementRecorded");

        let unknown = BASE64.encode([0xff_u8; 8]);
        let logs = vec![
            format!("Program {target} invoke [1]"),
            format!("Program data: {unknown}"),
            format!("Program {target} success"),
        ];
        let error = decode_program_logs(&logs, target).unwrap_err().to_string();
        assert!(error.contains("unsupported event discriminator"));
    }

    #[test]
    fn event_parser_ignores_nested_program_data() {
        let logs = vec![
            "Program Other111111111111111111111111111111111 invoke [1]".to_owned(),
            "Program data: ignored".to_owned(),
            "Program Other111111111111111111111111111111111 success".to_owned(),
        ];
        assert!(
            decode_program_logs(&logs, "Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b")
                .unwrap()
                .is_empty()
        );
    }
}
