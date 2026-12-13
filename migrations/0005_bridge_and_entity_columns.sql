-- Persist bridge_id/protocol on devices & entities for startup hydration and add telemetry indexes.

ALTER TABLE devices
  ADD COLUMN IF NOT EXISTS bridge_id TEXT NOT NULL DEFAULT '';

ALTER TABLE entities
  ADD COLUMN IF NOT EXISTS bridge_id TEXT NOT NULL DEFAULT '',
  ADD COLUMN IF NOT EXISTS protocol TEXT NOT NULL DEFAULT 'virtual';

CREATE INDEX IF NOT EXISTS idx_devices_bridge_id ON devices(bridge_id);
CREATE INDEX IF NOT EXISTS idx_entities_bridge_id ON entities(bridge_id);
CREATE INDEX IF NOT EXISTS idx_energy_samples_recorded_at_asc ON energy_samples(recorded_at ASC);
CREATE INDEX IF NOT EXISTS idx_entity_history_recorded_at ON entity_history(recorded_at DESC);
