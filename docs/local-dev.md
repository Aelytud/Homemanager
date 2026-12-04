# Local Development

## Prerequisites

- Rust 1.95+ (edition 2024)
- Node.js 24+ and npm
- Optional: Docker / TimescaleDB / Mosquitto (`deploy/docker-compose.yml`)

## Backend

```bash
# Run with in-memory demo telemetry (no external database needed)
cargo run --bin homemanager -- serve --config-dir ./config

# Validate YAML bundle
cargo run --bin homemanager -- validate-config --config-dir ./config

# Export JSON Schema
cargo run --bin homemanager -- schema --output docs/homemanager.schema.json
```

Environment overrides:
- `HOMEMANAGER_CONFIG_DIR`: Path to YAML config directory (default `./config`)
- `HOMEMANAGER_HOST` / `HOMEMANAGER_PORT`: Override server bind address/port (default `0.0.0.0:8123`)
- `DATABASE_URL`: PostgreSQL/TimescaleDB connection URL
- `HOMEMANAGER_JWT_SECRET` / `HOMEMANAGER_SESSION_SECRET`: Signing & cookie AEAD key
- `HOMEMANAGER_LOG_FORMAT`: `pretty` (default) or `json`

## Frontend

```bash
cd web
npm install
npm run dev
```

`vite.config.ts` proxies `/api` requests (including `/api/v1/ws`) to `http://127.0.0.1:8123` (`HOMEMANAGER_API_TARGET`).

> **Local KronosUI development:** `web/package.json` references the packed `@aelytud/kronos-ui` tarball in `../../KronosUI/.local-pkgs/` so installs work without symlinks across drives. Run `npm run pack:local` in `KronosUI` after updating Kronos components, or switch to `"^0.1.0"` with `web/.npmrc` once published to your GitLab npm registry.
