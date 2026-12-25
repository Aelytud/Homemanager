# Configuration

Homemanager reads one YAML file, `homemanager.yaml`. The location comes from `--config` or
`HOMEMANAGER_CONFIG` (the Helm chart sets `/etc/homemanager/homemanager.yaml`). The JSON Schema
is [`homemanager.schema.json`](homemanager.schema.json); the home files have their own,
[`home.schema.json`](home.schema.json).

The platform sections `server`, `auth`, `telemetry` and `database`, the environment overrides
(`HOMEMANAGER_<SECTION>__<KEY>`) and the validation rules are shared by every Kronos app:
[KronosUI/docs/platform/configuration.md](https://github.com/Aelytud/KronosUI/blob/main/docs/platform/configuration.md),
[authentication.md](https://github.com/Aelytud/KronosUI/blob/main/docs/platform/authentication.md).

```bash
homemanager validate-config --config examples/homemanager.yaml   # config + home files
homemanager schema --output docs/homemanager.schema.json
homemanager home-schema --output docs/home.schema.json
printf '%s' 'a-password' | homemanager hash-password             # for auth.local.users
```

## Examples

| File | Use |
| --- | --- |
| [`examples/homemanager.yaml`](../examples/homemanager.yaml) | Production: Authentik OIDC, PostgreSQL, Zigbee2MQTT, ESPHome |
| [`examples/homemanager.forward-auth.yaml`](../examples/homemanager.forward-auth.yaml) | Behind the Authentik proxy outpost, local break-glass account, Matter |
| [`examples/homemanager.dev.yaml`](../examples/homemanager.dev.yaml) | Local development: memory store, dev login |
| [`examples/home/`](../examples/home) | Example areas, automations and scenes |

## Secrets (environment only)

| Variable | When |
| --- | --- |
| `HOMEMANAGER_DATABASE__URL` | optional; without it state is kept in memory |
| `HOMEMANAGER_AUTH__SESSION__SECRET` | OIDC or local accounts (≥ 32 chars, `openssl rand -base64 48`) |
| `HOMEMANAGER_AUTH__OIDC__CLIENT_SECRET` | OIDC with a confidential client |
| `HOMEMANAGER_AUTH__FORWARD_AUTH__SHARED_SECRET` | optional, forward-auth defence in depth |
| `HOMEMANAGER_BRIDGES__ZIGBEE_MQTT__PASSWORD` | MQTT broker with authentication |

## Homemanager sections

| Section | Content |
| --- | --- |
| `instance` | `name`, `subtitle` shown in the UI |
| `home` | `dir`: directory with `areas.yaml`, `automations.yaml`, `scenes.yaml` (default `/var/lib/homemanager/home`, must be writable for UI edits) |
| `bridges.matter` | `enabled`, `ws_url` of `python-matter-server` |
| `bridges.zigbee_mqtt` | `enabled`, `broker_host`, `broker_port`, `base_topic`, `ha_discovery_prefix`, `username`, `password` |
| `bridges.zwave` | `enabled`, `ws_url` of Z-Wave JS UI |
| `bridges.esphome` | `enabled`, `nodes[]` (`id`, `name`, `area_id`, `host`, `port`, `password`, `encryption_key`) |
| `bridges.discovery` | `enabled`, `automatic` (both default `true`), `networks[]`, `exclude[]`, `hosts[]`: finds brokers, servers, UPS and ESPHome boards by itself, see [Finding devices](#finding-devices) |
| `ai` | `provider` (`none`, `anthropic`, `ollama`), `model`, `base_url` (Ollama), `api_key`: proposes dashboards on request. `anthropic` sends the names of rooms, devices, scenes and automations to Anthropic and uses `claude-opus-5-6` unless `model` is set (needs 30-day data retention); with `ollama` everything stays in the network. Without it, built-in rules do the layout. Set the key via `HOMEMANAGER_AI__API_KEY` |
| `bridges.nut` | `enabled`, `host`, `port`, `poll_secs`: reads every UPS of a NUT server; the energy view shows it as a backup battery |

## Finding devices

Homemanager searches the network after a start and then every few hours. What it finds is listed
under Devices with **Add** and **Ignore**. No network has to be configured: the networks of the home
follow from the interfaces and the gateway of the server, the Kubernetes node (`NODE_IP`, set by the
chart), the addresses of connected devices, the browsers of signed-in people and neighbouring `/24`
networks whose gateway answers. mDNS and SSDP are used where they reach the server.

- Only private addresses are asked, never public ones. Pod and service networks are left out.
- The number of addresses and the rate are limited. The requests only read, no password is tried.
- The address of a browser counts through a proxy only when `server.trusted_proxies` covers it.
- `networks` adds private networks (`/22` at most), `exclude` keeps away from networks or addresses
  of any size, `hosts` adds names. `automatic: false` searches only `networks` and `hosts`.

The same settings, and the networks searched with the reason for each, are in the app under
Integrations, Network search.

A connection that fails is tried again after 5 seconds, then less and less often, up to every
5 minutes. Only changes are logged. Integrations shows what is wrong, with Try again and Turn off.

## Migrating from the pre-Kronos format

The old configuration directory (`--config-dir`, `HOMEMANAGER_CONFIG_DIR`) held
`homemanager.yaml` plus the home files. Now `homemanager.yaml` is passed on its own and the home
files live in `home.dir`.

| Old | New |
| --- | --- |
| `--config-dir ./config` | `--config homemanager.yaml` + `home.dir` |
| `server.host`, `server.port` (8123), `HOMEMANAGER_HOST/PORT` | `server.bind` (default `0.0.0.0:8080`) |
| `server.cors_origins` | removed (UI and API share one origin) |
| `logging.level`, `logging.format`, `HOMEMANAGER_LOG_FORMAT` | `telemetry.log_level`, `telemetry.log_format` |
| `storage.mode: auto\|postgres\|memory`, `DATABASE_URL` | `HOMEMANAGER_DATABASE__URL` set → PostgreSQL (fails fast if unreachable), unset → memory |
| `auth.mode: local\|oidc\|trusted-proxy\|dev` | `auth.local.enabled` / `auth.oidc.enabled` / `auth.forward_auth.enabled` / `auth.dev.enabled` |
| `auth.bootstrap_admin_*` (default password!) | `auth.local.users` with an argon2id hash from `homemanager hash-password` |
| `auth.jwt_secret`, `HOMEMANAGER_JWT_SECRET`, `HOMEMANAGER_SESSION_SECRET` | `HOMEMANAGER_AUTH__SESSION__SECRET` |
| `auth.session_ttl_hours`, `auth.cookie_secure` | `auth.session.*` |
| `auth.admin_groups` | `auth.roles: { admin: [...] }` |
| `auth.trusted_proxy.cidrs`, `.shared_secret`, `.*_header` | `auth.forward_auth.trusted_proxies`, `HOMEMANAGER_AUTH__FORWARD_AUTH__SHARED_SECRET`, `auth.forward_auth.headers` |
| `auth.oidc.provider_name`, `.redirect_uri` | `auth.oidc.display_name`; redirect derived from `server.public_url` |
| `/api/v1/auth/tokens` (`hlc_…`) | `/api/v1/tokens` (`kt_…`); old tokens are dropped by migration `0003`, create new ones |
| `/api/v1/config/{name}` (incl. `homemanager`) | `/api/v1/home/{areas\|automations\|scenes}`; `homemanager.yaml` is no longer editable via the API |
| `/api/v1/health` | `/api/v1/instance` (authenticated); `/healthz`, `/readyz`, `/metrics` on the admin port :9090 |
| snake_case JSON | camelCase JSON (home documents keep their file format) |
