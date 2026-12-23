<script lang="ts">
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import {
    Button,
    Card,
    ConfirmDialog,
    Drawer,
    EmptyState,
    Input,
    KeyValue,
    PageHeader,
    PageLayout,
    Section,
    Select,
    SettingRow,
    Status,
    Switch,
    Tabs,
    errorMessage,
    pushToast,
    type TabItem
  } from '@aelytud/kronos-ui';
  import { homeApi } from '$lib/api/homemanager.js';
  import { session } from '$lib/state/session.svelte.js';
  import {
    getAreas,
    getBridges,
    getOverview,
    removeArea,
    resetBridgeConfig,
    saveArea,
    saveBridgeConfig,
    startPairing
  } from '$lib/state/home.svelte.js';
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
  const overview = $derived(getOverview());
  const canManageAreas = $derived(session.can('devices.manage'));
  const canManageBridges = $derived(session.can('bridges.manage'));

  const subNavItems = $derived.by<TabItem[]>(() => {
    const items: TabItem[] = [
      { value: 'general', label: 'Rooms & General', count: areas.length }
    ];
    if (session.can('bridges.read')) {
      items.push({ value: 'integrations', label: 'Integrations', count: bridges.length });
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

  // Bridge pairing state
  let pairingBridge = $state<string | null>(null);
  let pairDrawerBridge = $state<BridgeItem | null>(null);
  let pairCode = $state('');

  function openPair(b: BridgeItem): void {
    if (b.id === 'matter' || b.id === 'esphome') {
      pairDrawerBridge = b;
      pairCode = '';
      return;
    }
    void runPair(b.id);
  }

  async function runPair(bridgeId: string, code?: string): Promise<void> {
    pairingBridge = bridgeId;
    try {
      const res = await startPairing(bridgeId, { code, durationSec: 120 });
      pairDrawerBridge = null;
      pairCode = '';
      pushToast({ title: res.message, tone: 'info' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      pairingBridge = null;
    }
  }

  // Bridge config management
  interface EspNodeDraft {
    id: string;
    name: string;
    host: string;
    port: string;
    password: string;
    area_id: string;
  }
  let bridgeConfigs = $state<BridgeConfigItem[]>([]);
  let cfgDrawerBridge = $state<BridgeItem | null>(null);
  let cfgEnabled = $state(false);
  let cfgEndpoint = $state('');
  let z2mHost = $state('127.0.0.1');
  let z2mPort = $state('1883');
  let z2mBaseTopic = $state('zigbee2mqtt');
  let z2mHaPrefix = $state('homeassistant');
  let z2mUsername = $state('');
  let z2mPassword = $state('');
  let espNodes = $state<EspNodeDraft[]>([]);
  let nutHost = $state('');
  let nutPort = $state('3493');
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

  // `?configure=<bridge>` (from the setup guide) opens that bridge's settings straight away.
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
    const rec = bridgeConfigs.find((c) => c.id === b.id);
    const cfg = rec?.config ?? {};
    cfgDrawerBridge = b;
    cfgEnabled = rec?.enabled ?? b.enabled;
    cfgEndpoint = rec?.endpoint ?? b.endpoint;
    if (b.id === 'zigbee_mqtt') {
      z2mHost = String(cfg.broker_host ?? '127.0.0.1');
      z2mPort = String(cfg.broker_port ?? 1883);
      z2mBaseTopic = String(cfg.base_topic ?? 'zigbee2mqtt');
      z2mHaPrefix = String(cfg.ha_discovery_prefix ?? 'homeassistant');
      z2mUsername = typeof cfg.username === 'string' ? cfg.username : '';
      z2mPassword = '';
    } else if (b.id === 'nut') {
      nutHost = String(cfg.host ?? '');
      nutPort = String(cfg.port ?? 3493);
    } else if (b.id === 'esphome') {
      const rawNodes = Array.isArray(cfg.nodes) ? (cfg.nodes as Record<string, unknown>[]) : [];
      espNodes = rawNodes.map((n) => ({
        id: String(n.id ?? ''),
        name: String(n.name ?? ''),
        host: String(n.host ?? ''),
        port: String(n.port ?? 6053),
        password: typeof n.password === 'string' ? n.password : '',
        area_id: typeof n.area_id === 'string' ? n.area_id : ''
      }));
    }
  }

  function addEspNode(): void {
    espNodes = [
      ...espNodes,
      { id: '', name: '', host: '', port: '6053', password: '', area_id: '' }
    ];
  }

  async function submitBridgeConfig(): Promise<void> {
    if (!cfgDrawerBridge) return;
    const id = cfgDrawerBridge.id;
    savingCfg = true;
    try {
      let endpoint = cfgEndpoint.trim();
      let config: Record<string, unknown> = {};
      if (id === 'matter' || id === 'zwave') {
        config = { enabled: cfgEnabled, ws_url: endpoint };
      } else if (id === 'zigbee_mqtt') {
        const portNum = Math.max(1, Math.min(65535, Number(z2mPort) || 1883));
        endpoint = `mqtt://${z2mHost.trim()}:${portNum}`;
        config = {
          enabled: cfgEnabled,
          broker_host: z2mHost.trim(),
          broker_port: portNum,
          base_topic: z2mBaseTopic.trim() || 'zigbee2mqtt',
          ha_discovery_prefix: z2mHaPrefix.trim() || 'homeassistant',
          username: z2mUsername.trim() || null,
          password: z2mPassword || null
        };
      } else if (id === 'nut') {
        const port = Math.max(1, Math.min(65535, Number(nutPort) || 3493));
        endpoint = `${nutHost.trim()}:${port}`;
        config = { enabled: cfgEnabled, host: nutHost.trim(), port };
      } else if (id === 'esphome') {
        const nodes = espNodes.map((n) => ({
          id: n.id.trim(),
          name: n.name.trim() || n.id.trim(),
          area_id: n.area_id || null,
          host: n.host.trim(),
          port: Math.max(1, Math.min(65535, Number(n.port) || 6053)),
          password: n.password
        }));
        endpoint = `${nodes.length} node(s)`;
        config = { enabled: cfgEnabled, nodes };
      }
      await saveBridgeConfig(id, { enabled: cfgEnabled, endpoint, config });
      await loadBridgeConfigs();
      cfgDrawerBridge = null;
      pushToast({ title: 'Bridge configuration saved', tone: 'success' });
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
      pushToast({ title: 'Bridge configuration reset to default', tone: 'info' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingCfg = false;
    }
  }
</script>

<PageLayout variant="settings">
  {#snippet header()}
    <PageHeader
      breadcrumbs={[{ label: 'System' }]}
      title="Settings"
      description="Manage rooms and protocol integrations."
    />
  {/snippet}

  <Tabs items={subNavItems} value={tab} onchange={switchTab} />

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
                <div class="h-card-actions">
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
      <SettingRow title="History and energy samples" description="Where Homemanager keeps measurements over time.">
        {#if overview?.summary.storage.includes('postgres')}
          <span class="h-store">PostgreSQL with TimescaleDB</span>
        {:else}
          <span class="h-store is-warn">In memory, lost on restart</span>
        {/if}
      </SettingRow>
    </Section>
  {:else if tab === 'integrations'}
    <Section title="Protocol bridges">
      <div class="h-room-grid">
        {#each bridges as bridge (bridge.id)}
          <Card title={bridge.name} description={bridge.enabled ? bridge.endpoint : 'Not set up'}>
            {#snippet aside()}
              {#if !bridge.enabled}
                <Status>off</Status>
              {:else if bridge.status === 'online'}
                <Status tone="success">connected</Status>
              {:else if bridge.status === 'pairing'}
                <Status tone="info">connecting</Status>
              {:else}
                <Status tone="danger">not connected</Status>
              {/if}
            {/snippet}
            {#if bridge.enabled}
              <KeyValue
                items={[
                  { label: 'Devices', value: bridge.deviceCount },
                  { label: 'Entities', value: bridge.entityCount }
                ]}
              />
              {#if bridge.status !== 'online'}
                <p class="h-bridge-detail">{bridge.detail}</p>
              {/if}
            {/if}
            {#if canManageBridges}
              <div class="h-bridge-actions">
                {#if bridge.enabled && bridge.status === 'online' && bridge.id !== 'nut'}
                  <Button
                    size="sm"
                    variant="secondary"
                    loading={pairingBridge === bridge.id}
                    onclick={() => openPair(bridge)}
                  >
                    Start pairing
                  </Button>
                {/if}
                <Button size="sm" variant="ghost" icon="sliders" onclick={() => openBridgeConfig(bridge)}>
                  Configure
                </Button>
              </div>
            {/if}
          </Card>
        {/each}
      </div>
    </Section>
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
  open={pairDrawerBridge !== null}
  size="md"
  title={`Pair ${pairDrawerBridge?.name ?? 'device'}`}
  description={pairDrawerBridge?.id === 'matter'
    ? 'Enter the Matter QR payload or 11-digit manual pairing code from the device label.'
    : 'Enter the ESPHome node IP address or hostname to register it.'}
  onclose={() => (pairDrawerBridge = null)}
>
  <div class="h-drawer-form">
    <Input
      label={pairDrawerBridge?.id === 'matter' ? 'Pairing code' : 'Host / IP'}
      bind:value={pairCode}
      required
      placeholder={pairDrawerBridge?.id === 'matter' ? '34970112332' : '10.10.20.51'}
    />
  </div>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (pairDrawerBridge = null)}>Cancel</Button>
    <Button
      variant="primary"
      loading={pairingBridge !== null}
      disabled={!pairCode.trim()}
      onclick={() => {
        if (pairDrawerBridge) void runPair(pairDrawerBridge.id, pairCode);
      }}
    >
      Start pairing
    </Button>
  {/snippet}
</Drawer>

<Drawer
  open={cfgDrawerBridge !== null}
  size={cfgDrawerBridge?.id === 'esphome' ? 'lg' : 'md'}
  title={`Configure ${cfgDrawerBridge?.name ?? 'bridge'}`}
  onclose={() => (cfgDrawerBridge = null)}
>
  <div class="h-drawer-form">
    <Switch label="Bridge enabled" bind:checked={cfgEnabled} />

    {#if cfgDrawerBridge?.id === 'matter' || cfgDrawerBridge?.id === 'zwave'}
      <Input
        label="WebSocket URL"
        bind:value={cfgEndpoint}
        required
        placeholder={cfgDrawerBridge.id === 'matter' ? 'ws://127.0.0.1:5580/ws' : 'ws://127.0.0.1:3000'}
      />
    {:else if cfgDrawerBridge?.id === 'zigbee_mqtt'}
      <div class="h-form-grid">
        <Input label="MQTT broker host" bind:value={z2mHost} required placeholder="127.0.0.1" />
        <Input label="MQTT port" type="number" bind:value={z2mPort} required placeholder="1883" />
      </div>
      <div class="h-form-grid">
        <Input label="Zigbee2MQTT base topic" bind:value={z2mBaseTopic} required placeholder="zigbee2mqtt" />
        <Input label="HA discovery prefix" bind:value={z2mHaPrefix} required placeholder="homeassistant" />
      </div>
      <div class="h-form-grid">
        <Input label="MQTT username" optional bind:value={z2mUsername} />
        <Input label="MQTT password" optional type="password" bind:value={z2mPassword} />
      </div>
    {:else if cfgDrawerBridge?.id === 'nut'}
      <div class="h-form-grid">
        <Input label="NUT server" bind:value={nutHost} required placeholder="ups-01.lan.example.com" />
        <Input label="Port" type="number" bind:value={nutPort} required placeholder="3493" />
      </div>
    {:else if cfgDrawerBridge?.id === 'esphome'}
      <div class="h-drawer-head-row">
        <strong class="u-type-label">ESPHome nodes</strong>
        <Button size="sm" variant="ghost" icon="plus" onclick={addEspNode}>Add node</Button>
      </div>
      {#each espNodes as node, idx (idx)}
        <div class="h-rule-row">
          <div class="h-form-grid">
            <Input label="Node ID" bind:value={node.id} required placeholder="living_sensor" />
            <Input label="Name" bind:value={node.name} required placeholder="Living Sensor" />
            <Input label="Host / IP" bind:value={node.host} required placeholder="10.10.20.51" />
            <Input label="Port" type="number" bind:value={node.port} required placeholder="6053" />
            <Select
              label="Room"
              options={[{ value: '', label: 'Unassigned' }, ...areas.map((a) => ({ value: a.id, label: a.name }))]}
              bind:value={node.area_id}
            />
            <Input label="API password" optional type="password" bind:value={node.password} />
          </div>
          <Button
            size="sm"
            variant="ghost"
            icon="trash"
            onclick={() => (espNodes = espNodes.filter((_, i) => i !== idx))}
          />
        </div>
      {/each}
    {/if}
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
  .h-store { font-size: 14px; color: var(--ink); }
  .h-store.is-warn { color: var(--warning); }
  .h-card-actions { display: flex; gap: var(--space-2); }
  .h-bridge-detail { margin: var(--space-3) 0 0; font-size: 13px; line-height: 18px; color: var(--ink-muted); overflow-wrap: anywhere; }
  .h-bridge-actions { margin-top: var(--space-3); display: flex; flex-wrap: wrap; gap: var(--space-2); }
  .h-drawer-form { display: flex; flex-direction: column; gap: var(--space-4); }
  .h-drawer-head-row { display: flex; align-items: center; justify-content: space-between; }
  .h-drawer-foot { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); width: 100%; }
  .h-drawer-foot-end { display: flex; gap: var(--space-2); }
</style>
