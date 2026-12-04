# Authentik SSO Setup

Halcyon integrates with Authentik either directly via **OIDC** or behind an Authentik **Proxy Provider / Outpost**.

## Option A: OIDC (PKCE S256)

1. Create an OAuth2/OpenID Provider in Authentik with redirect URI `https://halcyon.example.com/api/v1/auth/oidc/callback`.
2. Ensure the `groups` claim is mapped in `userinfo` (included in default Authentik `profile`/`groups` scope).
3. Configure `auth` in `halcyon.yaml`:

```yaml
auth:
  mode: oidc
  cookie_secure: true
  admin_groups:
    - halcyon-admins
  oidc:
    enabled: true
    provider_name: authentik
    issuer_url: https://auth.example.com/application/o/halcyon
    client_id: halcyon
    client_secret: <client-secret>
    redirect_uri: https://halcyon.example.com/api/v1/auth/oidc/callback
```

## Option B: Trusted Proxy Outpost

1. Restrict incoming traffic to your reverse proxy / Authentik outpost CIDRs (`auth.trusted_proxy.cidrs`).
2. Configure `auth.mode: trusted-proxy` and set a shared secret header (`x-halcyon-proxy-secret`) injected by the proxy.
3. Forward `X-authentik-username`, `X-authentik-email`, `X-authentik-name`, and `X-authentik-groups`.
