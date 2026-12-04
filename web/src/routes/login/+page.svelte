<script lang="ts">
  import { goto } from '$app/navigation';
  import { AsciiField, Button, Input, Status } from '@aelytud/kronos-ui';
  import { authApi } from '$lib/api/homemanager.js';
  import { connectWs, loginUser, refreshAll } from '$lib/state/home.svelte.js';

  let username = $state('admin');
  let password = $state('');
  let errorMsg = $state<string | null>(null);
  let submitting = $state(false);
  let health = $state<{
    instance: string;
    storage: string;
    auth_mode?: string;
    oidc_enabled: boolean;
    oidc_provider: string;
  } | null>(null);
  let oidcConfig = $state<{
    mode?: string;
    allow_dev_hints?: boolean;
    enabled: boolean;
    provider_name: string;
  } | null>(null);

  const protocolCapabilities = [
    { protocol: 'Matter', transport: 'matter-server WS RPC', status: 'Supported' },
    { protocol: 'Zigbee', transport: 'Zigbee2MQTT + HA Discovery', status: 'Supported' },
    { protocol: 'Z-Wave', transport: 'zwave-js-server WS', status: 'Experimental' },
    { protocol: 'ESPHome', transport: 'Native Noise/Plaintext TCP', status: 'Experimental' }
  ];

  $effect(() => {
    void (async () => {
      const [h, o] = await Promise.allSettled([authApi.getHealth(), authApi.getOidcConfig()]);
      if (h.status === 'fulfilled') health = h.value;
      if (o.status === 'fulfilled') oidcConfig = o.value;
    })();
  });

  async function onSubmit(ev: Event): Promise<void> {
    ev.preventDefault();
    errorMsg = null;
    submitting = true;
    try {
      await loginUser(username, password);
      await refreshAll();
      connectWs();
      await goto('/');
    } catch (err) {
      errorMsg =
        err instanceof Error ? err.message : 'Wrong username or password. Try again.';
    } finally {
      submitting = false;
    }
  }
</script>

<div class="h-login-grid">
  <div class="h-login-left">
    <AsciiField />
    <span class="u-wordmark" style="position: relative; z-index: 1">homemanager</span>

    <div class="h-login-form-wrap" style="position: relative; z-index: 1">
      <form class="h-login-form" onsubmit={onSubmit}>
        <h1 class="h-login-title">Sign in</h1>
        <Input
          bind:value={username}
          label="Username"
          autocomplete="username"
          error={errorMsg || undefined}
        />
        <Input
          bind:value={password}
          label="Password"
          type="password"
          placeholder="••••••••••"
          autocomplete="current-password"
        />
        <Button type="submit" variant="primary" block loading={submitting} style="margin-top: 8px">
          Sign in
        </Button>

        {#if health?.oidc_enabled || oidcConfig?.enabled}
          <a
            href="/api/v1/auth/oidc/login"
            class="u-btn u-btn-secondary u-btn-block"
            style="text-decoration: none"
          >
            Sign in with {health?.oidc_provider || oidcConfig?.provider_name || 'OIDC'}
          </a>
        {/if}

        {#if oidcConfig?.allow_dev_hints}
          <p style="margin: 4px 0 0; font-size: 13px; color: var(--ink-muted)">
            Default dev account: <span class="u-mono">admin</span> / <span class="u-mono">homemanager</span>
          </p>
        {:else if oidcConfig?.mode === 'trusted-proxy'}
          <p style="margin: 4px 0 0; font-size: 13px; color: var(--ink-muted)">
            Trusted-proxy SSO active. Authenticate via your Authentik outpost proxy.
          </p>
        {/if}
      </form>
    </div>

    <span style="position: relative; z-index: 1; font-size: 13px; color: var(--ink-muted)">
      homemanager · {health?.storage || 'memory'} store
    </span>
  </div>

  <div class="h-login-right">
    <div class="u-section-head">
      <h2 class="u-section-title">Protocol bridges</h2>
    </div>
    <div class="u-table-wrap">
      <table class="u-table is-dense">
        <thead>
          <tr>
            <th>Protocol</th>
            <th>Transport</th>
            <th>Status</th>
          </tr>
        </thead>
        <tbody>
          {#each protocolCapabilities as p (p.protocol)}
            <tr>
              <td><span class="u-name">{p.protocol}</span></td>
              <td class="is-mono is-muted">{p.transport}</td>
              <td>
                <Status tone={p.status === 'Supported' ? 'success' : 'info'}>
                  {p.status}
                </Status>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    <span class="u-spacer"></span>
    <p style="margin: 0; font-size: 13px; line-height: 18px; color: var(--ink-muted)">
      Unified Rust control plane for smart-home bridges, YAML automations, and live Timescale telemetry.
    </p>
  </div>
</div>
