# Homemanager Architecture

Homemanager is a single-binary Rust control plane paired with a Nuxt 4 SPA built on `@aelytud/kronos/nuxt`.

## Crates

- **`homemanager-core`**: Core domain models (`Area`, `Device`, `Entity`, `AutomationDef`, `SceneDef`, `TopologyGraph`), YAML configuration loader + secret redaction/merge helpers, `EventBus` broadcast channel, `StateRegistry`, and the reactive `AutomationEngine`.
- **`homemanager-db`**: `StateStore` trait with `MemoryStore` (zero-dependency demo/fallback mode) and `PostgresStore` (PostgreSQL 17 + TimescaleDB hypertable history + area FK sync).
- **`homemanager-bridges`**: Protocol adapters (`MatterBridge` WS RPC, `ZigbeeMqttBridge` Zigbee2MQTT + HA Discovery, `ZwaveBridge` [experimental], `EsphomeBridge` [experimental], and `SimulatorBridge`).
- **`homemanager-server`**: `homemanager` CLI (`serve`, `validate-config`, `schema`), Axum HTTP/WebSocket API, fail-closed Authentik Trusted Proxy & OIDC PKCE + AEAD state cookies, API bearer tokens (`hlc_*`), Prometheus `/metrics`, `/healthz`, `/readyz`.

## Authentication Modes

1. `local`: Bootstrap administrator account in Postgres/Memory + signed JWT cookie (`homemanager_session`) + optional OIDC SSO.
2. `oidc`: OpenID Connect login with PKCE (`S256`) and AEAD-encrypted `homemanager_oidc_tx` state/nonce cookie; maps `admin_groups` from `userinfo.groups`.
3. `trusted-proxy`: Fail-closed reverse proxy auth verifying `ConnectInfo<SocketAddr>` against `auth.trusted_proxy.cidrs` and optional constant-time shared secret header (`x-homemanager-proxy-secret`), reading `x-authentik-*` headers.
4. `dev`: Local development convenience mode; unauthenticated requests fall back to the bootstrap admin user. Never enable in production.
