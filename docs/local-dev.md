# Local Development

## Prerequisites

- Rust 1.95+ (edition 2024)
- Node.js 24+ and npm
- Optional: Docker / TimescaleDB / Mosquitto (`deploy/docker-compose.yml`)

## Backend

```bash
# Run with in-memory demo telemetry (no external database needed)
cargo run --bin halcyon -- serve --config-dir ./config

# Validate YAML bundle
cargo run --bin halcyon -- validate-config --config-dir ./config

# Export JSON Schema
cargo run --bin halcyon -- schema --output docs/halcyon.schema.json
```

Environment overrides:
- `HALCYON_CONFIG_DIR`: Path to YAML config directory (default `./config`)
- `HALCYON_HOST` / `HALCYON_PORT`: Override server bind address/port (default `0.0.0.0:8123`)
- `DATABASE_URL`: PostgreSQL/TimescaleDB connection URL
- `HALCYON_JWT_SECRET` / `HALCYON_SESSION_SECRET`: Signing & cookie AEAD key
- `HALCYON_LOG_FORMAT`: `pretty` (default) or `json`

## Frontend

```bash
cd web
npm install
npm run dev
```

`nuxt.config.ts` proxies `/api` requests (including `/api/v1/ws`) to `http://127.0.0.1:8123`. Set `NUXT_API_PROXY_TARGET` at runtime in production deployments.
