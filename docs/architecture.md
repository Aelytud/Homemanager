# Architecture

Homemanager is a self-hosted smart-home control plane: one Rust binary (`homemanager`) with the
protocol bridges, the automation engine and the `/api/v1` API, plus a SvelteKit SPA. Platform
concerns (HTTP stack, auth, config loading, telemetry, error format, database pool) come from the
shared Kronos crates; see
[KronosUI/docs/platform](https://github.com/Aelytud/KronosUI/tree/main/docs/platform).

```text
Browser ──► Homemanager Web (SvelteKit SPA, nginx :8080)
   │            │ REST + WebSocket /api/v1/ws (live events)
   └──────────► homemanager serve (axum :8080, admin :9090)
                  ├── kronos-auth: Authentik OIDC, proxy outpost, local accounts, API tokens
                  ├── StateRegistry + EventBus ◄── bridges: Matter, Zigbee2MQTT, Z-Wave JS, ESPHome, simulator
                  ├── AutomationEngine (triggers → conditions → actions)
                  ├── HomeStore: areas.yaml, automations.yaml, scenes.yaml (home.dir, hot reload)
                  └── StateStore: PostgreSQL/TimescaleDB, or memory without database.url
```

## Crates

| Crate | Responsibility |
| --- | --- |
| `homemanager-core` | `Config`, domain model (`Area`, `Device`, `Entity`, `AutomationDef`, `SceneDef`, topology), `HomeStore`, `EventBus`, `StateRegistry`, `AutomationEngine` |
| `homemanager-db` | `StateStore` trait: `MemoryStore` and `PostgresStore` (TimescaleDB when available); `StoreTokenVerifier` for API tokens |
| `homemanager-bridges` | Matter (`python-matter-server` WebSocket), Zigbee2MQTT + Home Assistant discovery, Z-Wave JS (experimental), ESPHome native API (experimental, plaintext only), simulator |
| `homemanager-server` | `/api/v1` routes and WebSocket |
| `homemanager-cli` | `homemanager` binary: `serve`, `validate-config`, `schema`, `home-schema`, `hash-password` |

## Configuration vs. home files

- `homemanager.yaml` is the deployment configuration (ConfigMap in Kubernetes, secrets from the
  environment). It is read once at startup.
- The **home files** in `home.dir` describe the home itself: areas, automations, scenes. They are
  hot-reloaded on change and can be edited in the UI (admins), so `home.dir` must be writable
  (the chart puts it on a PersistentVolume). Missing files are created empty on first start.

## Storage

Without `database.url`, devices, entity history and automation runs live in memory (demo and
development). With PostgreSQL the schema is migrated on startup (`migrations/`); when the
TimescaleDB extension is available `entity_history` becomes a hypertable with compression,
5-minute and hourly continuous aggregates and 365-day retention.

## Authentication and authorization

Sign-in (Authentik OIDC, the Authentik proxy outpost, local accounts from `auth.local.users`, dev
mode) is handled by `kronos-auth`, endpoints under `/api/v1/auth/*`. Every API route requires a
signed-in user. The `admin` role (from `auth.roles`, e.g. `admin: [homemanager-admins]`) is
needed to edit the home files and to start device pairing.

**API tokens** (`Authorization: Bearer kt_…`) are created per user under Settings. Only their
SHA-256 hash is stored, together with the owner's subject and groups at creation time (which
grant the token's roles). A token cannot create further tokens; revoke it to withdraw access.

## HTTP API

JSON is camelCase, errors are RFC 9457 problem+json. Areas, automations and scenes are returned in
the format of their YAML files (snake_case keys such as `entity_id`), since they are the same
documents.

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/api/v1/instance` | Instance name and storage backend |
| GET | `/api/v1/overview?range=1h\|24h\|7d\|30d` | Dashboard: summary, power telemetry, key metrics, uptime, timeline |
| GET | `/api/v1/areas`, `/devices`, `/entities` | Registry contents |
| POST | `/api/v1/entities/{id}/command` | `{ action, params }`, e.g. `turn_on`, `set_brightness` |
| GET | `/api/v1/entities/{id}/history?range=` | History points |
| GET | `/api/v1/automations`, `/automations/runs`, `/scenes` | Automations, recent runs, scenes |
| POST | `/api/v1/automations/{id}/toggle`, `/trigger` | Enable/disable (persisted to `automations.yaml`), run now |
| POST | `/api/v1/scenes/{id}/activate` | Activate a scene |
| GET, PUT | `/api/v1/home/{areas\|automations\|scenes}` | Raw YAML of a home file; PUT (admin) validates, writes atomically, reloads |
| GET | `/api/v1/bridges`, `/topology` | Bridge status, mesh topology |
| POST | `/api/v1/bridges/{id}/pair` | Start pairing (admin): `{ code?, durationSec? }` |
| GET, POST, DELETE | `/api/v1/tokens`, `/tokens/{id}` | Personal API tokens |
| GET (WebSocket) | `/api/v1/ws` | Live events (`state_changed`, `bridge_status`, `log_event`, …); client frames `{ "type": "command", "entityId", "action", "params" }` |
