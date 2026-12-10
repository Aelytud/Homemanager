-- Granular RBAC groups, per-user customizable dashboards, and solar/home energy telemetry.

CREATE TABLE IF NOT EXISTS permission_groups (
    name            TEXT PRIMARY KEY,
    description     TEXT NOT NULL DEFAULT '',
    permissions     TEXT[] NOT NULL DEFAULT '{}',
    builtin         BOOLEAN NOT NULL DEFAULT FALSE,
    auto_discovered BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS dashboard_layouts (
    subject      TEXT NOT NULL,
    dashboard_id TEXT NOT NULL,
    layout       JSONB NOT NULL,
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (subject, dashboard_id)
);

CREATE TABLE IF NOT EXISTS energy_samples (
    recorded_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    solar_w             DOUBLE PRECISION NOT NULL DEFAULT 0,
    home_w              DOUBLE PRECISION NOT NULL DEFAULT 0,
    grid_import_w       DOUBLE PRECISION NOT NULL DEFAULT 0,
    grid_export_w       DOUBLE PRECISION NOT NULL DEFAULT 0,
    battery_charge_w    DOUBLE PRECISION NOT NULL DEFAULT 0,
    battery_discharge_w DOUBLE PRECISION NOT NULL DEFAULT 0,
    battery_soc_pct     DOUBLE PRECISION
);

CREATE INDEX IF NOT EXISTS energy_samples_recorded_at_idx
    ON energy_samples (recorded_at DESC);
