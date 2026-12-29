BEGIN;

CREATE TABLE IF NOT EXISTS auth_challenges (
    wallet TEXT PRIMARY KEY,
    message TEXT NOT NULL,
    expires_at BIGINT NOT NULL CHECK (expires_at >= 0),
    consumed_at BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS auth_challenges_expiry_idx ON auth_challenges (expires_at);

CREATE TABLE IF NOT EXISTS api_rate_limits (
    bucket_key TEXT PRIMARY KEY,
    window_started_at BIGINT NOT NULL CHECK (window_started_at >= 0),
    request_count INTEGER NOT NULL CHECK (request_count >= 0),
    expires_at BIGINT NOT NULL CHECK (expires_at >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS api_rate_limits_expiry_idx ON api_rate_limits (expires_at);

COMMIT;
