-- Telemetry history. With TimescaleDB (available and in shared_preload_libraries) the table
-- becomes a hypertable with compression, continuous aggregates and retention; otherwise it
-- stays a plain table and everything else works the same.

CREATE TABLE IF NOT EXISTS entity_history (
  recorded_at TIMESTAMPTZ NOT NULL,
  entity_id TEXT NOT NULL,
  state TEXT NOT NULL,
  numeric_value DOUBLE PRECISION,
  attributes JSONB NOT NULL DEFAULT '{}'::jsonb
);

CREATE INDEX IF NOT EXISTS idx_entity_history_entity_time
  ON entity_history (entity_id, recorded_at DESC);

DO $migration$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_available_extensions WHERE name = 'timescaledb')
     OR current_setting('shared_preload_libraries', true) NOT LIKE '%timescaledb%' THEN
    RAISE NOTICE 'TimescaleDB not available: entity_history stays a plain table';
    RETURN;
  END IF;

  CREATE EXTENSION IF NOT EXISTS timescaledb;

  PERFORM create_hypertable('entity_history', 'recorded_at',
    if_not_exists => TRUE, migrate_data => TRUE);

  EXECUTE $q$
    ALTER TABLE entity_history SET (
      timescaledb.compress,
      timescaledb.compress_segmentby = 'entity_id',
      timescaledb.compress_orderby = 'recorded_at DESC'
    )
  $q$;
  PERFORM add_compression_policy('entity_history', INTERVAL '7 days', if_not_exists => TRUE);

  EXECUTE $q$
    CREATE MATERIALIZED VIEW IF NOT EXISTS entity_history_5m
    WITH (timescaledb.continuous) AS
    SELECT time_bucket('5 minutes', recorded_at) AS bucket, entity_id,
           AVG(numeric_value) AS avg_value, MIN(numeric_value) AS min_value,
           MAX(numeric_value) AS max_value, LAST(numeric_value, recorded_at) AS last_value
    FROM entity_history
    GROUP BY bucket, entity_id
    WITH NO DATA
  $q$;

  EXECUTE $q$
    CREATE MATERIALIZED VIEW IF NOT EXISTS entity_history_1h
    WITH (timescaledb.continuous) AS
    SELECT time_bucket('1 hour', recorded_at) AS bucket, entity_id,
           AVG(numeric_value) AS avg_value, MIN(numeric_value) AS min_value,
           MAX(numeric_value) AS max_value, LAST(numeric_value, recorded_at) AS last_value
    FROM entity_history
    GROUP BY bucket, entity_id
    WITH NO DATA
  $q$;

  PERFORM add_continuous_aggregate_policy('entity_history_5m',
    start_offset => INTERVAL '2 days', end_offset => INTERVAL '5 minutes',
    schedule_interval => INTERVAL '5 minutes', if_not_exists => TRUE);
  PERFORM add_continuous_aggregate_policy('entity_history_1h',
    start_offset => INTERVAL '14 days', end_offset => INTERVAL '1 hour',
    schedule_interval => INTERVAL '1 hour', if_not_exists => TRUE);
  PERFORM add_retention_policy('entity_history', INTERVAL '365 days', if_not_exists => TRUE);
END
$migration$;
