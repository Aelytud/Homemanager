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
     OR COALESCE(current_setting('shared_preload_libraries', true), '') NOT LIKE '%timescaledb%' THEN
    RAISE NOTICE 'TimescaleDB not available: entity_history stays a plain table';
    RETURN;
  END IF;

  IF NOT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'timescaledb') THEN
    CREATE EXTENSION IF NOT EXISTS timescaledb;
  END IF;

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
  PERFORM add_retention_policy('entity_history', INTERVAL '365 days', if_not_exists => TRUE);
END
$migration$;
