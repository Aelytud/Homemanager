# Configuration Reference

Homemanager reads four YAML files from `--config-dir`:

- `homemanager.yaml`: Instance identity, HTTP server (`host`, `port`, `cors_origins`), `storage.mode` (`auto`, `postgres`, `memory`), `logging` (`level`, `format`), `auth` (`mode`, `jwt_secret`, `session_ttl_hours`, `cookie_secure`, `admin_groups`, `trusted_proxy`, `oidc`), and `bridges`.
- `areas.yaml`: Home rooms/floors synced to `areas` in PostgreSQL on startup and YAML reload.
- `automations.yaml`: Reactive rules (`triggers`: `state`, `numeric_state`, `time`, `event` with `match:`; `conditions`: `state`, `numeric_state`, `time_range`; `actions`: `call_service`, `activate_scene`, `delay`, `log`).
- `scenes.yaml`: Multi-entity target presets.

The machine-readable JSON Schema is committed at [`docs/homemanager.schema.json`](homemanager.schema.json) and regenerated via `homemanager schema --output docs/homemanager.schema.json`.

Secrets (`jwt_secret`, `bootstrap_admin_password`, `oidc.client_secret`, `trusted_proxy.shared_secret`, bridge passwords) are automatically redacted as `***REDACTED***` when read via `GET /api/v1/config/homemanager` and preserved when writing back redacted YAML via `PUT /api/v1/config/homemanager`.
