use sqlx::PgPool;
use std::time::{SystemTime, UNIX_EPOCH};

#[tokio::test]
async fn shared_challenges_are_single_use_and_rate_limits_are_atomic(
) -> Result<(), Box<dyn std::error::Error>> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(database_url) => database_url,
        Err(std::env::VarError::NotPresent) => {
            eprintln!("skipping shared-state integration test: DATABASE_URL is not configured");
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    let pool = PgPool::connect(&database_url).await?;
    sqlx::migrate!("../twine-indexer/migrations")
        .run(&pool)
        .await?;

    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    let nonce = format!("api-state-{now}-{}", std::process::id());
    let wallet = format!("wallet-{nonce}");
    let message = format!("Sign in to Twine: {nonce}");

    sqlx::query("INSERT INTO auth_challenges (wallet, message, expires_at) VALUES ($1,$2,$3)")
        .bind(&wallet)
        .bind(&message)
        .bind(now + 300)
        .execute(&pool)
        .await?;

    let first_consume = sqlx::query(
        "UPDATE auth_challenges SET consumed_at = $3 WHERE wallet = $1 AND message = $2 AND consumed_at IS NULL AND expires_at > $3",
    )
    .bind(&wallet)
    .bind(&message)
    .bind(now)
    .execute(&pool)
    .await?;
    assert_eq!(first_consume.rows_affected(), 1);

    let replay_consume = sqlx::query(
        "UPDATE auth_challenges SET consumed_at = $3 WHERE wallet = $1 AND message = $2 AND consumed_at IS NULL AND expires_at > $3",
    )
    .bind(&wallet)
    .bind(&message)
    .bind(now)
    .execute(&pool)
    .await?;
    assert_eq!(replay_consume.rows_affected(), 0);

    let bucket = format!("{nonce}:mutating");
    sqlx::query("INSERT INTO api_rate_limits (bucket_key, window_started_at, request_count, expires_at) VALUES ($1,$2,0,$3)")
        .bind(&bucket)
        .bind(now)
        .bind(now + 60)
        .execute(&pool)
        .await?;

    for expected in [Some(1_i32), Some(2_i32), None] {
        let actual = sqlx::query_scalar::<_, i32>(
            "UPDATE api_rate_limits SET window_started_at = CASE WHEN window_started_at <= $2 - 60 THEN $2 ELSE window_started_at END, request_count = CASE WHEN window_started_at <= $2 - 60 THEN 1 ELSE request_count + 1 END, expires_at = $2 + 60 WHERE bucket_key = $1 AND (window_started_at <= $2 - 60 OR request_count < $3) RETURNING request_count",
        )
        .bind(&bucket)
        .bind(now)
        .bind(2_i32)
        .fetch_optional(&pool)
        .await?;
        assert_eq!(actual, expected);
    }

    sqlx::query("DELETE FROM auth_challenges WHERE wallet = $1")
        .bind(&wallet)
        .execute(&pool)
        .await?;
    sqlx::query("DELETE FROM api_rate_limits WHERE bucket_key = $1")
        .bind(&bucket)
        .execute(&pool)
        .await?;
    pool.close().await;
    Ok(())
}
