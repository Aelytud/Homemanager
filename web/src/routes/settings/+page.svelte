<script lang="ts">
  import { goto } from '$app/navigation';
  import {
    Button,
    Callout,
    Input,
    PageHeader,
    Status,
    ThemePicker
  } from '@aelytud/kronos-ui';
  import { authApi } from '$lib/api/homemanager.js';
  import { getOverview, getUser, logoutUser } from '$lib/state/home.svelte.js';
  import type { ApiTokenItem } from '$lib/types/homemanager.js';

  const user = $derived(getUser());
  const overview = $derived(getOverview());

  let tokens = $state<ApiTokenItem[]>([]);
  let newTokenName = $state('');
  let revealedToken = $state<string | null>(null);
  let oidcEnabled = $state(false);
  let oidcProvider = $state('authentik');

  $effect(() => {
    void (async () => {
      try {
        const [tokRes, oidc] = await Promise.all([
          authApi.listTokens(),
          authApi.getOidcConfig()
        ]);
        tokens = tokRes.tokens;
        oidcEnabled = oidc.enabled;
        oidcProvider = oidc.provider_name || 'authentik';
      } catch {
        // ignore unauthenticated/offline settings metadata errors
      }
    })();
  });

  async function handleCreateToken(): Promise<void> {
    if (!newTokenName.trim()) return;
    const res = await authApi.createToken(newTokenName.trim());
    revealedToken = res.token;
    newTokenName = '';
    tokens = [res.record, ...tokens];
  }

  async function handleDeleteToken(id: string): Promise<void> {
    await authApi.deleteToken(id);
    tokens = tokens.filter((t) => t.id !== id);
  }

  async function handleLogout(): Promise<void> {
    await logoutUser();
    await goto('/login');
  }
</script>

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'System' }]}
    title="Settings"
    description="Appearance, storage backend, API tokens, and OIDC identity."
  />

  <div class="h-settings-body">
    <section class="h-settings-row">
      <div>
        <h2 class="u-section-title">Appearance</h2>
        <p class="u-page-desc">Six Kronos themes stored locally across views.</p>
      </div>
      <div style="max-width: 640px">
        <ThemePicker />
      </div>
    </section>

    <section class="h-settings-row">
      <div>
        <h2 class="u-section-title">Storage &amp; Identity</h2>
        <p class="u-page-desc">Active database backend and OIDC/authentik status.</p>
      </div>
      <div class="h-settings-fields">
        <dl class="u-kv">
          <dt>Signed in as</dt>
          <dd class="is-mono">{user?.username || 'admin'}</dd>
          <dt>Storage backend</dt>
          <dd class="is-mono">{overview?.summary.storage || 'memory'}</dd>
          <dt>OIDC / {oidcProvider}</dt>
          <dd>{oidcEnabled ? 'Enabled' : 'Disabled in homemanager.yaml'}</dd>
        </dl>
      </div>
    </section>

    <section class="h-settings-row">
      <div>
        <h2 class="u-section-title">API tokens</h2>
        <p class="u-page-desc">Long-lived Bearer tokens for scripts and integrations.</p>
      </div>
      <div class="h-settings-fields">
        <div style="display: flex; gap: 8px; align-items: flex-end">
          <div style="flex: 1">
            <Input bind:value={newTokenName} label="Token name" placeholder="cli-automation" />
          </div>
          <Button variant="primary" onclick={handleCreateToken}>Create token</Button>
        </div>

        {#if revealedToken}
          <Callout tone="success" word="Created">
            <span class="u-mono">{revealedToken}</span>
          </Callout>
        {/if}

        {#each tokens as t (t.id)}
          <div class="u-card">
            <div class="u-card-row">
              <div>
                <div class="u-card-title">{t.name}</div>
                <div class="u-card-desc u-mono">{t.token_prefix}…</div>
              </div>
              <Button size="sm" variant="danger" onclick={() => void handleDeleteToken(t.id)}>
                Revoke
              </Button>
            </div>
          </div>
        {/each}
      </div>
    </section>
  </div>

  <div class="h-settings-foot">
    <Button variant="danger" onclick={handleLogout}>Sign out</Button>
  </div>
</div>
