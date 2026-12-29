BEGIN;

CREATE TABLE IF NOT EXISTS indexer_health (
    cluster TEXT NOT NULL,
    program_id TEXT NOT NULL,
    observed_slot BIGINT NOT NULL DEFAULT 0 CHECK (observed_slot >= 0),
    last_reconciled_slot BIGINT NOT NULL DEFAULT 0 CHECK (last_reconciled_slot >= 0),
    event_projection_mismatches BIGINT NOT NULL DEFAULT 0 CHECK (event_projection_mismatches >= 0),
    last_error TEXT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (cluster, program_id)
);

COMMIT;
