use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, Method, Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use solana_sdk::{pubkey::Pubkey, signature::Signature};
use sqlx::{postgres::PgPoolOptions, PgPool, Row};
#[cfg(test)]
use std::collections::HashMap;
#[cfg(test)]
use std::sync::Mutex;
use std::{
    env,
    net::SocketAddr,
    str::FromStr,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::net::TcpListener;
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use twine_chain::{ChainClient, ChainError, OnChainProduct};
use twine_core::{Inventory, InventoryReport, Product, Sku};

const JWT_TTL_SECONDS: u64 = 15 * 60;
const CHALLENGE_TTL_SECONDS: u64 = 5 * 60;
const MAX_MANAGERS: usize = 16;
const MAX_ACTIVE_CHALLENGES: i64 = 10_000;
const RATE_LIMIT_WINDOW_SECONDS: i64 = 60;

#[derive(Clone)]
struct AppState {
    chain: ChainClient,
    jwt_secret: Arc<String>,
    database: Option<PgPool>,
    cluster: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Challenge {
    message: String,
    expires_at: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: String,
    iat: u64,
    exp: u64,
}

#[derive(Debug, Serialize)]
struct ApiMessage {
    message: String,
}

#[derive(Debug, Serialize)]
struct ApiErrorBody {
    error: String,
}

#[derive(Debug)]
enum ApiError {
    BadRequest(String),
    Unauthorized(String),
    Forbidden,
    TooManyRequests,
    Upstream(String),
    Internal(String),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, message),
            Self::Unauthorized(message) => (StatusCode::UNAUTHORIZED, message),
            Self::Forbidden => (StatusCode::FORBIDDEN, "wallet has no store role".to_owned()),
            Self::TooManyRequests => (
                StatusCode::TOO_MANY_REQUESTS,
                "rate limit exceeded".to_owned(),
            ),
            Self::Upstream(message) => (StatusCode::BAD_GATEWAY, message),
            Self::Internal(message) => (StatusCode::INTERNAL_SERVER_ERROR, message),
        };
        (status, Json(ApiErrorBody { error: message })).into_response()
    }
}

impl From<ChainError> for ApiError {
    fn from(error: ChainError) -> Self {
        Self::Upstream(error.to_string())
    }
}

#[derive(Debug, Deserialize)]
struct ChallengeRequest {
    wallet: String,
}

#[derive(Debug, Serialize)]
struct ChallengeResponse {
    wallet: String,
    message: String,
    expires_at: u64,
}

#[derive(Debug, Deserialize)]
struct VerifyRequest {
    wallet: String,
    signature: String,
}

#[derive(Debug, Serialize)]
struct TokenResponse {
    access_token: String,
    token_type: &'static str,
    expires_in: u64,
}

#[derive(Debug, Serialize)]
struct AuthorizationResponse {
    store: String,
    wallet: String,
    role: &'static str,
}

#[derive(Debug, Serialize)]
struct ProductView {
    address: String,
    sku: String,
    name: String,
    // Decimal strings preserve the full u64 range in JavaScript clients.
    price_minor: String,
    stock: String,
}

#[derive(Debug, Serialize)]
struct ProductReportView {
    sku: String,
    name: String,
    unit_price_minor: String,
    quantity: String,
    line_value_minor: String,
}

#[derive(Debug, Deserialize)]
struct ReportQuery {
    format: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct ListQuery {
    limit: Option<usize>,
    offset: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct MovementQuery {
    sku: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
}

#[derive(Debug, Serialize)]
struct IndexerStatusView {
    observed_slot: u64,
    last_reconciled_slot: u64,
    last_indexed_slot: u64,
    indexing_lag_slots: u64,
    event_projection_mismatches: u64,
    healthy: bool,
}

#[derive(Debug, Serialize)]
struct MovementView {
    signature: String,
    event_ordinal: i32,
    slot: u64,
    event_type: String,
    schema_version: i16,
    sku: Option<String>,
    actor_wallet: Option<String>,
    quantity_delta: Option<String>,
    resulting_stock: Option<String>,
    reason_code: Option<String>,
    external_reference: Option<String>,
    payload: serde_json::Value,
}

#[derive(Debug, Serialize)]
struct Page<T> {
    total: usize,
    limit: usize,
    offset: usize,
    items: Vec<T>,
}

#[derive(Debug, Serialize)]
struct InventoryReportPage {
    product_count: usize,
    total_units: String,
    total_valuation_minor: String,
    limit: usize,
    offset: usize,
    products: Vec<ProductReportView>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            env::var("RUST_LOG").unwrap_or_else(|_| "twine_api=info,tower_http=info".to_owned()),
        )
        .init();

    let rpc_url = env::var("TWINE_RPC_URL").unwrap_or_else(|_| "http://127.0.0.1:8899".to_owned());
    let program_id = env::var("TWINE_PROGRAM_ID")
        .unwrap_or_else(|_| "Fg6PaFpoGXkYsidMpWxTWqkZ7FEfcYkgMQHGpZ6rZ6b".to_owned());
    let program_id = Pubkey::from_str(&program_id)?;
    let jwt_secret = env::var("JWT_SECRET")
        .map_err(|_| "JWT_SECRET must be configured with a strong random secret")?;
    if jwt_secret.as_bytes().len() < 32 {
        return Err("JWT_SECRET must contain at least 32 bytes".into());
    }
    let database_url = env::var("DATABASE_URL")
        .map_err(|_| "DATABASE_URL must be configured for inventory history")?;
    let database = PgPoolOptions::new()
        .max_connections(10)
        .connect(&database_url)
        .await?;
    sqlx::migrate!("../twine-indexer/migrations")
        .run(&database)
        .await?;
    let cluster = env::var("TWINE_CLUSTER").unwrap_or_else(|_| "localnet".to_owned());
    let web_origin: axum::http::HeaderValue = env::var("TWINE_WEB_ORIGIN")
        .unwrap_or_else(|_| "http://localhost:5173".to_owned())
        .parse()?;

    let state = AppState {
        chain: ChainClient::new(rpc_url, program_id),
        jwt_secret: Arc::new(jwt_secret),
        database: Some(database),
        cluster,
    };

    let app = Router::new()
        .route("/health", get(health))
        .route("/ready", get(readiness))
        .route("/v1/auth/challenge", post(create_challenge))
        .route("/v1/auth/verify", post(verify_challenge))
        .route(
            "/v1/stores/:store/authorization",
            get(check_store_authorization),
        )
        .route("/v1/stores/:store/products", get(list_products))
        .route("/v1/stores/:store/movements", get(list_movements))
        .route("/v1/stores/:store/indexing-status", get(get_indexer_status))
        .route("/v1/stores/:store/report", get(get_inventory_report))
        .layer(TraceLayer::new_for_http())
        .layer(
            CorsLayer::new()
                .allow_origin(web_origin)
                .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
                .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            rate_limit_middleware,
        ))
        .with_state(state);

    let address: SocketAddr = env::var("TWINE_API_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:3000".to_owned())
        .parse()?;
    let listener = TcpListener::bind(address).await?;
    tracing::info!(%address, "Twine API listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

async fn health() -> Json<ApiMessage> {
    Json(ApiMessage {
        message: "twine-api is alive".to_owned(),
    })
}

async fn readiness(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let database = state
        .database
        .as_ref()
        .ok_or_else(|| ApiError::Internal("readiness database is not configured".to_owned()))?;
    let _: i32 = sqlx::query_scalar("SELECT 1")
        .fetch_one(database)
        .await
        .map_err(|_| ApiError::Upstream("database is not ready".to_owned()))?;
    Ok(Json(
        serde_json::json!({ "status": "ready", "cluster": state.cluster }),
    ))
}

async fn create_challenge(
    State(state): State<AppState>,
    Json(payload): Json<ChallengeRequest>,
) -> Result<Json<ChallengeResponse>, ApiError> {
    let wallet = parse_wallet(&payload.wallet)?;
    let now = unix_time();
    let database = state.database.as_ref().ok_or_else(|| {
        ApiError::Internal("authentication database is not configured".to_owned())
    })?;
    let challenge = issue_or_reuse_challenge_db(database, wallet, now).await?;
    Ok(Json(ChallengeResponse {
        wallet: wallet.to_string(),
        message: challenge.message,
        expires_at: challenge.expires_at,
    }))
}

/// Reuses an unexpired challenge for a wallet instead of replacing a challenge
/// that may already be in the process of being signed by its owner.
#[cfg(test)]
fn issue_or_reuse_challenge(
    challenges: &Mutex<HashMap<Pubkey, Challenge>>,
    wallet: Pubkey,
    now: u64,
) -> Result<Challenge, ApiError> {
    let mut active = challenges
        .lock()
        .map_err(|_| ApiError::Internal("challenge store lock poisoned".to_owned()))?;
    active.retain(|_, challenge| challenge.expires_at > now);
    if let Some(challenge) = active.get(&wallet) {
        return Ok(challenge.clone());
    }
    if active.len() as i64 >= MAX_ACTIVE_CHALLENGES {
        return Err(ApiError::TooManyRequests);
    }

    let nonce: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect();
    let message = format!("Sign in to Twine\nWallet: {wallet}\nNonce: {nonce}\nIssued At: {now}");
    let challenge = Challenge {
        message,
        expires_at: now + CHALLENGE_TTL_SECONDS,
    };
    active.insert(wallet, challenge.clone());
    Ok(challenge)
}

async fn issue_or_reuse_challenge_db(
    database: &PgPool,
    wallet: Pubkey,
    now: u64,
) -> Result<Challenge, ApiError> {
    let nonce: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect();
    let candidate = Challenge {
        message: format!("Sign in to Twine\nWallet: {wallet}\nNonce: {nonce}\nIssued At: {now}"),
        expires_at: now + CHALLENGE_TTL_SECONDS,
    };
    let now_i64 = i64::try_from(now)
        .map_err(|_| ApiError::Internal("system clock is outside supported range".to_owned()))?;
    let mut tx = database
        .begin()
        .await
        .map_err(|_| ApiError::Internal("authentication state unavailable".to_owned()))?;
    sqlx::query("DELETE FROM auth_challenges WHERE expires_at <= $1 OR (consumed_at IS NOT NULL AND consumed_at <= $2)")
        .bind(now_i64)
        .bind(now_i64.saturating_sub(600))
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::Internal("authentication state unavailable".to_owned()))?;
    let inserted = sqlx::query("INSERT INTO auth_challenges (wallet, message, expires_at) VALUES ($1,$2,$3) ON CONFLICT (wallet) DO NOTHING")
        .bind(wallet.to_string())
        .bind(&candidate.message)
        .bind(i64::try_from(candidate.expires_at).map_err(|_| ApiError::Internal("challenge expiry overflow".to_owned()))?)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::Internal("authentication state unavailable".to_owned()))?;

    let current = sqlx::query_as::<_, (String, i64, Option<i64>)>(
        "SELECT message, expires_at, consumed_at FROM auth_challenges WHERE wallet = $1 FOR UPDATE",
    )
    .bind(wallet.to_string())
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| ApiError::Internal("authentication state unavailable".to_owned()))?;

    if inserted.rows_affected() == 1 {
        let active_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM auth_challenges WHERE consumed_at IS NULL AND expires_at > $1",
        )
        .bind(now_i64)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ApiError::Internal("authentication state unavailable".to_owned()))?;
        if active_count > MAX_ACTIVE_CHALLENGES {
            return Err(ApiError::TooManyRequests);
        }
    }

    let challenge = if current.2.is_none() && current.1 > now_i64 {
        Challenge {
            message: current.0,
            expires_at: u64::try_from(current.1).unwrap_or_default(),
        }
    } else {
        let active_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM auth_challenges WHERE consumed_at IS NULL AND expires_at > $1",
        )
        .bind(now_i64)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ApiError::Internal("authentication state unavailable".to_owned()))?;
        if active_count >= MAX_ACTIVE_CHALLENGES {
            return Err(ApiError::TooManyRequests);
        }
        sqlx::query("UPDATE auth_challenges SET message = $2, expires_at = $3, consumed_at = NULL, created_at = NOW() WHERE wallet = $1")
            .bind(wallet.to_string())
            .bind(&candidate.message)
            .bind(i64::try_from(candidate.expires_at).map_err(|_| ApiError::Internal("challenge expiry overflow".to_owned()))?)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::Internal("authentication state unavailable".to_owned()))?;
        candidate
    };
    tx.commit()
        .await
        .map_err(|_| ApiError::Internal("authentication state unavailable".to_owned()))?;
    Ok(challenge)
}

async fn verify_and_consume_challenge_db(
    database: &PgPool,
    wallet: Pubkey,
    encoded_signature: &str,
) -> Result<(), ApiError> {
    let row = sqlx::query_as::<_, (String, i64)>(
        "SELECT message, expires_at FROM auth_challenges WHERE wallet = $1 AND consumed_at IS NULL",
    )
    .bind(wallet.to_string())
    .fetch_optional(database)
    .await
    .map_err(|_| ApiError::Internal("authentication state unavailable".to_owned()))?
    .ok_or_else(|| ApiError::Unauthorized("no active challenge for wallet".to_owned()))?;
    let now = unix_time();
    if row.1 <= i64::try_from(now).unwrap_or(i64::MAX) {
        return Err(ApiError::Unauthorized("challenge expired".to_owned()));
    }
    verify_wallet_signature(wallet, &row.0, encoded_signature)?;
    let consumed = sqlx::query(
        "UPDATE auth_challenges SET consumed_at = $3 WHERE wallet = $1 AND message = $2 AND consumed_at IS NULL AND expires_at > $3",
    )
    .bind(wallet.to_string())
    .bind(row.0)
    .bind(i64::try_from(now).unwrap_or(i64::MAX))
    .execute(database)
    .await
    .map_err(|_| ApiError::Internal("authentication state unavailable".to_owned()))?;
    if consumed.rows_affected() != 1 {
        return Err(ApiError::Unauthorized(
            "challenge was replaced or already consumed".to_owned(),
        ));
    }
    Ok(())
}

async fn verify_challenge(
    State(state): State<AppState>,
    Json(payload): Json<VerifyRequest>,
) -> Result<Json<TokenResponse>, ApiError> {
    let wallet = parse_wallet(&payload.wallet)?;
    let database = state.database.as_ref().ok_or_else(|| {
        ApiError::Internal("authentication database is not configured".to_owned())
    })?;
    verify_and_consume_challenge_db(database, wallet, &payload.signature).await?;

    let issued_at = unix_time();
    let claims = Claims {
        sub: wallet.to_string(),
        iat: issued_at,
        exp: issued_at + JWT_TTL_SECONDS,
    };
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.jwt_secret.as_bytes()),
    )
    .map_err(|error| ApiError::Internal(format!("JWT encoding failed: {error}")))?;
    Ok(Json(TokenResponse {
        access_token: token,
        token_type: "Bearer",
        expires_in: JWT_TTL_SECONDS,
    }))
}

async fn check_store_authorization(
    State(state): State<AppState>,
    Path(store_address): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Json<AuthorizationResponse>, ApiError> {
    let store = parse_wallet(&store_address)?;
    let (wallet, role) = authorize_store(&state, &headers, store).await?;
    Ok(Json(AuthorizationResponse {
        store: store.to_string(),
        wallet: wallet.to_string(),
        role,
    }))
}

async fn list_products(
    State(state): State<AppState>,
    Path(store_address): Path<String>,
    Query(query): Query<ListQuery>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Page<ProductView>>, ApiError> {
    let store = parse_wallet(&store_address)?;
    authorize_store(&state, &headers, store).await?;
    let accounts = state.chain.get_products_for_store(store).await?;
    let mut products = Vec::with_capacity(accounts.len());
    for (address, account) in accounts {
        let product = OnChainProduct::decode(address, &account.data)
            .map_err(|error| ApiError::Upstream(error.to_string()))?;
        product
            .validate(state.chain.program_id())
            .map_err(|error| ApiError::Upstream(error.to_string()))?;
        if product.store != store {
            return Err(ApiError::Upstream(
                "Product account references a different Store".to_owned(),
            ));
        }
        products.push(ProductView {
            address: product.address.to_string(),
            sku: product.sku,
            name: product.name,
            price_minor: product.price.to_string(),
            stock: product.stock.to_string(),
        });
    }
    products.sort_by(|left, right| left.sku.cmp(&right.sku));
    let total = products.len();
    let (limit, offset) = page_window(total, query.limit, query.offset)?;
    let items = products.into_iter().skip(offset).take(limit).collect();
    Ok(Json(Page {
        total,
        limit,
        offset,
        items,
    }))
}

async fn list_movements(
    State(state): State<AppState>,
    Path(store_address): Path<String>,
    Query(query): Query<MovementQuery>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Page<MovementView>>, ApiError> {
    let store = parse_wallet(&store_address)?;
    authorize_store(&state, &headers, store).await?;
    let sku = query
        .sku
        .map(|value| Sku::parse(value).map(|parsed| parsed.to_string()))
        .transpose()
        .map_err(|error| ApiError::BadRequest(format!("invalid SKU filter: {error}")))?;

    let database = state
        .database
        .as_ref()
        .ok_or_else(|| ApiError::Internal("history database is not configured".to_owned()))?;
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_events WHERE cluster = $1 AND store_address = $2 AND event_type IN ('InventoryMovementRecorded', 'StockChanged') AND ($3::text IS NULL OR sku = $3)",
    )
    .bind(&state.cluster)
    .bind(store.to_string())
    .bind(sku.as_deref())
    .fetch_one(database)
    .await
    .map_err(|_| ApiError::Internal("inventory history query failed".to_owned()))?;
    let total = usize::try_from(total)
        .map_err(|_| ApiError::Internal("inventory history count is invalid".to_owned()))?;
    let (limit, offset) = page_window(total, query.limit, query.offset)?;

    let rows = sqlx::query(
        "SELECT signature, event_ordinal, slot, event_type, schema_version, sku, actor_wallet, quantity_delta::text AS quantity_delta, resulting_stock::text AS resulting_stock, reason_code, external_reference, payload FROM inventory_events WHERE cluster = $1 AND store_address = $2 AND event_type IN ('InventoryMovementRecorded', 'StockChanged') AND ($3::text IS NULL OR sku = $3) ORDER BY slot DESC, event_ordinal DESC, id DESC LIMIT $4 OFFSET $5",
    )
    .bind(&state.cluster)
    .bind(store.to_string())
    .bind(sku.as_deref())
    .bind(i64::try_from(limit).map_err(|_| ApiError::BadRequest("limit is too large".to_owned()))?)
    .bind(i64::try_from(offset).map_err(|_| ApiError::BadRequest("offset is too large".to_owned()))?)
    .fetch_all(database)
    .await
    .map_err(|_| ApiError::Internal("inventory history query failed".to_owned()))?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let slot: i64 = row
            .try_get("slot")
            .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?;
        items.push(MovementView {
            signature: row
                .try_get("signature")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
            event_ordinal: row
                .try_get("event_ordinal")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
            slot: u64::try_from(slot)
                .map_err(|_| ApiError::Internal("invalid history slot".to_owned()))?,
            event_type: row
                .try_get("event_type")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
            schema_version: row
                .try_get("schema_version")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
            sku: row
                .try_get("sku")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
            actor_wallet: row
                .try_get("actor_wallet")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
            quantity_delta: row
                .try_get("quantity_delta")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
            resulting_stock: row
                .try_get("resulting_stock")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
            reason_code: row
                .try_get("reason_code")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
            external_reference: row
                .try_get("external_reference")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
            payload: row
                .try_get("payload")
                .map_err(|_| ApiError::Internal("invalid history row".to_owned()))?,
        });
    }

    Ok(Json(Page {
        total,
        limit,
        offset,
        items,
    }))
}

async fn get_indexer_status(
    State(state): State<AppState>,
    Path(store_address): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Json<IndexerStatusView>, ApiError> {
    let store = parse_wallet(&store_address)?;
    authorize_store(&state, &headers, store).await?;
    let database = state
        .database
        .as_ref()
        .ok_or_else(|| ApiError::Internal("history database is not configured".to_owned()))?;
    let program_id = state.chain.program_id().to_string();
    let row = sqlx::query_as::<_, (i64, i64, i64, Option<i64>, bool)>(
        "SELECT h.observed_slot, h.last_reconciled_slot, h.event_projection_mismatches, c.last_processed_slot, (h.indexing_error IS NULL AND h.reconciliation_error IS NULL AND h.last_indexed_at > NOW() - INTERVAL '120 seconds' AND h.last_reconciled_at > NOW() - INTERVAL '120 seconds') AS healthy FROM indexer_health h LEFT JOIN indexer_cursors c ON c.cluster = h.cluster AND c.program_id = h.program_id WHERE h.cluster = $1 AND h.program_id = $2",
    )
    .bind(&state.cluster)
    .bind(program_id)
    .fetch_optional(database)
    .await
    .map_err(|_| ApiError::Internal("indexer status query failed".to_owned()))?
    .ok_or_else(|| ApiError::Upstream("indexer has not completed its first reconciliation".to_owned()))?;
    let observed_slot = u64::try_from(row.0)
        .map_err(|_| ApiError::Internal("invalid indexer status".to_owned()))?;
    let last_reconciled_slot = u64::try_from(row.1)
        .map_err(|_| ApiError::Internal("invalid indexer status".to_owned()))?;
    let last_indexed_slot = u64::try_from(row.3.unwrap_or_default())
        .map_err(|_| ApiError::Internal("invalid indexer cursor".to_owned()))?;
    Ok(Json(IndexerStatusView {
        observed_slot,
        last_reconciled_slot,
        last_indexed_slot,
        indexing_lag_slots: observed_slot.saturating_sub(last_indexed_slot),
        event_projection_mismatches: u64::try_from(row.2)
            .map_err(|_| ApiError::Internal("invalid mismatch count".to_owned()))?,
        healthy: row.4,
    }))
}

async fn get_inventory_report(
    State(state): State<AppState>,
    Path(store_address): Path<String>,
    Query(query): Query<ReportQuery>,
    headers: axum::http::HeaderMap,
) -> Result<Response, ApiError> {
    let store = parse_wallet(&store_address)?;
    authorize_store(&state, &headers, store).await?;
    let accounts = state.chain.get_products_for_store(store).await?;
    let mut inventory = Inventory::new();
    for (address, account) in accounts {
        let on_chain = OnChainProduct::decode(address, &account.data)
            .map_err(|error| ApiError::Upstream(error.to_string()))?;
        on_chain
            .validate(state.chain.program_id())
            .map_err(|error| ApiError::Upstream(error.to_string()))?;
        if on_chain.store != store {
            return Err(ApiError::Upstream(
                "Product account references a different Store".to_owned(),
            ));
        }
        let sku = Sku::parse(&on_chain.sku)
            .map_err(|error| ApiError::Upstream(format!("invalid on-chain SKU: {error}")))?;
        let product = Product::new(sku.clone(), on_chain.name, on_chain.price)
            .map_err(|error| ApiError::Upstream(format!("invalid on-chain Product: {error}")))?;
        inventory
            .register(product)
            .map_err(|error| ApiError::Upstream(format!("invalid inventory state: {error}")))?;
        if on_chain.stock > 0 {
            inventory
                .add_stock(&sku, on_chain.stock)
                .map_err(|error| ApiError::Upstream(format!("invalid on-chain stock: {error}")))?;
        }
    }
    let report = InventoryReport::from_inventory(&inventory)
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    let (limit, offset) = page_window(report.product_count, query.limit, query.offset)?;
    let page = InventoryReportPage {
        product_count: report.product_count,
        total_units: report.total_units.to_string(),
        total_valuation_minor: report.total_valuation_minor.to_string(),
        limit,
        offset,
        products: report
            .products
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|product| ProductReportView {
                sku: product.sku,
                name: product.name,
                unit_price_minor: product.unit_price_minor.to_string(),
                quantity: product.quantity.to_string(),
                line_value_minor: product.line_value_minor.to_string(),
            })
            .collect(),
    };
    match query.format.as_deref().unwrap_or("json") {
        "json" => Ok((StatusCode::OK, Json(page)).into_response()),
        "csv" => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/csv; charset=utf-8")
            .body(Body::from(report_to_csv(&page)))
            .map_err(|error| ApiError::Internal(error.to_string())),
        _ => Err(ApiError::BadRequest(
            "format must be json or csv".to_owned(),
        )),
    }
}

fn page_window(
    total: usize,
    requested_limit: Option<usize>,
    requested_offset: Option<usize>,
) -> Result<(usize, usize), ApiError> {
    let limit = requested_limit.unwrap_or(100);
    if !(1..=500).contains(&limit) {
        return Err(ApiError::BadRequest(
            "limit must be between 1 and 500".to_owned(),
        ));
    }
    Ok((limit, requested_offset.unwrap_or(0).min(total)))
}

async fn authorize_store(
    state: &AppState,
    headers: &axum::http::HeaderMap,
    store_address: Pubkey,
) -> Result<(Pubkey, &'static str), ApiError> {
    let wallet = parse_wallet(&authenticated_wallet(headers, state)?)?;
    let account = state.chain.get_account(store_address).await?;
    if account.owner != state.chain.program_id() {
        return Err(ApiError::BadRequest(
            "account is not owned by the configured Twine program".to_owned(),
        ));
    }
    validate_store_address(&account.data, store_address, state.chain.program_id())?;
    let role = decode_store_role(&account.data, wallet)?;
    Ok((wallet, role))
}

fn report_to_csv(report: &InventoryReportPage) -> String {
    let mut output = format!(
        "# product_count={},total_units={},total_valuation_minor={},limit={},offset={}\n",
        report.product_count,
        report.total_units,
        report.total_valuation_minor,
        report.limit,
        report.offset,
    );
    output.push_str("sku,name,unit_price_minor,quantity,line_value_minor\n");
    for product in &report.products {
        output.push_str(&format!(
            "{},{},{},{},{}\n",
            csv_escape(&product.sku),
            csv_escape(&product.name),
            product.unit_price_minor,
            product.quantity,
            product.line_value_minor,
        ));
    }
    output
}

fn csv_escape(value: &str) -> String {
    // Spreadsheet applications may evaluate cells beginning with formula
    // operators. Check past leading whitespace/control characters as well.
    let formula_leading = value
        .trim_start_matches(|character: char| character.is_whitespace() || character.is_control())
        .chars()
        .next()
        .is_some_and(|character| matches!(character, '=' | '+' | '-' | '@'));
    let safe_value = if formula_leading {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", safe_value.replace("\"", "\"\""))
}

#[cfg(test)]
fn verify_and_consume_challenge(
    challenges: &Mutex<HashMap<Pubkey, Challenge>>,
    wallet: Pubkey,
    encoded_signature: &str,
) -> Result<(), ApiError> {
    // Read a snapshot first. Invalid signatures must not consume the challenge.
    let challenge = challenges
        .lock()
        .map_err(|_| ApiError::Internal("challenge store lock poisoned".to_owned()))?
        .get(&wallet)
        .cloned()
        .ok_or_else(|| ApiError::Unauthorized("no active challenge for wallet".to_owned()))?;

    if challenge.expires_at <= unix_time() {
        return Err(ApiError::Unauthorized("challenge expired".to_owned()));
    }
    verify_wallet_signature(wallet, &challenge.message, encoded_signature)?;

    // Re-check the exact snapshot under the lock before consuming it. This
    // makes consumption single-use under concurrency and avoids deleting a
    // newer challenge issued while signature verification was in progress.
    let mut active = challenges
        .lock()
        .map_err(|_| ApiError::Internal("challenge store lock poisoned".to_owned()))?;
    if active.get(&wallet) != Some(&challenge) {
        return Err(ApiError::Unauthorized(
            "challenge was replaced or already consumed".to_owned(),
        ));
    }
    active.remove(&wallet);
    Ok(())
}

fn verify_wallet_signature(
    wallet: Pubkey,
    message: &str,
    encoded_signature: &str,
) -> Result<(), ApiError> {
    let signature = Signature::from_str(encoded_signature)
        .map_err(|_| ApiError::BadRequest("invalid wallet signature encoding".to_owned()))?;
    if !signature.verify(wallet.as_ref(), message.as_bytes()) {
        return Err(ApiError::Unauthorized(
            "wallet signature verification failed".to_owned(),
        ));
    }
    Ok(())
}

fn authenticated_wallet(
    headers: &axum::http::HeaderMap,
    state: &AppState,
) -> Result<String, ApiError> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(|| ApiError::Unauthorized("missing bearer token".to_owned()))?;
    let decoded = decode::<Claims>(
        token,
        &DecodingKey::from_secret(state.jwt_secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|_| ApiError::Unauthorized("invalid or expired bearer token".to_owned()))?;
    Ok(decoded.claims.sub)
}

fn validate_store_address(
    data: &[u8],
    address: Pubkey,
    program_id: Pubkey,
) -> Result<(), ApiError> {
    if data.len() != 580 {
        return Err(ApiError::BadRequest(
            "unexpected Store account size".to_owned(),
        ));
    }
    let discriminator = Sha256::digest(b"account:Store");
    if data[..8] != discriminator[..8] {
        return Err(ApiError::BadRequest(
            "invalid Store account discriminator".to_owned(),
        ));
    }
    let owner = Pubkey::new_from_array(
        data[8..40]
            .try_into()
            .map_err(|_| ApiError::BadRequest("malformed Store owner".to_owned()))?,
    );
    let (expected_address, expected_bump) =
        Pubkey::find_program_address(&[b"store", owner.as_ref()], &program_id);
    if address != expected_address {
        return Err(ApiError::BadRequest(
            "Store address does not match its owner PDA".to_owned(),
        ));
    }
    if data[40] != expected_bump {
        return Err(ApiError::BadRequest(
            "Store bump does not match its owner PDA".to_owned(),
        ));
    }
    Ok(())
}

fn decode_store_role(data: &[u8], wallet: Pubkey) -> Result<&'static str, ApiError> {
    // Anchor discriminator (8), owner (32), bump (1), manager_count (1),
    // then 16 fixed-width Pubkeys. Total account allocation is 580 bytes.
    if data.len() != 580 {
        return Err(ApiError::BadRequest(
            "unexpected Store account size".to_owned(),
        ));
    }
    let discriminator = Sha256::digest(b"account:Store");
    if data[..8] != discriminator[..8] {
        return Err(ApiError::BadRequest(
            "invalid Store account discriminator".to_owned(),
        ));
    }
    let owner = Pubkey::new_from_array(
        data[8..40]
            .try_into()
            .map_err(|_| ApiError::BadRequest("malformed Store owner".to_owned()))?,
    );
    let manager_count = usize::from(data[41]);
    if manager_count > MAX_MANAGERS {
        return Err(ApiError::BadRequest(
            "malformed Store manager count".to_owned(),
        ));
    }
    if wallet == owner {
        return Ok("owner");
    }
    for index in 0..manager_count {
        let start = 42 + index * 32;
        let manager = Pubkey::new_from_array(
            data[start..start + 32]
                .try_into()
                .map_err(|_| ApiError::BadRequest("malformed Store manager".to_owned()))?,
        );
        if wallet == manager {
            return Ok("manager");
        }
    }
    Err(ApiError::Forbidden)
}

async fn rate_limit_middleware(
    State(state): State<AppState>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    if request.uri().path() == "/health" {
        return next.run(request).await;
    }
    let is_get = request.method() == Method::GET;
    let peer = request
        .extensions()
        .get::<axum::extract::ConnectInfo<SocketAddr>>()
        .map(|connect| rate_limit_peer(connect.0))
        .unwrap_or_else(|| "unknown-client".to_owned());
    let Some(database) = state.database.as_ref() else {
        return ApiError::Internal("rate-limit database is not configured".to_owned())
            .into_response();
    };
    match allow_rate_limit_db(database, &peer, is_get).await {
        Ok(true) => next.run(request).await,
        Ok(false) => ApiError::TooManyRequests.into_response(),
        Err(_) => ApiError::Internal("rate-limit state unavailable".to_owned()).into_response(),
    }
}

fn rate_limit_peer(peer: SocketAddr) -> String {
    // Source ports are ephemeral and change across TCP connections. Rate
    // limiting must follow the client IP rather than an individual socket.
    peer.ip().to_string()
}

async fn allow_rate_limit_db(
    database: &PgPool,
    peer: &str,
    is_get: bool,
) -> Result<bool, sqlx::Error> {
    let limit: i32 = if is_get { 300 } else { 60 };
    let key = format!("{peer}:{}", if is_get { "get" } else { "mutating" });
    let now = i64::try_from(unix_time()).unwrap_or(i64::MAX);
    sqlx::query(
        "INSERT INTO api_rate_limits (bucket_key, window_started_at, request_count, expires_at) VALUES ($1,$2,0,$3) ON CONFLICT (bucket_key) DO NOTHING",
    )
    .bind(&key)
    .bind(now)
    .bind(now.saturating_add(RATE_LIMIT_WINDOW_SECONDS))
    .execute(database)
    .await?;

    let allowed = sqlx::query_scalar::<_, i32>(
        "UPDATE api_rate_limits SET          window_started_at = CASE WHEN window_started_at <= $2 - 60 THEN $2 ELSE window_started_at END,          request_count = CASE WHEN window_started_at <= $2 - 60 THEN 1 ELSE request_count + 1 END,          expires_at = $2 + 60, updated_at = NOW()          WHERE bucket_key = $1 AND (window_started_at <= $2 - 60 OR request_count < $3)          RETURNING request_count",
    )
    .bind(&key)
    .bind(now)
    .bind(limit)
    .fetch_optional(database)
    .await?;
    if now % RATE_LIMIT_WINDOW_SECONDS < 2 {
        sqlx::query("DELETE FROM api_rate_limits WHERE expires_at < $1")
            .bind(now)
            .execute(database)
            .await?;
    }
    Ok(allowed.is_some())
}

fn parse_wallet(value: &str) -> Result<Pubkey, ApiError> {
    Pubkey::from_str(value)
        .map_err(|_| ApiError::BadRequest("invalid Solana public key".to_owned()))
}

fn unix_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_sdk::signature::{Keypair, Signer};

    fn encoded_store(owner: Pubkey, managers: &[Pubkey]) -> Vec<u8> {
        let discriminator = Sha256::digest(b"account:Store");
        let mut data = vec![0_u8; 580];
        data[..8].copy_from_slice(&discriminator[..8]);
        data[8..40].copy_from_slice(owner.as_ref());
        data[41] = managers.len() as u8;
        for (index, manager) in managers.iter().enumerate() {
            let start = 42 + index * 32;
            data[start..start + 32].copy_from_slice(manager.as_ref());
        }
        data
    }

    #[test]
    fn store_role_is_decoded_from_current_account_data() {
        let owner = Pubkey::new_unique();
        let manager = Pubkey::new_unique();
        let stranger = Pubkey::new_unique();
        let data = encoded_store(owner, &[manager]);
        assert_eq!(decode_store_role(&data, owner).unwrap(), "owner");
        assert_eq!(decode_store_role(&data, manager).unwrap(), "manager");
        assert!(matches!(
            decode_store_role(&data, stranger),
            Err(ApiError::Forbidden)
        ));
    }

    #[test]
    fn store_account_must_match_its_owner_pda_and_discriminator() {
        let owner = Pubkey::new_unique();
        let program_id = Pubkey::new_unique();
        let (store, bump) = Pubkey::find_program_address(&[b"store", owner.as_ref()], &program_id);
        let mut data = encoded_store(owner, &[]);
        data[40] = bump;
        assert!(validate_store_address(&data, store, program_id).is_ok());
        assert!(validate_store_address(&data, Pubkey::new_unique(), program_id).is_err());

        let mut malformed_bump = data.clone();
        malformed_bump[40] = bump.wrapping_add(1);
        assert!(validate_store_address(&malformed_bump, store, program_id).is_err());

        let mut malformed = data;
        malformed[0] ^= 0xff;
        assert!(validate_store_address(&malformed, store, program_id).is_err());
        assert!(decode_store_role(&malformed, owner).is_err());
    }

    #[test]
    fn malformed_store_account_is_rejected() {
        let wallet = Pubkey::new_unique();
        assert!(matches!(
            decode_store_role(&[0; 64], wallet),
            Err(ApiError::BadRequest(_))
        ));
        let mut data = encoded_store(wallet, &[]);
        data[41] = 17;
        assert!(matches!(
            decode_store_role(&data, wallet),
            Err(ApiError::BadRequest(_))
        ));
    }

    #[test]
    fn jwt_identity_is_signed_and_expiration_is_enforced() {
        let wallet = Pubkey::new_unique();
        let secret = "unit-test-secret-with-sufficient-entropy";
        let claims = Claims {
            sub: wallet.to_string(),
            iat: unix_time(),
            exp: unix_time() + JWT_TTL_SECONDS,
        };
        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(secret.as_bytes()),
        )
        .unwrap();
        let state = AppState {
            chain: ChainClient::new("http://127.0.0.1:8899", Pubkey::new_unique()),
            jwt_secret: Arc::new(secret.to_owned()),
            database: None,
            cluster: "test".to_owned(),
        };
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        assert_eq!(
            authenticated_wallet(&headers, &state).unwrap(),
            wallet.to_string()
        );
    }
    #[test]
    fn api_inventory_values_serialize_as_decimal_strings_without_u64_loss() {
        let product = ProductView {
            address: "product".to_owned(),
            sku: "MAX".to_owned(),
            name: "Maximum".to_owned(),
            price_minor: u64::MAX.to_string(),
            stock: u64::MAX.to_string(),
        };
        let encoded = serde_json::to_value(product).unwrap();
        assert_eq!(encoded["price_minor"], u64::MAX.to_string());
        assert_eq!(encoded["stock"], u64::MAX.to_string());

        let report = InventoryReportPage {
            product_count: 1,
            total_units: u64::MAX.to_string(),
            total_valuation_minor: u64::MAX.to_string(),
            limit: 100,
            offset: 0,
            products: vec![ProductReportView {
                sku: "MAX".to_owned(),
                name: "Maximum".to_owned(),
                unit_price_minor: u64::MAX.to_string(),
                quantity: u64::MAX.to_string(),
                line_value_minor: u64::MAX.to_string(),
            }],
        };
        let encoded = serde_json::to_value(report).unwrap();
        assert_eq!(encoded["total_units"], u64::MAX.to_string());
        assert_eq!(encoded["products"][0]["quantity"], u64::MAX.to_string());
    }

    #[test]
    fn csv_export_neutralizes_spreadsheet_formula_fields() {
        for value in [
            "=1+1",
            "+SUM(A1:A2)",
            "-1+2",
            "@SUM(A1)",
            "  =1+1",
            "\t@SUM(A1)",
        ] {
            let escaped = csv_escape(value);
            assert!(escaped.starts_with("\"'"), "unsafe CSV cell: {value:?}");
        }
        assert_eq!(csv_escape("ordinary text"), "\"ordinary text\"");
    }

    #[test]
    fn csv_export_quotes_fields_and_escapes_embedded_quotes() {
        let report = InventoryReportPage {
            product_count: 1,
            total_units: "2".to_owned(),
            total_valuation_minor: "500".to_owned(),
            limit: 100,
            offset: 0,
            products: vec![twine_core::ProductReport {
                sku: "SKU,1".to_owned(),
                name: "Widget \"Pro\"".to_owned(),
                unit_price_minor: "250".to_owned(),
                quantity: "2".to_owned(),
                line_value_minor: "500".to_owned(),
            }],
        };
        let csv = report_to_csv(&report);
        assert!(csv.contains("\"SKU,1\""));
        assert!(csv.contains("\"Widget \"\"Pro\"\"\""));
    }
    fn test_state(secret: &str) -> AppState {
        AppState {
            chain: ChainClient::new("http://127.0.0.1:8899", Pubkey::new_unique()),
            jwt_secret: Arc::new(secret.to_owned()),
            database: None,
            cluster: "test".to_owned(),
        }
    }

    #[test]
    fn issuing_a_challenge_reuses_an_unexpired_wallet_challenge() {
        let wallet = Pubkey::new_unique();
        let challenges = Mutex::new(HashMap::new());
        let first = issue_or_reuse_challenge(&challenges, wallet, 1_000).unwrap();
        let second = issue_or_reuse_challenge(&challenges, wallet, 1_001).unwrap();

        assert_eq!(first, second);
        assert_eq!(challenges.lock().unwrap().len(), 1);
    }

    #[test]
    fn issuing_a_challenge_replaces_an_expired_wallet_challenge() {
        let wallet = Pubkey::new_unique();
        let challenges = Mutex::new(HashMap::new());
        let expired = Challenge {
            message: "expired".to_owned(),
            expires_at: 999,
        };
        challenges.lock().unwrap().insert(wallet, expired);

        let fresh = issue_or_reuse_challenge(&challenges, wallet, 1_000).unwrap();
        assert_ne!(fresh.message, "expired");
        assert!(fresh.expires_at > 1_000);
    }

    #[test]
    fn invalid_wallet_signature_does_not_consume_active_challenge() {
        let signer = Keypair::new();
        let wallet = signer.pubkey();
        let message = "Sign in to Twine\\nNonce: challenge-preservation";
        let challenge = Challenge {
            message: message.to_owned(),
            expires_at: unix_time() + CHALLENGE_TTL_SECONDS,
        };
        let challenges = Mutex::new(HashMap::from([(wallet, challenge)]));

        assert!(matches!(
            verify_and_consume_challenge(&challenges, wallet, &Signature::default().to_string()),
            Err(ApiError::Unauthorized(_))
        ));
        assert!(challenges.lock().unwrap().contains_key(&wallet));

        let valid_signature = signer.sign_message(message.as_bytes()).to_string();
        assert!(verify_and_consume_challenge(&challenges, wallet, &valid_signature).is_ok());
        assert!(!challenges.lock().unwrap().contains_key(&wallet));
        assert!(matches!(
            verify_and_consume_challenge(&challenges, wallet, &valid_signature),
            Err(ApiError::Unauthorized(_))
        ));
    }

    #[test]
    fn expired_challenges_are_rejected_without_consuming_newer_challenges() {
        let signer = Keypair::new();
        let wallet = signer.pubkey();
        let message = "Sign in to Twine\\nNonce: expired";
        let challenges = Mutex::new(HashMap::from([(
            wallet,
            Challenge {
                message: message.to_owned(),
                expires_at: unix_time().saturating_sub(1),
            },
        )]));
        let signature = signer.sign_message(message.as_bytes()).to_string();
        assert!(matches!(
            verify_and_consume_challenge(&challenges, wallet, &signature),
            Err(ApiError::Unauthorized(_))
        ));
        assert!(challenges.lock().unwrap().contains_key(&wallet));
    }

    #[test]
    fn wallet_signature_verification_accepts_only_the_signing_wallet() {
        let signer = Keypair::new();
        let message = "Sign in to Twine\\nNonce: test";
        let signature = signer.sign_message(message.as_bytes());
        assert!(verify_wallet_signature(signer.pubkey(), message, &signature.to_string()).is_ok());
        assert!(
            verify_wallet_signature(Pubkey::new_unique(), message, &signature.to_string()).is_err()
        );
    }

    #[test]
    fn missing_and_expired_bearer_tokens_are_rejected() {
        let state = test_state("unit-test-secret-with-sufficient-entropy");
        let headers = axum::http::HeaderMap::new();
        assert!(matches!(
            authenticated_wallet(&headers, &state),
            Err(ApiError::Unauthorized(_))
        ));

        let claims = Claims {
            sub: Pubkey::new_unique().to_string(),
            iat: unix_time().saturating_sub(240),
            exp: unix_time().saturating_sub(120),
        };
        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(state.jwt_secret.as_bytes()),
        )
        .unwrap();
        let mut expired_headers = axum::http::HeaderMap::new();
        expired_headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        assert!(matches!(
            authenticated_wallet(&expired_headers, &state),
            Err(ApiError::Unauthorized(_))
        ));
    }

    #[test]
    fn rate_limit_peer_ignores_ephemeral_source_port() {
        let first: SocketAddr = "203.0.113.10:41000".parse().unwrap();
        let second: SocketAddr = "203.0.113.10:52000".parse().unwrap();
        assert_eq!(rate_limit_peer(first), rate_limit_peer(second));
    }

    #[test]
    fn pagination_validates_limits_and_clamps_offsets() {
        assert_eq!(page_window(40, None, None).unwrap(), (100, 0));
        assert_eq!(page_window(40, Some(10), Some(12)).unwrap(), (10, 12));
        assert_eq!(page_window(40, Some(10), Some(99)).unwrap(), (10, 40));
        assert!(page_window(40, Some(0), None).is_err());
        assert!(page_window(40, Some(501), None).is_err());
    }
}
