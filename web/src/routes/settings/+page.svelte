<script lang="ts">
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import {
    Button,
    ConfirmDialog,
    Drawer,
    Input,
    PageHeader,
    PageLayout,
    Switch,
    Table,
    Tabs,
    errorMessage,
    pushToast,
    type TabItem,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { homeApi } from '$lib/api/homemanager.js';
  import { session } from '$lib/state/session.svelte.js';
  import {
    getAreas,
    getBridges,
    getDevices,
    getOverview,
    removeArea,
    resetBridgeConfig,
    saveArea,
    saveBridgeConfig
  } from '$lib/state/home.svelte.js';
  import ConnectionFields from '$lib/components/ConnectionFields.svelte';
  import { ConnectionForm, connectionProblem } from '$lib/connection.svelte.js';
  import type { AreaItem, BridgeConfigItem, BridgeItem } from '$lib/types/homemanager.js';

  const initialTab = $derived(page.url.searchParams.get('tab') ?? 'general');
  let tab = $state('general');
  $effect(() => {
    if (initialTab === 'access') {
      void goto('/access', { replaceState: true });
      return;
    }
    if (initialTab === 'tokens') {
      void goto('/tokens', { replaceState: true });
      return;
    }
    tab = initialTab;
  });

  const areas = $derived(getAreas());
  const bridges = $derived(getBridges());
  const devices = $derived(getDevices());
  const persistent = $derived(Boolean(getOverview()?.summary.storage.includes('postgres')));
  const canManageAreas = $derived(session.can('devices.manage'));
  const canManageBridges = $derived(session.can('bridges.manage'));

  const areaColumns = $derived<TableColumn<AreaItem>[]>([
    { key: 'name', label: 'Name', sortable: true },
    { key: 'floor', label: 'Floor', sortable: true },
    { key: 'devices', label: 'Devices', num: true, text: (a) => devices.filter((d) => d.areaId === a.id).length }
  ]);
  const bridgeColumns: TableColumn<BridgeItem>[] = [
    { key: 'name', label: 'Name' },
    { key: 'endpoint', label: 'Address', text: (b) => (b.enabled ? b.endpoint : '') },
    { key: 'status', label: 'State', width: '40%', render: bridgeState },
    { key: 'deviceCount', label: 'Devices', num: true, text: (b) => (b.enabled ? b.deviceCount : '') }
  ];

  const subNavItems = $derived.by<TabItem[]>(() => {
    const items: TabItem[] = [
      { value: 'general', label: 'Rooms' }
    ];
    if (session.can('bridges.read')) {
      items.push({ value: 'integrations', label: 'Connections' });
    }
    return items;
  });

  function switchTab(next: string): void {
    tab = next;
    void goto(`/settings?tab=${encodeURIComponent(next)}`, { replaceState: true, noScroll: true });
  }

  // Structured Area/Room CRUD
  let areaDrawerOpen = $state(false);
  let areaIsNew = $state(true);
  let draftArea = $state<AreaItem>({ id: '', name: '', floor: 'ground', icon: 'home' });
  let savingArea = $state(false);
  let deleteAreaTarget = $state<AreaItem | null>(null);

  function openNewArea(): void {
    areaIsNew = true;
    draftArea = { id: '', name: '', floor: 'ground', icon: 'home' };
    areaDrawerOpen = true;
  }

  function openEditArea(item: AreaItem): void {
    areaIsNew = false;
    draftArea = { ...item };
    areaDrawerOpen = true;
  }

  async function submitArea(): Promise<void> {
    if (!draftArea.name.trim() || !draftArea.floor.trim()) return;
    savingArea = true;
    try {
      await saveArea(draftArea, areaIsNew);
      areaDrawerOpen = false;
      pushToast({ title: areaIsNew ? 'Room added' : 'Room updated', tone: 'success' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingArea = false;
    }
  }

  // Connections
  let bridgeConfigs = $state<BridgeConfigItem[]>([]);
  let cfgDrawerBridge = $state<BridgeItem | null>(null);
  const cfg = new ConnectionForm();
  let savingCfg = $state(false);

  async function loadBridgeConfigs(): Promise<void> {
    if (!session.can('bridges.read')) return;
    try {
      const res = await homeApi.listBridgeConfigs();
      bridgeConfigs = res.configs;
    } catch {
      // Keep existing list on transient error.
    } finally {
      configsLoaded = true;
    }
  }

  // `?configure=<bridge>` (from a link) opens that bridge's settings straight away.
  let configsLoaded = $state(false);
  let configureHandled = false;
  $effect(() => {
    const want = page.url.searchParams.get('configure');
    if (!want || configureHandled || !canManageBridges || !configsLoaded) return;
    const b = bridges.find((x) => x.id === want);
    if (!b) return;
    configureHandled = true;
    openBridgeConfig(b);
  });

  $effect(() => {
    if (tab === 'integrations' && session.can('bridges.read')) {
      void loadBridgeConfigs();
    }
  });

  function openBridgeConfig(b: BridgeItem): void {
    cfg.load(b, bridgeConfigs.find((c) => c.id === b.id));
    cfgDrawerBridge = b;
  }

  async function submitBridgeConfig(): Promise<void> {
    if (!cfgDrawerBridge) return;
    savingCfg = true;
    try {
      await saveBridgeConfig(cfgDrawerBridge.id, cfg.body());
      await loadBridgeConfigs();
      cfgDrawerBridge = null;
      pushToast({ title: 'Connection saved', tone: 'success' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingCfg = false;
    }
  }

  async function resetCfg(): Promise<void> {
    if (!cfgDrawerBridge) return;
    const id = cfgDrawerBridge.id;
    savingCfg = true;
    try {
      await resetBridgeConfig(id);
      await loadBridgeConfigs();
      cfgDrawerBridge = null;
      pushToast({ title: 'Connection reset to its default', tone: 'info' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingCfg = false;
    }
  }
</script>

{#snippet areaActions(area: AreaItem)}
  <Button size="sm" variant="ghost" onclick={() => openEditArea(area)}>Edit</Button>
  <Button size="sm" variant="ghost" onclick={() => (deleteAreaTarget = area)}>Delete</Button>
{/snippet}
{#snippet bridgeState(b: BridgeItem)}
  {#if !b.enabled}<span class="st-off">Off</span>{:else if b.status === 'online'}Connected{:else if b.status === 'pairing'}Connecting{:else}<span class="hm-cell"><span class="st-bad">Not connected</span><small>{connectionProblem(b)}</small></span>{/if}
{/snippet}
{#snippet bridgeActions(b: BridgeItem)}
  <Button size="sm" variant="ghost" onclick={() => openBridgeConfig(b)}>{b.enabled ? 'Change' : 'Set up'}</Button>
{/snippet}

<PageLayout>
  {#snippet header()}
    <PageHeader breadcrumbs={[{ label: 'System' }]} title="Settings" />
  {/snippet}

  <Tabs items={subNavItems} value={tab} onchange={switchTab} />

  {#if tab === 'general'}
    <section class="st">
      <header>
        <h2>Rooms</h2>
        {#if canManageAreas}<Button size="sm" variant="secondary" icon="plus" onclick={openNewArea}>Add room</Button>{/if}
      </header>
      <Table columns={areaColumns} rows={areas} rowKey={(a) => a.id} rowActions={canManageAreas ? areaActions : undefined}>
        {#snippet empty()}No rooms yet. Devices are grouped by the room they are in.{/snippet}
      </Table>
    </section>

    <section class="st">
      <header><h2>Storage</h2></header>
      <ul class="hm-list">
        <li><b>Measurements and history</b><span class:st-warn={!persistent}>{persistent ? 'PostgreSQL with TimescaleDB' : 'In memory, lost on restart'}</span></li>
      </ul>
    </section>
  {:else if tab === 'integrations'}
    <section class="st">
      <header>
        <h2>Connections</h2>
        {#if canManageBridges}<Button size="sm" variant="secondary" icon="plus" href="/devices/add">Add device</Button>{/if}
      </header>
      <Table columns={bridgeColumns} rows={bridges} rowKey={(b) => b.id} rowActions={canManageBridges ? bridgeActions : undefined} />
    </section>
  {/if}
</PageLayout>

<Drawer
  bind:open={areaDrawerOpen}
  size="md"
  title={areaIsNew ? 'Add room' : `Edit ${draftArea.name}`}
  description="Rooms group devices in your home and display tiles."
>
  <div class="h-drawer-form">
    <Input label="Room name" bind:value={draftArea.name} required placeholder="Sunroom" />
    <Input label="Floor" bind:value={draftArea.floor} required placeholder="ground" />
  </div>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (areaDrawerOpen = false)}>Cancel</Button>
    <Button
      variant="primary"
      loading={savingArea}
      disabled={!draftArea.name.trim() || !draftArea.floor.trim()}
      onclick={() => void submitArea()}
    >
      Save
    </Button>
  {/snippet}
</Drawer>

<Drawer
  open={cfgDrawerBridge !== null}
  size={cfgDrawerBridge?.id === 'esphome' ? 'lg' : 'md'}
  title={cfgDrawerBridge?.name ?? 'Connection'}
  onclose={() => (cfgDrawerBridge = null)}
>
  <div class="h-drawer-form">
    <Switch label="Use this connection" bind:checked={cfg.enabled} />
    <ConnectionFields form={cfg} />
  </div>
  {#snippet footer()}
    <div class="h-drawer-foot">
      <Button variant="ghost" loading={savingCfg} onclick={() => void resetCfg()}>Reset to default</Button>
      <div class="h-drawer-foot-end">
        <Button variant="ghost" onclick={() => (cfgDrawerBridge = null)}>Cancel</Button>
        <Button variant="primary" loading={savingCfg} onclick={() => void submitBridgeConfig()}>Save</Button>
      </div>
    </div>
  {/snippet}
</Drawer>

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

<style>
  .st { margin-top: var(--space-6); }
  .st + .st { margin-top: var(--space-10, 40px); }
  .st > header { display: flex; align-items: center; justify-content: space-between; min-height: 32px; margin-bottom: var(--space-3); }
  .st h2 { margin: 0; font-size: 16px; line-height: 24px; font-weight: 600; }
  .st-off { color: var(--ink-muted); }
  .st-bad { color: var(--danger); }
  .st-warn { color: var(--warning); }
  .h-drawer-form { display: flex; flex-direction: column; gap: var(--space-4); }
  .h-drawer-foot { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); width: 100%; }
  .h-drawer-foot-end { display: flex; gap: var(--space-2); }
</style>
