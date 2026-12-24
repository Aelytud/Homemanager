<script lang="ts">
  import { page } from '$app/state';
  import {
    Button,
    Callout,
    ConfirmDialog,
    Drawer,
    PageHeader,
    PageLayout,
    Status,
    Table,
    errorMessage,
    pushToast,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { homeApi } from '$lib/api/homemanager.js';
  import ConnectionFields from '$lib/components/ConnectionFields.svelte';
  import { ConnectionForm, INTEGRATIONS, connectionProblem, connectionState } from '$lib/connection.svelte.js';
  import { getBridges, saveBridgeConfig } from '$lib/state/home.svelte.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { BridgeConfigItem, BridgeItem } from '$lib/types/homemanager.js';

  type Integration = (typeof INTEGRATIONS)[number];
  const canManage = $derived(session.can('bridges.manage'));
  const canAdd = $derived(canManage && session.can('devices.manage'));
  const bridges = $derived(getBridges());
  const used = $derived(bridges.filter((b) => b.enabled));
  const available = $derived(INTEGRATIONS.filter((i) => bridges.some((b) => b.id === i.id && !b.enabled)));
  const nameOf = (b: BridgeItem): string => INTEGRATIONS.find((i) => i.id === b.id)?.name ?? b.name;

  const usedColumns = $derived<TableColumn<BridgeItem>[]>([
    { key: 'name', label: 'Integration', text: nameOf },
    { key: 'status', label: 'State', width: '32%', render: stateCell },
    { key: 'deviceCount', label: 'Devices', num: true, text: (b) => b.deviceCount },
    ...(canManage ? [{ key: 'actions', label: '', num: true, render: usedActions }] : [])
  ]);
  const availableColumns = $derived<TableColumn<Integration>[]>([
    { key: 'name', label: 'Integration' },
    { key: 'what', label: 'For', width: '60%' },
    ...(canAdd ? [{ key: 'actions', label: '', num: true, render: availableActions }] : [])
  ]);

  let configs = $state<BridgeConfigItem[]>([]);
  let loaded = $state(false);
  async function loadConfigs(): Promise<void> {
    try {
      configs = (await homeApi.listBridgeConfigs()).configs;
      loaded = true;
    } catch (err) {
      pushToast({ title: 'Could not load the connections', description: errorMessage(err), tone: 'danger' });
    }
  }
  $effect(() => {
    if (canManage) void loadConfigs();
  });

  const form = new ConnectionForm();
  let editing = $state<BridgeItem | null>(null);
  let removing = $state<BridgeItem | null>(null);
  let saving = $state(false);

  function edit(b: BridgeItem): void {
    form.load(b, configs.find((c) => c.id === b.id));
    editing = b;
  }
  // `?configure=<id>` opens that integration straight away.
  let handled = false;
  $effect(() => {
    const b = bridges.find((x) => x.id === page.url.searchParams.get('configure'));
    if (!b || handled || !loaded) return;
    handled = true;
    edit(b);
  });

  async function save(b: BridgeItem, enabled: boolean): Promise<void> {
    saving = true;
    try {
      if (!enabled) form.load(b, configs.find((c) => c.id === b.id));
      form.enabled = enabled;
      await saveBridgeConfig(b.id, form.body());
      await loadConfigs();
      editing = null;
      removing = null;
      pushToast({ title: enabled ? `${nameOf(b)} saved` : `${nameOf(b)} removed`, tone: 'success' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      saving = false;
    }
  }
</script>

{#snippet stateCell(b: BridgeItem)}
  {@const s = connectionState(b)}
  <span class="hm-cell"><Status tone={s.tone}>{s.word}</Status>{#if s.tone === 'danger'}<small>{connectionProblem(b)}</small>{/if}</span>
{/snippet}
{#snippet usedActions(b: BridgeItem)}
  <span class="acts">
  {#if canAdd && b.id !== 'nut' && b.status === 'online'}<Button size="sm" variant="secondary" icon="plus" href={`/devices/add?kind=${b.id}`}>Add device</Button>{/if}
  <Button size="sm" variant="ghost" disabled={!loaded} onclick={() => edit(b)}>Settings</Button>
  <Button size="sm" variant="ghost" disabled={!loaded} onclick={() => (removing = b)}>Remove</Button>
  </span>
{/snippet}
{#snippet availableActions(i: Integration)}
  <Button size="sm" variant="secondary" icon="plus" href={`/devices/add?kind=${i.id}`}>Add</Button>
{/snippet}

<PageLayout>
  {#snippet header()}
    <PageHeader breadcrumbs={[{ label: 'Control' }]} title="Integrations" description="The services and antennas Homemanager gets its devices from." />
  {/snippet}

  {#if !session.can('bridges.read')}
    <Callout tone="info" word="Not allowed">Only people who may see connections can open this page.</Callout>
  {:else}
    <section class="in">
      <h2>In use</h2>
      <Table columns={usedColumns} rows={used} rowKey={(b) => b.id}>
        {#snippet empty()}Nothing yet. Add the first one below.{/snippet}
      </Table>
    </section>
    {#if available.length}
      <section class="in">
        <h2>Available</h2>
        <Table columns={availableColumns} rows={available} rowKey={(i) => i.id} />
      </section>
    {/if}
  {/if}
</PageLayout>

<Drawer open={editing !== null} size={editing?.id === 'esphome' ? 'lg' : 'md'} title={editing ? nameOf(editing) : 'Integration'} onclose={() => (editing = null)}>
  <ConnectionFields {form} />
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (editing = null)}>Cancel</Button>
    <Button variant="primary" loading={saving} disabled={!form.complete} onclick={() => editing && void save(editing, true)}>Save</Button>
  {/snippet}
</Drawer>

<ConfirmDialog
  open={removing !== null}
  title={`Remove ${removing ? nameOf(removing) : ''}`}
  description="Homemanager stops reading it and its devices no longer update. The settings are kept, so you can add it again."
  confirmLabel="Remove"
  tone="danger"
  loading={saving}
  onconfirm={() => removing && void save(removing, false)}
  onclose={() => (removing = null)}
/>

<style>
  .in + .in { margin-top: var(--space-10, 40px); }
  .acts { display: inline-flex; gap: var(--space-1); }
  .in h2 { margin: 0 0 var(--space-3); font-size: 16px; line-height: 24px; font-weight: 600; }
</style>
