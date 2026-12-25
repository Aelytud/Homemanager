# Deployment

The Helm chart in [`deploy/charts/homemanager`](../deploy/charts/homemanager) follows the shared
Kronos layout ([KronosUI/docs/platform/delivery.md](https://github.com/Aelytud/KronosUI/blob/main/docs/platform/delivery.md)).
Homemanager specifics:

- **One replica, `Recreate` strategy.** The bridges hold the device connections and the home files
  live on a ReadWriteOnce volume.
- **Home files on a PersistentVolume** (`homePersistence`, 1 Gi, kept on uninstall), mounted at
  `/var/lib/homemanager`; `config.home.dir` points to `/var/lib/homemanager/home`. Empty files are
  created on first start; edit them in the UI or copy `examples/home/*` into the volume.
- **Network policy egress** includes the LAN (MQTT broker, Matter/Z-Wave servers, ESPHome nodes).

```bash
kubectl create namespace home
kubectl -n home create secret generic homemanager-env \
  --from-literal=HOMEMANAGER_AUTH__SESSION__SECRET="$(openssl rand -base64 48)" \
  --from-literal=HOMEMANAGER_AUTH__OIDC__CLIENT_SECRET=… \
  --from-literal=HOMEMANAGER_DATABASE__URL=postgres://…   # optional
helm install homemanager oci://ghcr.io/aelytud/charts/homemanager -n home \
  --set secrets.existingSecret=homemanager-env -f values.yaml
```

## Database

Optional. PostgreSQL 17 with TimescaleDB is recommended for long telemetry history
(`timescale/timescaledb-ha` or CloudNativePG with the TimescaleDB image). Migrations run on
startup (`database.run_migrations`); TimescaleDB features are enabled when the extension is
available and preloaded, otherwise a plain table is used.

## Device infrastructure

Devices are found without configuration when the pod can reach the home networks
([Finding devices](configuration.md#finding-devices)). Set `server.trusted_proxies` to the pod range
of the ingress controller, so that the address of the browser counts, and add the pod and service
ranges to `bridges.discovery.exclude` when they are not recognised (Integrations, Network search
lists what is searched).

Mosquitto, Zigbee2MQTT, `python-matter-server` (needs host networking for mDNS/IPv6 multicast) and
Z-Wave JS UI run outside this chart, e.g. on the host with the radio. Point `config.bridges.*` at
them. [`deploy/compose/devices.yaml`](../deploy/compose/devices.yaml) is a starting point.

## Authentik

Generic setup (OIDC provider, proxy outpost):
[KronosUI/docs/platform/authentication.md](https://github.com/Aelytud/KronosUI/blob/main/docs/platform/authentication.md).

- OIDC redirect URI: `https://home.example.com/api/v1/auth/oidc/callback`, scopes `openid profile email groups`.
- Admins: group `homemanager-admins` → `config.auth.roles.admin`.
- Sessions are stateless (encrypted cookie); rotating `HOMEMANAGER_AUTH__SESSION__SECRET` signs everyone out.
