CREATE TABLE IF NOT EXISTS unsupported_indexer_events (
    cluster TEXT NOT NULL,
    program_id TEXT NOT NULL,
    signature TEXT NOT NULL,
    slot BIGINT NOT NULL CHECK (slot >= 0),
    event_ordinal INTEGER NOT NULL CHECK (event_ordinal >= 0),
    discriminator TEXT,
    payload_hash TEXT NOT NULL,
    error TEXT NOT NULL,
    first_seen_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    observations BIGINT NOT NULL DEFAULT 1 CHECK (observations > 0),
    PRIMARY KEY (cluster, program_id, signature, event_ordinal)
);

CREATE INDEX IF NOT EXISTS unsupported_indexer_events_pending_idx
    ON unsupported_indexer_events (cluster, program_id, last_seen_at DESC);
