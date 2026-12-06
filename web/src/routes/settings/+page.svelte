<script lang="ts">
  import {
    Button,
    Callout,
    Input,
    PageHeader,
    Status,
    ThemePicker,
    errorMessage
  } from '@aelytud/kronos-ui';
  import { tokensApi } from '$lib/api/homemanager.js';
  import { getOverview } from '$lib/state/home.svelte.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { ApiTokenItem } from '$lib/types/homemanager.js';

  const overview = $derived(getOverview());

  let tokens = $state<ApiTokenItem[]>([]);
  let newTokenName = $state('');
  let revealedToken = $state<string | null>(null);
  let tokenError = $state<string | null>(null);

  $effect(() => {
    void tokensApi
      .list()
      .then((res) => (tokens = res.tokens))
      .catch((err: unknown) => (tokenError = errorMessage(err)));
  });

  async function handleCreateToken(): Promise<void> {
    if (!newTokenName.trim()) return;
    tokenError = null;
    try {
      const res = await tokensApi.create(newTokenName.trim());
      revealedToken = res.token;
      newTokenName = '';
      tokens = [res.record, ...tokens];
    } catch (err) {
      tokenError = errorMessage(err);
    }
  }

  async function handleDeleteToken(id: string): Promise<void> {
    await tokensApi.remove(id);
    tokens = tokens.filter((t) => t.id !== id);
  }
</script>

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'System' }]}
    title="Settings"
    description="Appearance, storage backend, identity and API tokens."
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
        <p class="u-page-desc">Active database backend and how you are signed in.</p>
      </div>
      <div class="h-settings-fields">
        <dl class="u-kv">
          <dt>Signed in as</dt>
          <dd class="is-mono">{session.user?.username ?? '–'}</dd>
          <dt>Sign-in method</dt>
          <dd class="is-mono">{session.user?.method ?? '–'}</dd>
          <dt>Roles</dt>
          <dd class="is-mono">{session.user?.roles.join(', ') || 'none'}</dd>
          <dt>Storage backend</dt>
          <dd class="is-mono">{overview?.summary.storage || 'memory'}</dd>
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

        {#if tokenError}
          <Callout tone="danger" word="Error">{tokenError}</Callout>
        {/if}

        {#if revealedToken}
          <Callout tone="success" word="Created">
            Copy it now, it is not shown again: <span class="u-mono">{revealedToken}</span>
          </Callout>
        {/if}

        {#each tokens as t (t.id)}
          <div class="u-card">
            <div class="u-card-row">
              <div>
                <div class="u-card-title">{t.name}</div>
                <div class="u-card-desc u-mono">{t.tokenPrefix}…</div>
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
    {#if session.user && session.user.method !== 'dev'}
      <Button variant="danger" onclick={() => void session.logout()}>Sign out</Button>
    {/if}
  </div>
</div>
