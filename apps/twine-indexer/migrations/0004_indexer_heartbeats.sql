ALTER TABLE indexer_health
    ADD COLUMN IF NOT EXISTS last_indexed_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS last_reconciled_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS indexing_error TEXT,
    ADD COLUMN IF NOT EXISTS reconciliation_error TEXT;

UPDATE indexer_health
SET last_reconciled_at = COALESCE(last_reconciled_at, updated_at);

UPDATE indexer_health h
SET last_indexed_at = c.updated_at
FROM indexer_cursors c
WHERE c.cluster = h.cluster
  AND c.program_id = h.program_id
  AND h.last_indexed_at IS NULL;
