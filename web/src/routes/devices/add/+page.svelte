<script lang="ts">
  /*
   * Adding a device in one place: say what it is, connect its radio or server if that has not
   * happened yet, then find the device, name it and put it in a room. Every step reports what
   * really happens; nothing sends the person to another page in between.
   */
  import { onDestroy, untrack } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { Button, Callout, ChoiceGrid, Icon, Input, Select, Steps, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import ConnectionFields from '$lib/components/ConnectionFields.svelte';
  import { homeApi } from '$lib/api/homemanager.js';
  import { ConnectionForm, INTEGRATIONS, connectionProblem, connectionState, slug, type IntegrationId } from '$lib/connection.svelte.js';
  import { session } from '$lib/state/session.svelte.js';
  import { getAreas, getBridges, getDevices, refreshAll, saveBridgeConfig, startPairing, updateDevice } from '$lib/state/home.svelte.js';
  import type { BridgeConfigItem } from '$lib/types/homemanager.js';

  const kinds = $derived(
    INTEGRATIONS.map((k) => {
      const b = getBridges().find((x) => x.id === k.id);
      return { id: k.id, title: k.name, description: k.what, meta: b?.enabled ? connectionState(b).word : undefined };
    })
  );

  const kind = $derived(INTEGRATIONS.find((k) => k.id === page.url.searchParams.get('kind')) ?? null);
  const kindId = $derived<IntegrationId | ''>(kind?.id ?? '');
  let chosen = $state('');
  $effect(() => {
    if (!chosen && getBridges().length) chosen = getBridges().find((b) => b.id === 'zigbee_mqtt' && b.enabled) ? 'zigbee_mqtt' : '';
  });
  const bridge = $derived(getBridges().find((b) => b.id === kindId));
  const online = $derived(Boolean(bridge?.enabled && bridge.status === 'online'));
  const allowed = $derived(session.can('bridges.manage') && session.can('devices.manage'));

  let configs = $state<BridgeConfigItem[]>([]);
  let loaded = $state(false);
  const form = new ConnectionForm();
  let editing = $state(false);
  let failure = $state<string | null>(null);

  $effect(() => {
    if (!allowed) return;
    void homeApi
      .listBridgeConfigs()
      .then((r) => (configs = r.configs))
      .catch((e: unknown) => (failure = errorMessage(e)))
      .finally(() => (loaded = true));
  });

  // Fresh start for each kind: its saved connection, no old results.
  $effect(() => {
    const id = kindId;
    if (!id || !loaded || !bridge) return;
    if (untrack(() => form.id) === id) return;
    untrack(() => {
      form.load(bridge, configs.find((c) => c.id === id));
      editing = false;
      failure = null;
      stopSearch();
      known = new Set(getDevices().map((d) => d.id));
    });
  });

  // --- Connection -----------------------------------------------------------------------------
  let connecting = $state(false);
  let triedAt = $state(0);
  async function connect(): Promise<void> {
    connecting = true;
    failure = null;
    form.enabled = true;
    known = new Set(getDevices().map((d) => d.id));
    try {
      await saveBridgeConfig(form.id, form.body());
      configs = (await homeApi.listBridgeConfigs()).configs;
      triedAt = Date.now();
      // Most connections stand within two seconds; after twelve it is worth saying why not.
      while (Date.now() - triedAt < 12_000 && !online) await wait(500);
      if (online) editing = false;
      else failure = bridge ? connectionProblem(bridge) : 'No answer.';
    } catch (e) {
      failure = errorMessage(e);
    } finally {
      connecting = false;
    }
  }
  const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

  // --- Search ---------------------------------------------------------------------------------
  const SECONDS = 120;
  let known = $state<Set<string>>(new Set());
  let left = $state(0);
  let code = $state('');
  let starting = $state(false);
  let timer: ReturnType<typeof setInterval> | null = null;
  function stopSearch(): void {
    if (timer) clearInterval(timer);
    timer = null;
    left = 0;
  }
  onDestroy(stopSearch);

  async function search(): Promise<void> {
    starting = true;
    failure = null;
    try {
      await startPairing(kindId, { code, durationSec: SECONDS });
      stopSearch();
      left = SECONDS;
      timer = setInterval(() => {
        left -= 1;
        if (left % 5 === 0) void refreshAll(); // new devices normally arrive by themselves
        if (left <= 0) stopSearch();
      }, 1000);
    } catch (e) {
      failure = errorMessage(e);
    } finally {
      starting = false;
    }
  }
  const clock = $derived(`${Math.floor(left / 60)}:${String(left % 60).padStart(2, '0')}`);
  const found = $derived(getDevices().filter((d) => d.bridgeId === (bridge?.id ?? '') && !known.has(d.id)));

  // --- ESPHome: the board is its own address, there is no search ------------------------------
  let board = $state({ name: '', host: '', password: '', area: '' });
  async function addBoard(): Promise<void> {
    form.nodes = [...form.nodes, { id: slug(board.name), name: board.name, host: board.host, port: '6053', password: board.password, area_id: board.area }];
    await connect();
    if (failure) form.nodes = form.nodes.slice(0, -1);
    else board = { name: '', host: '', password: '', area: '' };
  }

  // --- Name and room of what was found --------------------------------------------------------
  const rooms = $derived([{ value: '', label: 'No room yet' }, ...getAreas().map((a) => ({ value: a.id, label: a.name }))]);
  let drafts = $state<Record<string, { name: string; area: string }>>({});
  let saved = $state<Record<string, boolean>>({});
  $effect(() => {
    for (const d of found) if (!untrack(() => drafts[d.id])) drafts[d.id] = { name: d.name, area: d.areaId ?? '' };
  });
  async function saveFound(id: string): Promise<void> {
    const d = drafts[id];
    if (!d) return;
    try {
      await updateDevice(id, { name: d.name.trim(), areaId: d.area || null });
      saved[id] = true;
    } catch (e) {
      pushToast({ title: errorMessage(e), tone: 'danger' });
    }
  }

  const HOWTO: Partial<Record<IntegrationId, string>> = {
    zigbee_mqtt: 'Hold the device close to the antenna and put it into pairing mode. Usually that means holding its button for five to ten seconds, or switching a bulb off and on six times.',
    zwave: 'Start the inclusion on the device, usually by pressing its button three times.'
  };

  const connected = $derived(kindId === 'esphome' ? !editing : online && !editing);
  const step = $derived(!kind ? 0 : connected && kindId !== 'esphome' ? 2 : 1);
  const steps = $derived([{ label: 'What is it' }, { label: kindId === 'esphome' ? 'Address' : 'Connect' }, { label: kindId === 'nut' ? 'Done' : 'Add device' }]);
</script>

{#snippet foundList()}
  {#each found as d (d.id)}
    {@const draft = drafts[d.id]}
    {#if draft}
      <form class="ad-item" onsubmit={(e) => { e.preventDefault(); void saveFound(d.id); }}>
        <p>{[d.manufacturer, d.model].filter((x) => x && x !== 'Unknown').join(' ') || d.ieeeOrNodeId}</p>
        <Input label="Name" bind:value={draft.name} required oninput={() => (saved[d.id] = false)} />
        <Select label="Room" options={rooms} bind:value={draft.area} onchange={() => (saved[d.id] = false)} />
        <Button type="submit" variant="secondary" disabled={saved[d.id] || !draft.name.trim()}>{saved[d.id] ? 'Saved' : 'Save'}</Button>
      </form>
    {/if}
  {/each}
{/snippet}

<div class="u-main-col">
  <div class="u-flow">
    <a class="u-flow-back" href="/devices"><Icon name="arrow-left" size={14} /> Devices</a>
    <Steps numbered items={steps} current={step} onselect={(i) => { if (i === 0) void goto('/devices/add'); else if (i === 1 && kindId !== 'esphome') editing = true; }} />

    {#if !allowed}
      <section class="u-flow-card"><Callout tone="info" word="Not allowed">Only people who manage devices and connections can add devices.</Callout></section>
    {:else if !kind}
      <section class="u-flow-card" aria-labelledby="ad-title">
        <header class="u-flow-head">
          <h1 id="ad-title" class="u-flow-title">Add a device</h1>
          <p class="u-flow-lede">Pick how it connects. The box or the manual shows the logo.</p>
        </header>
        <ChoiceGrid columns={1} items={kinds} bind:value={chosen} searchPlaceholder="Find a brand, e.g. IKEA" onconfirm={(id) => void goto(`/devices/add?kind=${id}`)} />
        <footer class="u-flow-foot">
          <a class="u-flow-link" href="/devices">Cancel</a>
          <span class="u-flow-foot-spacer"></span>
          <Button variant="primary" disabled={!chosen} onclick={() => void goto(`/devices/add?kind=${chosen}`)}>Continue</Button>
        </footer>
      </section>
    {:else if kindId === 'esphome'}
      <form class="u-flow-card" aria-labelledby="ad-title" onsubmit={(e) => { e.preventDefault(); void addBoard(); }}>
        <header class="u-flow-head"><h1 id="ad-title" class="u-flow-title">Add an ESPHome board</h1><p class="u-flow-lede">{kind.via}</p></header>
        <div class="ad-form">
          <div class="ad-two">
            <Input label="Name" bind:value={board.name} required placeholder="Hallway sensor" />
            <Select label="Room" options={rooms} bind:value={board.area} />
          </div>
          <Input label="Address" bind:value={board.host} required placeholder="hallway-sensor.lan" />
          <Input label="API password" optional type="password" bind:value={board.password} autocomplete="new-password" />
        </div>
        {#if failure}<Callout tone="danger" word="Not added">{failure}</Callout>{/if}
        {@render foundList()}
        <footer class="u-flow-foot">
          <Button variant="ghost" icon="chevron-left" href="/devices/add">Back</Button>
          <span class="u-flow-foot-spacer"></span>
          <Button type="submit" variant="primary" loading={connecting} disabled={!board.name.trim() || !board.host.trim()}>Add board</Button>
        </footer>
      </form>
    {:else if step === 1}
      <form class="u-flow-card" aria-labelledby="ad-title" onsubmit={(e) => { e.preventDefault(); void connect(); }}>
        <header class="u-flow-head"><h1 id="ad-title" class="u-flow-title">Connect {kind.name}</h1><p class="u-flow-lede">{kind.via} This is needed once.</p></header>
        <ConnectionFields {form} />
        {#if !connecting && (failure || (bridge?.enabled && bridge.status !== 'online' && !editing))}
          <Callout tone="danger" word="Not connected">{failure ?? (bridge ? connectionProblem(bridge) : '')}</Callout>
        {/if}
        <footer class="u-flow-foot">
          {#if editing}<Button variant="ghost" onclick={() => (editing = false)}>Cancel</Button>{:else}<Button variant="ghost" icon="chevron-left" href="/devices/add">Back</Button>{/if}
          <span class="u-flow-foot-spacer"></span>
          <Button type="submit" variant="primary" loading={connecting} disabled={!form.complete}>Connect</Button>
        </footer>
      </form>
    {:else}
      <section class="u-flow-card" aria-labelledby="ad-title">
        <header class="u-flow-head">
          <h1 id="ad-title" class="u-flow-title">{kindId === 'nut' ? 'The UPS is connected' : left ? 'Searching' : `Add a ${kind.name} device`}</h1>
          <p class="u-flow-lede">{kindId === 'nut' ? `Homemanager reads ${bridge?.deviceCount} UPS from ${bridge?.endpoint}. It is listed under Solar & energy.` : kindId === 'matter' ? 'The code is on the device, its manual or its box, next to the Matter logo.' : HOWTO[kind.id]}</p>
          <!-- Always there, so the page does not move when the search starts. -->
          {#if kindId !== 'nut'}<p class="ad-say" role="status">{left ? `${clock} left` : 'The search runs for two minutes.'}</p>{/if}
        </header>
        {#if kindId === 'matter'}<Input label="Pairing code" bind:value={code} required placeholder="3497 011 2332" />{/if}
        {#if failure}<Callout tone="danger" word="Not found">{failure}</Callout>{/if}
        {@render foundList()}
        <footer class="u-flow-foot">
          <Button variant="ghost" icon="chevron-left" href="/devices/add">Back</Button>
          <span class="u-flow-foot-spacer"></span>
          {#if kindId === 'nut'}
            <Button variant="primary" href="/energy">Open Solar &amp; energy</Button>
          {:else}
            {#if found.length}<Button href="/devices">Done</Button>{/if}
            <Button variant={left ? 'secondary' : 'primary'} loading={starting} disabled={kindId === 'matter' && !code.trim()} onclick={() => void search()}>{left ? 'Search again' : 'Search'}</Button>
          {/if}
        </footer>
      </section>
    {/if}
  </div>
</div>

<style>
  .ad-form { display: flex; flex-direction: column; gap: var(--space-4); }
  .ad-two { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-3); }
  .ad-say { margin: 0; font-size: 13px; line-height: 20px; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  .ad-item { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto; gap: var(--space-3); align-items: end; padding-top: var(--space-4); border-top: 1px solid var(--line); }
  .ad-item p { grid-column: 1 / -1; margin: 0; font-size: 14px; }
  @media (max-width: 640px) { .ad-two, .ad-item { grid-template-columns: 1fr; } }
</style>
