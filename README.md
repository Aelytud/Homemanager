# Homemanager

A lightweight, Kubernetes-ready smart-home control plane built with **Rust** (`axum` + `tokio`), **SvelteKit 2** (`@aelytud/kronos-ui`), declarative **YAML**, and **PostgreSQL + TimescaleDB**.

## Architecture

| Layer | Component | Responsibility |
| --- | --- | --- |
| **Core & Runtime** | `crates/homemanager-core` | Typed state registry, in-memory `EventBus`, YAML hot-reload (`notify`), JSON Schema & secret redaction, reactive `AutomationEngine` |
| **Persistence & Telemetry** | `crates/homemanager-db` | `StateStore` trait with `MemoryStore` fallback and `PostgresStore` (TimescaleDB hypertables + continuous aggregates) |
| **Protocol Bridges** | `crates/homemanager-bridges` | Clients for `python-matter-server`, `Zigbee2MQTT` + HA Discovery, `Z-Wave JS UI` (*experimental*), `ESPHome` (*experimental*), and `simulator` |
| **API & CLI** | `crates/homemanager-server` | Single `homemanager` binary (`serve`, `validate-config`, `schema`), REST + WebSocket (`/api/v1/ws`), `/healthz`, `/readyz`, `/metrics`, fail-closed Trusted Proxy & PKCE OIDC |
| **Web Console** | `web/` | SvelteKit 2 + Svelte 5 static SPA using `@aelytud/kronos-ui` (6 themes, `⌘K` command menu, shortcut help, live telemetry, mesh topology & YAML editor) |

## Official Protocol Integrations

- **Matter / Thread** *(supported)*: Connects to `python-matter-server` over WebSocket RPC.
- **Zigbee & MQTT** *(supported)*: Connects to `Zigbee2MQTT` + `Mosquitto`, parsing `bridge/devices` exposes, `permit_join`, and Home Assistant MQTT Discovery topics.
- **Z-Wave** *(experimental / partial)*: Basic WebSocket integration targeting `zwavejs/zwave-js-ui` (switch command class & value events).
- **ESPHome** *(experimental / partial)*: Minimal plaintext Native API frame client (basic handshake and entity discovery; Noise encryption not yet implemented).

## Quick Start

```bash
# Start backend (uses MemoryStore + SimulatorBridge when DATABASE_URL is unset)
cargo run --bin homemanager -- serve --config-dir ./config

# Validate YAML bundle or export JSON Schema
cargo run --bin homemanager -- validate-config --config-dir ./config
cargo run --bin homemanager -- schema --output docs/homemanager.schema.json

# Start SvelteKit 2 frontend (proxies /api -> 127.0.0.1:8123)
cd web && npm install && npm run dev
```

## Containers & Helm

- Root `Dockerfile` builds the distroless `homemanager` binary; `web/Dockerfile` builds the static SPA container served by `nginx-unprivileged`.
- Production Kubernetes manifests live in [`deploy/charts/homemanager`](deploy/charts/homemanager), supporting Ingress, Gateway API `HTTPRoute`, `NetworkPolicy`, and Prometheus `ServiceMonitor`.
- Local Docker Compose stack lives in [`deploy/docker-compose.yml`](deploy/docker-compose.yml).

## Documentation

- [Architecture](docs/architecture.md)
- [Local Development](docs/local-dev.md)
- [Configuration Reference](docs/config-reference.md)
- [Authentik SSO Setup](docs/authentik-setup.md)
- [YAML JSON Schema](docs/homemanager.schema.json)
