CREATE TABLE IF NOT EXISTS lifecycle_audit_events (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    anchor_id TEXT NOT NULL,
    sequence BIGINT NOT NULL CHECK (sequence > 0),
    schema_version SMALLINT NOT NULL CHECK (schema_version > 0),
    event_type TEXT NOT NULL,
    payload JSONB NOT NULL,
    event_digest TEXT NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (anchor_id, sequence)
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

CREATE OR REPLACE FUNCTION export_lifecycle_audit(requested_anchor_id TEXT)
RETURNS TABLE (sequence BIGINT, schema_version SMALLINT, event_type TEXT, payload JSONB, event_digest TEXT)
LANGUAGE SQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT e.sequence, e.schema_version, e.event_type, e.payload, e.event_digest
    FROM public.lifecycle_audit_events e
    JOIN public.lifecycle_audit_anchors a
      ON a.anchor_id = requested_anchor_id
     AND e.anchor_id = a.anchor_id
    ORDER BY e.sequence ASC;
$$;

REVOKE ALL ON FUNCTION export_lifecycle_audit(TEXT) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION export_lifecycle_audit(TEXT) TO twine;
