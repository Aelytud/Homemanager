<script lang="ts">
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import {
    AccessManager,
    Badge,
    Button,
    Callout,
    Card,
    ConfirmDialog,
    CopyValue,
    Dialog,
    EmptyState,
    Input,
    KeyValue,
    PageHeader,
    Section,
    SettingRow,
    Status,
    SubNav,
    Table,
    errorMessage,
    pushToast,
    type SubNavItem,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import { tokensApi } from '$lib/api/homemanager.js';
  import { session } from '$lib/state/session.svelte.js';
  import {
    getAreas,
    getBridges,
    getOverview,
    removeArea,
    saveArea,
    startPairing
  } from '$lib/state/home.svelte.js';
  import type { ApiTokenItem, AreaItem, BridgeItem } from '$lib/types/homemanager.js';

  const initialTab = $derived(page.url.searchParams.get('tab') ?? 'general');
  let tab = $state('general');
  $effect(() => {
    tab = initialTab;
  });

  const areas = $derived(getAreas());
  const bridges = $derived(getBridges());
  const overview = $derived(getOverview());
  const canManageAreas = $derived(session.can('devices.manage') || session.can('automations.write'));
  const canManageBridges = $derived(session.can('bridges.manage'));
  const canTokens = $derived(session.can('tokens.manage'));

  const subNavItems = $derived.by<SubNavItem[]>(() => {
    const items: SubNavItem[] = [
      { id: 'general', label: 'Rooms & General', icon: 'home', count: areas.length }
    ];
    if (session.can('bridges.read')) {
      items.push({ id: 'integrations', label: 'Integrations', icon: 'plug', count: bridges.length });
    }
    if (canTokens) {
      items.push({ id: 'tokens', label: 'API tokens', icon: 'key' });
    }
    if (session.canViewAccess) {
      items.push({ id: 'access', label: 'Access & Groups', icon: 'shield' });
    }
    return items;
  });

  function switchTab(next: string): void {
    tab = next;
    void goto(`/settings?tab=${encodeURIComponent(next)}`, { replaceState: true, noScroll: true });
  }

  // Structured Area/Room CRUD
  let areaDialogOpen = $state(false);
  let areaIsNew = $state(true);
  let draftArea = $state<AreaItem>({ id: '', name: '', floor: 'ground', icon: 'home' });
  let savingArea = $state(false);
  let deleteAreaTarget = $state<AreaItem | null>(null);

  function openNewArea(): void {
    areaIsNew = true;
    draftArea = { id: '', name: '', floor: 'ground', icon: 'home' };
    areaDialogOpen = true;
  }

  function openEditArea(item: AreaItem): void {
    areaIsNew = false;
    draftArea = { ...item };
    areaDialogOpen = true;
  }

  async function submitArea(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    savingArea = true;
    try {
      await saveArea(draftArea, areaIsNew);
      areaDialogOpen = false;
      pushToast({ title: areaIsNew ? 'Room added' : 'Room updated', tone: 'success' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingArea = false;
    }
  }

  // Bridge pairing state
  let pairingBridge = $state<string | null>(null);

  async function pair(b: BridgeItem): Promise<void> {
    pairingBridge = b.id;
    try {
      const res = await startPairing(b.id);
      pushToast({ title: res.message, tone: 'info' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      pairingBridge = null;
    }
  }

  // API tokens
  let tokens = $state<ApiTokenItem[]>([]);
  let tokenName = $state('');
  let createdPlaintext = $state<string | null>(null);
  let creatingToken = $state(false);

  async function loadTokens(): Promise<void> {
    if (!canTokens) return;
    const res = await tokensApi.list();
    tokens = res.tokens;
  }

  $effect(() => {
    if (tab === 'tokens' && canTokens) {
      void loadTokens();
    }
  });

  async function createToken(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!tokenName.trim()) return;
    creatingToken = true;
    try {
      const res = await tokensApi.create(tokenName.trim());
      createdPlaintext = res.token;
      tokens = [res.record, ...tokens];
      tokenName = '';
      pushToast({ title: 'API token created', tone: 'success' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      creatingToken = false;
    }
  }

  async function revokeToken(id: string): Promise<void> {
    await tokensApi.revoke(id);
    tokens = tokens.filter((t) => t.id !== id);
    pushToast({ title: 'Token revoked', tone: 'info' });
  }

  const tokenColumns: TableColumn<ApiTokenItem>[] = [
    { key: 'name', label: 'Name', text: (r) => r.name },
    { key: 'tokenPrefix', label: 'Prefix', mono: true, text: (r) => r.tokenPrefix },
    { key: 'createdAt', label: 'Created', mono: true, text: (r) => r.createdAt.slice(0, 10) },
    { key: 'lastUsedAt', label: 'Last used', mono: true, text: (r) => r.lastUsedAt?.slice(0, 10) ?? 'Never' }
  ];
</script>

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'System' }]}
    title="Settings"
    description="Manage rooms, protocol integrations, personal API tokens, and Authentik group permissions in one place."
  />

  <div class="h-settings-body">
    <SubNav items={subNavItems} active={tab} onchange={switchTab} />

    {#if tab === 'general'}
      <Section title="Rooms & areas">
        {#snippet aside()}
          {#if canManageAreas}
            <Button size="sm" variant="primary" icon="plus" onclick={openNewArea}>Add room</Button>
          {/if}
        {/snippet}
        {#if areas.length === 0}
          <EmptyState title="No rooms defined" description="Add rooms such as Living room, Kitchen, or Utility rack." />
        {:else}
          <div class="h-room-grid">
            {#each areas as area (area.id)}
              <Card title={area.name} description={`Floor: ${area.floor} · ID: ${area.id}`}>
                {#if canManageAreas}
                  <div style="display: flex; gap: var(--space-2)">
                    <Button size="sm" variant="ghost" icon="pencil" onclick={() => openEditArea(area)}>Edit</Button>
                    <Button size="sm" variant="ghost" icon="trash" onclick={() => (deleteAreaTarget = area)}>Delete</Button>
                  </div>
                {/if}
              </Card>
            {/each}
          </div>
        {/if}
      </Section>

      <Section title="Runtime & storage">
        <SettingRow title="Telemetry backend" description="PostgreSQL & TimescaleDB store for history and energy samples">
          <Badge tone={overview?.summary.storage.includes('postgres') ? 'success' : 'warning'}>
            {overview?.summary.storage ?? 'memory'}
          </Badge>
        </SettingRow>
      </Section>
    {:else if tab === 'integrations'}
      <Section title="Protocol bridges">
        <div class="h-room-grid">
          {#each bridges as bridge (bridge.id)}
            <Card title={bridge.name} description={`${bridge.kind} · ${bridge.endpoint}`}>
              {#snippet aside()}
                <Status tone={bridge.status === 'online' ? 'success' : bridge.status === 'degraded' ? 'warning' : 'info'}>
                  {bridge.status}
                </Status>
              {/snippet}
              <KeyValue
                items={[
                  { label: 'Devices', value: bridge.deviceCount },
                  { label: 'Entities', value: bridge.entityCount },
                  { label: 'Detail', value: bridge.detail }
                ]}
              />
              {#if canManageBridges && bridge.enabled}
                <div style="margin-top: var(--space-3)">
                  <Button
                    size="sm"
                    variant="secondary"
                    loading={pairingBridge === bridge.id}
                    onclick={() => void pair(bridge)}
                  >
                    Start pairing
                  </Button>
                </div>
              {/if}
            </Card>
          {/each}
        </div>
      </Section>
    {:else if tab === 'tokens'}
      <Section title="Personal API tokens">
        <form onsubmit={createToken} style="display: flex; gap: var(--space-2); max-width: 440px; align-items: end">
          <Input label="Token label" bind:value={tokenName} placeholder="home-cli" required />
          <Button type="submit" variant="primary" loading={creatingToken}>Create token</Button>
        </form>

        {#if createdPlaintext}
          <Callout tone="success" word="Copy token now">
            This token will not be shown again:
            <CopyValue value={createdPlaintext} />
          </Callout>
        {/if}

        <Table columns={tokenColumns} rows={tokens}>
          {#snippet rowActions(row)}
            <Button size="sm" variant="ghost" onclick={() => void revokeToken(row.id)}>Revoke</Button>
          {/snippet}
          {#snippet empty()}
            <EmptyState title="No API tokens created" description="Create a token above for scripts or external integrations." />
          {/snippet}
        </Table>
      </Section>
    {:else if tab === 'access'}
      <AccessManager {api} canManage={session.canManageAccess} />
    {/if}
  </div>
</div>

<Dialog bind:open={areaDialogOpen} title={areaIsNew ? 'Add room' : `Edit ${draftArea.name}`}>
  <form onsubmit={submitArea} style="display: flex; flex-direction: column; gap: var(--space-3)">
    <Input label="Room name" bind:value={draftArea.name} required placeholder="Sunroom" />
    <Input label="Floor" bind:value={draftArea.floor} required placeholder="ground" />
    <div style="display: flex; justify-content: flex-end; gap: var(--space-2)">
      <Button type="button" variant="ghost" onclick={() => (areaDialogOpen = false)}>Cancel</Button>
      <Button type="submit" variant="primary" loading={savingArea}>Save</Button>
    </div>
  </form>
</Dialog>

<ConfirmDialog
  open={deleteAreaTarget !== null}
  title="Delete room"
  description={`Remove room "${deleteAreaTarget?.name ?? ''}"?`}
  confirmLabel="Delete"
  tone="danger"
  onconfirm={() => {
    const id = deleteAreaTarget?.id;
    deleteAreaTarget = null;
    if (id) void removeArea(id);
  }}
  onclose={() => (deleteAreaTarget = null)}
/>
