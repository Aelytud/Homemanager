# Homemanager

Self-hosted smart-home control plane: Matter, Zigbee (Zigbee2MQTT), Z-Wave and ESPHome bridges,
YAML automations and scenes, live telemetry with TimescaleDB, and a web console with mesh
topology and a YAML editor.

## Architecture

Built on the [Kronos platform](https://github.com/Aelytud/KronosUI/tree/main/docs/platform):
Rust (axum, tokio, sqlx) with the shared `kronos-*` crates for HTTP, auth (Authentik OIDC,
Authentik proxy outpost, local accounts, API tokens), config and telemetry; SvelteKit SPA with
`@aelytud/kronos-ui`. Details in [docs/architecture.md](docs/architecture.md).

```text
crates/homemanager-core      config, model, home files, registry, automation engine
crates/homemanager-db        state store: memory or PostgreSQL/TimescaleDB
crates/homemanager-bridges   Matter, Zigbee2MQTT, Z-Wave JS, ESPHome, NUT, discovery
crates/homemanager-server    /api/v1 (REST + WebSocket)
crates/homemanager-cli       the `homemanager` binary
migrations/                  PostgreSQL schema
web/                         SvelteKit SPA
deploy/charts/homemanager    Helm chart        deploy/compose   TimescaleDB, MQTT, Zigbee2MQTT, Matter
examples/                    homemanager*.yaml, home/ (areas, automations, scenes)
```

## Protocol support

- **Matter / Thread** (supported): `python-matter-server` over WebSocket.
- **Zigbee & MQTT** (supported): Zigbee2MQTT + Mosquitto, Home Assistant MQTT discovery.
- **Z-Wave** (experimental): Z-Wave JS UI WebSocket, switch command class and value events.
- **ESPHome** (experimental): plaintext native API (Noise encryption not implemented yet).

## Quick start

```bash
cargo run --bin homemanager -- serve --config examples/homemanager.dev.yaml   # memory store
(cd web && npm install && npm run dev)                                        # http://localhost:5173
```

See [docs/development.md](docs/development.md).

## Configuration

`homemanager.yaml` (snake_case, schema in [docs/homemanager.schema.json](docs/homemanager.schema.json))
plus the home files in `home.dir` ([docs/home.schema.json](docs/home.schema.json)); secrets via
`HOMEMANAGER_<SECTION>__<KEY>` environment variables. See [docs/configuration.md](docs/configuration.md).

## Deployment

Helm chart `oci://ghcr.io/aelytud/charts/homemanager`; images `ghcr.io/aelytud/homemanager` and
`ghcr.io/aelytud/homemanager-web`. See [docs/deployment.md](docs/deployment.md).

## Documentation

- [Architecture](docs/architecture.md) – components, storage, auth, HTTP API
- [Configuration](docs/configuration.md) – `homemanager.yaml`, home files, secrets, migration from the old format
- [Deployment](docs/deployment.md) – Helm, database, device infrastructure, Authentik
- [Development](docs/development.md) – local setup, checks

## License

[PolyForm Noncommercial 1.0.0](LICENSE): free to use, not for commercial purposes
