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
    errorMessage,
    pushToast
  } from '@aelytud/kronos-ui';
  import { homeApi } from '$lib/api/homemanager.js';
  import ConnectionFields from '$lib/components/ConnectionFields.svelte';
  import { ConnectionForm, INTEGRATIONS, connectionProblem, connectionSince, connectionState } from '$lib/connection.svelte.js';
  import NetworkSearch from '$lib/components/NetworkSearch.svelte';
  import { discovery, type FoundItem } from '$lib/state/discovery.svelte.js';
  import { getBridges, retryBridge, saveBridgeConfig } from '$lib/state/home.svelte.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { BridgeConfigItem, BridgeItem } from '$lib/types/homemanager.js';

  const canManage = $derived(session.can('bridges.manage'));
  const canAdd = $derived(canManage && session.can('devices.manage'));
  const bridges = $derived(getBridges());
  const used = $derived(bridges.filter((b) => b.enabled));
  const available = $derived(INTEGRATIONS.filter((i) => bridges.some((b) => b.id === i.id && !b.enabled)));
  const nameOf = (b: BridgeItem): string => INTEGRATIONS.find((i) => i.id === b.id)?.name ?? b.name;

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
      if (!enabled) form.load(b, configs.find((c) => c.id === b.id), true);
      form.enabled = enabled;
      await saveBridgeConfig(b.id, form.body());
      await loadConfigs();
      editing = null;
      removing = null;
      pushToast({ title: enabled ? `${nameOf(b)} saved` : `${nameOf(b)} is off`, description: enabled ? undefined : 'Its settings are kept.', tone: 'success' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      saving = false;
    }
  }

  const failing = (b: BridgeItem) => connectionState(b).tone === 'danger';
  // The remaining time until the next try counts down.
  let tick = $state(0);
  $effect(() => {
    if (!used.some(failing)) return;
    const t = setInterval(() => (tick += 1), 1000);
    return () => clearInterval(t);
  });
  const sinceText = (b: BridgeItem) => (void tick, connectionSince(b));

  let busy = $state<string | null>(null);
  async function act(b: BridgeItem, what: () => Promise<unknown>): Promise<void> {
    busy = b.id;
    try {
      await what();
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      busy = null;
    }
  }
  /** A server for this integration that was found somewhere else in the network. */
  const elsewhere = (b: BridgeItem): FoundItem | undefined => (failing(b) ? discovery.items.find((f) => f.bridge === b.id && f.needs === 'nothing') : undefined);
  async function use(f: FoundItem): Promise<void> {
    await discovery.add(f.id, {});
    await loadConfigs();
    await discovery.refresh();
  }
</script>

<PageLayout>
  {#snippet header()}
    <PageHeader breadcrumbs={[{ label: 'Control' }]} title="Integrations" description="The services and antennas Homemanager gets its devices from." />
  {/snippet}

  {#if !session.can('bridges.read')}
    <Callout tone="info" word="Not allowed">Only people who may see connections can open this page.</Callout>
  {:else}
    <section class="in">
      <h2>In use</h2>
      <ul class="hm-rows">
        {#each used as b (b.id)}
          {@const s = connectionState(b)}
          {@const other = canManage ? elsewhere(b) : undefined}
          <li>
            <span class="hm-cell">
              <b>{nameOf(b)}</b>
              <small class="in-state"><Status tone={s.tone}>{s.word}</Status>{#if b.deviceCount}<span>{b.deviceCount} {b.deviceCount === 1 ? 'device' : 'devices'}</span>{/if}{#if b.failingSince}<span>{sinceText(b)}</span>{/if}</small>
              {#if failing(b)}<small class="in-why">{connectionProblem(b)}</small>{/if}
              {#if other}<span class="in-other"><span>{other.name} found at {other.host}</span><Button size="sm" variant="secondary" loading={busy === b.id} disabled={busy !== null} onclick={() => void act(b, () => use(other))}>Use it</Button></span>{/if}
            </span>
            {#if canManage}
              <span class="acts">
                {#if canAdd && b.id !== 'nut' && b.status === 'online'}<Button size="sm" variant="secondary" icon="plus" href={`/devices/add?kind=${b.id}`}>Add device</Button>{/if}
                {#if failing(b)}<Button size="sm" variant="ghost" disabled={busy !== null} onclick={() => void act(b, () => retryBridge(b.id))}>Try again</Button>{/if}
                <Button size="sm" variant="ghost" disabled={!loaded} onclick={() => edit(b)}>Settings</Button>
                <!-- Nothing depends on a connection that never stood, so it goes without a question. -->
                <Button size="sm" variant={failing(b) ? 'secondary' : 'ghost'} disabled={!loaded || saving} onclick={() => (failing(b) && b.deviceCount === 0 ? void save(b, false) : (removing = b))}>Turn off</Button>
              </span>
            {/if}
          </li>
        {:else}
          <li><span class="in-none">Nothing connected yet.</span></li>
        {/each}
      </ul>
    </section>
    {#if available.length}
      <section class="in">
        <h2>Available</h2>
        <ul class="hm-rows">
          {#each available as i (i.id)}
            <li><span class="hm-cell"><b>{i.name}</b><small>{i.what}</small></span>{#if canAdd}<Button size="sm" variant="secondary" icon="plus" href={`/devices/add?kind=${i.id}`}>Add</Button>{/if}</li>
          {/each}
        </ul>
      </section>
    {/if}
    <section class="in">
      <h2>Network</h2>
      <NetworkSearch />
    </section>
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
  title={`Turn off ${removing ? nameOf(removing) : ''}?`}
  description="Homemanager stops reading it and its devices no longer update. Its settings and devices are kept, so you can turn it on again."
  confirmLabel="Turn off"
  tone="danger"
  loading={saving}
  onconfirm={() => removing && void save(removing, false)}
  onclose={() => (removing = null)}
/>

<style>
  .in + .in { margin-top: var(--space-10, 40px); }
  .acts { display: inline-flex; gap: var(--space-1); }
  .in-other { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2) var(--space-3); margin-top: var(--space-2); font-size: 13px; }
  .in .in-state { display: flex; flex-wrap: wrap; gap: 0 var(--space-4); }
  .in-why { max-width: 72ch; }
  .in-none { color: var(--ink-muted); }
  .in h2 { margin: 0 0 var(--space-3); font-size: 16px; line-height: 24px; font-weight: 600; }
</style>
