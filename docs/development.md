# Development

Requirements: the Rust toolchain from `rust-toolchain.toml` (rustup installs it) and Node 24.
Docker is optional (PostgreSQL/TimescaleDB, MQTT, Zigbee2MQTT, Matter server). The Kronos
crates and `@aelytud/kronos-ui` come from the KronosUI release (git tag / release tarball).
Changes to the Kronos platform itself: see KronosUI `docs/platform/delivery.md` (local path
dependencies, never committed).

```bash
cargo run --bin homemanager -- serve --config examples/homemanager.dev.yaml # API :8080, admin :9090
(cd web && npm install && npm run dev)                                      # http://localhost:5173
```

`homemanager.dev.yaml` uses the simulator bridge, the in-memory store and `auth.dev` (every
request is the admin `alex`). The home files come from `examples/home` and edits in the UI are
written there. Optional services:

```bash
docker compose -f deploy/compose/postgres.yaml up -d   # then HOMEMANAGER_DATABASE__URL=postgres://homemanager:homemanager@127.0.0.1:5432/homemanager
docker compose -f deploy/compose/devices.yaml up -d    # Mosquitto, Zigbee2MQTT, Matter server
```

## Checks (same as CI)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --bin homemanager -- schema --output docs/homemanager.schema.json   # commit when changed
cargo run --bin homemanager -- home-schema --output docs/home.schema.json     # commit when changed
(cd web && npm run check && npm run lint:kronos && npm run build)
helm lint --strict deploy/charts/homemanager
```

## Layout

| Path | Content |
| --- | --- |
| `crates/homemanager-core` | `Config`, model, `HomeStore`, registry, event bus, automation engine |
| `crates/homemanager-db` | `StateStore` (memory, PostgreSQL), API token verifier |
| `crates/homemanager-bridges` | Protocol bridges |
| `crates/homemanager-server` | `/api/v1` routes, WebSocket |
| `crates/homemanager-cli` | `homemanager` binary |
| `migrations/` | sqlx migrations (embedded) |
| `examples/` | `homemanager*.yaml`, `home/` |
| `web/` | SvelteKit SPA (`lib/api`, `lib/state`, `lib/types`, `routes/login`) |
| `deploy/compose/` | PostgreSQL/TimescaleDB and device infrastructure for development |
