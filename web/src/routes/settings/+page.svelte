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
    Select,
    SettingRow,
    Status,
    Switch,
    Tabs,
    Table,
    errorMessage,
    pushToast,
    type TabItem,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import { homeApi, tokensApi } from '$lib/api/homemanager.js';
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
  import type { ApiTokenItem, AreaItem, BridgeConfigItem, BridgeItem } from '$lib/types/homemanager.js';

  const initialTab = $derived(page.url.searchParams.get('tab') ?? 'general');
  let tab = $state('general');
  $effect(() => {
    tab = initialTab;
  });

  const areas = $derived(getAreas());
  const bridges = $derived(getBridges());
  const overview = $derived(getOverview());
  const canManageAreas = $derived(session.can('devices.manage'));
  const canManageBridges = $derived(session.can('bridges.manage'));
  const canTokens = $derived(session.can('tokens.manage'));

  const subNavItems = $derived.by<TabItem[]>(() => {
    const items: TabItem[] = [
      { value: 'general', label: 'Rooms & General', count: areas.length }
    ];
    if (session.can('bridges.read')) {
      items.push({ value: 'integrations', label: 'Integrations', count: bridges.length });
    }
    if (canTokens) {
      items.push({ value: 'tokens', label: 'API tokens' });
    }
    if (session.canViewAccess) {
      items.push({ value: 'access', label: 'Access & Groups' });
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
  let pairDialogBridge = $state<BridgeItem | null>(null);
  let pairCode = $state('');

  function openPair(b: BridgeItem): void {
    if (b.id === 'matter' || b.id === 'esphome') {
      pairDialogBridge = b;
      pairCode = '';
      return;
    }
    void runPair(b.id);
  }

  async function runPair(bridgeId: string, code?: string): Promise<void> {
    pairingBridge = bridgeId;
    try {
      const res = await startPairing(bridgeId, { code, durationSec: 120 });
      pairDialogBridge = null;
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
  let cfgDialogBridge = $state<BridgeItem | null>(null);
  let cfgEnabled = $state(false);
  let cfgEndpoint = $state('');
  let z2mHost = $state('127.0.0.1');
  let z2mPort = $state('1883');
  let z2mBaseTopic = $state('zigbee2mqtt');
  let z2mHaPrefix = $state('homeassistant');
  let z2mUsername = $state('');
  let z2mPassword = $state('');
  let espNodes = $state<EspNodeDraft[]>([]);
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
    cfgDialogBridge = b;
    cfgEnabled = rec?.enabled ?? b.enabled;
    cfgEndpoint = rec?.endpoint ?? b.endpoint;
    if (b.id === 'zigbee_mqtt') {
      z2mHost = String(cfg.broker_host ?? '127.0.0.1');
      z2mPort = String(cfg.broker_port ?? 1883);
      z2mBaseTopic = String(cfg.base_topic ?? 'zigbee2mqtt');
      z2mHaPrefix = String(cfg.ha_discovery_prefix ?? 'homeassistant');
      z2mUsername = typeof cfg.username === 'string' ? cfg.username : '';
      z2mPassword = '';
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

  async function submitBridgeConfig(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!cfgDialogBridge) return;
    const id = cfgDialogBridge.id;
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
      cfgDialogBridge = null;
      pushToast({ title: 'Bridge configuration saved', tone: 'success' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingCfg = false;
    }
  }

  async function resetCfg(): Promise<void> {
    if (!cfgDialogBridge) return;
    const id = cfgDialogBridge.id;
    savingCfg = true;
    try {
      await resetBridgeConfig(id);
      await loadBridgeConfigs();
      cfgDialogBridge = null;
      pushToast({ title: 'Bridge configuration reset to default', tone: 'info' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingCfg = false;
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
              {#if canManageBridges}
                <div style="margin-top: var(--space-3); display: flex; flex-wrap: wrap; gap: var(--space-2)">
                  {#if bridge.enabled}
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

<Dialog
  open={pairDialogBridge !== null}
  title={`Pair ${pairDialogBridge?.name ?? 'device'}`}
  description={pairDialogBridge?.id === 'matter'
    ? 'Enter the Matter QR payload or 11-digit manual pairing code from the device label.'
    : 'Enter the ESPHome node IP address or hostname to register it.'}
  onclose={() => (pairDialogBridge = null)}
>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      if (pairDialogBridge) void runPair(pairDialogBridge.id, pairCode);
    }}
    style="display: flex; flex-direction: column; gap: var(--space-3)"
  >
    <Input
      label={pairDialogBridge?.id === 'matter' ? 'Pairing code' : 'Host / IP'}
      bind:value={pairCode}
      required
      placeholder={pairDialogBridge?.id === 'matter' ? '34970112332' : '10.10.20.51'}
    />
    <div style="display: flex; justify-content: flex-end; gap: var(--space-2)">
      <Button type="button" variant="ghost" onclick={() => (pairDialogBridge = null)}>Cancel</Button>
      <Button type="submit" variant="primary" loading={pairingBridge !== null} disabled={!pairCode.trim()}>
        Start pairing
      </Button>
    </div>
  </form>
</Dialog>

<Dialog
  open={cfgDialogBridge !== null}
  title={`Configure ${cfgDialogBridge?.name ?? 'bridge'}`}
  maxWidth={cfgDialogBridge?.id === 'esphome' ? '720px' : '520px'}
  onclose={() => (cfgDialogBridge = null)}
>
  <form onsubmit={submitBridgeConfig} style="display: flex; flex-direction: column; gap: var(--space-3)">
    <Switch label="Bridge enabled" bind:checked={cfgEnabled} />

    {#if cfgDialogBridge?.id === 'matter' || cfgDialogBridge?.id === 'zwave'}
      <Input
        label="WebSocket URL"
        bind:value={cfgEndpoint}
        required
        placeholder={cfgDialogBridge.id === 'matter' ? 'ws://127.0.0.1:5580/ws' : 'ws://127.0.0.1:3000'}
      />
    {:else if cfgDialogBridge?.id === 'zigbee_mqtt'}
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
    {:else if cfgDialogBridge?.id === 'esphome'}
      <div style="display: flex; align-items: center; justify-content: space-between">
        <strong style="font-size: 13px">ESPHome nodes</strong>
        <Button type="button" size="sm" variant="ghost" icon="plus" onclick={addEspNode}>Add node</Button>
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
            type="button"
            size="sm"
            variant="ghost"
            icon="trash"
            onclick={() => (espNodes = espNodes.filter((_, i) => i !== idx))}
          />
        </div>
      {/each}
    {/if}

    <div style="display: flex; justify-content: space-between; gap: var(--space-2); margin-top: var(--space-2)">
      <Button type="button" variant="ghost" loading={savingCfg} onclick={() => void resetCfg()}>Reset to default</Button>
      <div style="display: flex; gap: var(--space-2)">
        <Button type="button" variant="ghost" onclick={() => (cfgDialogBridge = null)}>Cancel</Button>
        <Button type="submit" variant="primary" loading={savingCfg}>Save</Button>
      </div>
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
