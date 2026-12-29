BEGIN;

CREATE TABLE IF NOT EXISTS indexed_transactions (
    cluster TEXT NOT NULL,
    signature TEXT NOT NULL,
    slot BIGINT NOT NULL CHECK (slot >= 0),
    block_time TIMESTAMPTZ,
    success BOOLEAN NOT NULL,
    program_id TEXT NOT NULL,
    observed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (cluster, signature)
);

CREATE TABLE IF NOT EXISTS inventory_events (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    cluster TEXT NOT NULL,
    signature TEXT NOT NULL,
    event_ordinal INTEGER NOT NULL CHECK (event_ordinal >= 0),
    slot BIGINT NOT NULL CHECK (slot >= 0),
    store_address TEXT NOT NULL,
    product_address TEXT,
    sku TEXT,
    event_type TEXT NOT NULL,
    schema_version SMALLINT NOT NULL DEFAULT 1 CHECK (schema_version > 0),
    actor_wallet TEXT,
    quantity_delta NUMERIC(20, 0),
    resulting_stock NUMERIC(20, 0),
    reason_code TEXT,
    external_reference TEXT,
    payload JSONB NOT NULL,
    indexed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT inventory_events_transaction_fk FOREIGN KEY (cluster, signature) REFERENCES indexed_transactions (cluster, signature) ON DELETE RESTRICT,
    CONSTRAINT inventory_events_identity_unique UNIQUE (cluster, signature, event_ordinal),
    CONSTRAINT inventory_events_nonnegative_stock CHECK (resulting_stock IS NULL OR resulting_stock BETWEEN 0 AND 18446744073709551615),
    CONSTRAINT inventory_events_u64_delta CHECK (quantity_delta IS NULL OR quantity_delta BETWEEN -18446744073709551615 AND 18446744073709551615)
);

CREATE INDEX IF NOT EXISTS inventory_events_store_slot_idx ON inventory_events (cluster, store_address, slot DESC, id DESC);
CREATE INDEX IF NOT EXISTS inventory_events_product_slot_idx ON inventory_events (cluster, product_address, slot DESC, id DESC) WHERE product_address IS NOT NULL;
CREATE INDEX IF NOT EXISTS inventory_events_actor_slot_idx ON inventory_events (cluster, actor_wallet, slot DESC, id DESC) WHERE actor_wallet IS NOT NULL;

CREATE TABLE IF NOT EXISTS indexer_cursors (
    cluster TEXT NOT NULL,
    program_id TEXT NOT NULL,
    last_processed_slot BIGINT NOT NULL DEFAULT 0 CHECK (last_processed_slot >= 0),
    last_signature TEXT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (cluster, program_id)
);

CREATE TABLE IF NOT EXISTS product_projection (
    cluster TEXT NOT NULL,
    product_address TEXT NOT NULL,
    store_address TEXT NOT NULL,
    sku TEXT NOT NULL,
    name TEXT NOT NULL,
    price_minor NUMERIC(20, 0) NOT NULL CHECK (price_minor BETWEEN 1 AND 18446744073709551615),
    stock NUMERIC(20, 0) NOT NULL CHECK (stock BETWEEN 0 AND 18446744073709551615),
    observed_slot BIGINT NOT NULL CHECK (observed_slot >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (cluster, product_address),
    UNIQUE (cluster, store_address, sku)
);

COMMIT;
