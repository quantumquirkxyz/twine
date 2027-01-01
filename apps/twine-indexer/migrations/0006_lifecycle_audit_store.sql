CREATE TABLE IF NOT EXISTS lifecycle_audit_events (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    sequence BIGINT NOT NULL CHECK (sequence > 0),
    schema_version SMALLINT NOT NULL CHECK (schema_version > 0),
    event_type TEXT NOT NULL,
    payload JSONB NOT NULL,
    event_digest TEXT NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (sequence)
);

CREATE TABLE IF NOT EXISTS lifecycle_audit_anchors (
    anchor_id TEXT PRIMARY KEY,
    event_count BIGINT NOT NULL CHECK (event_count >= 0),
    export_digest TEXT NOT NULL,
    retained_until TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Export callers must use the SECURITY DEFINER boundary (or an application
-- role with an equivalent narrowly-scoped grant); table access is fail-closed.
REVOKE ALL ON lifecycle_audit_events, lifecycle_audit_anchors FROM PUBLIC;
