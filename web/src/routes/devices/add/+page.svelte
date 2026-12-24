<script lang="ts">
  /*
   * Adding a device in one place: say what it is, connect its radio or server if that has not
   * happened yet, then find the device, name it and put it in a room. Every step reports what
   * really happens; nothing sends the person to another page in between.
   */
  import { onDestroy, untrack } from 'svelte';
  import { page } from '$app/state';
  import { Button, Callout, Input, PageHeader, PageLayout, Select, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import ConnectionFields from '$lib/components/ConnectionFields.svelte';
  import { homeApi } from '$lib/api/homemanager.js';
  import { ConnectionForm, connectionProblem, slug } from '$lib/connection.svelte.js';
  import { session } from '$lib/state/session.svelte.js';
  import { getAreas, getBridges, getDevices, refreshAll, saveBridgeConfig, startPairing, updateDevice } from '$lib/state/home.svelte.js';
  import type { BridgeConfigItem } from '$lib/types/homemanager.js';

  const KINDS = [
    { id: 'zigbee_mqtt', name: 'Zigbee', what: 'Bulbs, plugs, buttons and sensors from IKEA, Hue, Aqara and others', via: 'The Zigbee antenna is run by Zigbee2MQTT. Homemanager reads it through its MQTT broker.' },
    { id: 'matter', name: 'Matter or Thread', what: 'Devices with a Matter logo and an 11-digit code', via: 'Matter devices are reached through a Matter server (python-matter-server).' },
    { id: 'zwave', name: 'Z-Wave', what: 'Mostly locks, blinds and wall switches', via: 'The Z-Wave antenna is run by Z-Wave JS UI. Its WebSocket server must be switched on.' },
    { id: 'esphome', name: 'ESPHome board', what: 'ESP32 and ESP8266 boards in the Wi-Fi', via: '' },
    { id: 'nut', name: 'UPS or rack battery', what: 'A UPS or NAS that shares its state over NUT', via: 'Only the address is needed; the UPS shows up by itself.' }
  ] as const;
  type KindId = (typeof KINDS)[number]['id'];

  const wanted = page.url.searchParams.get('kind');
  let kindId = $state<KindId>(KINDS.find((k) => k.id === wanted)?.id ?? 'zigbee_mqtt');
  const kind = $derived(KINDS.find((k) => k.id === kindId) ?? KINDS[0]);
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
    if (!loaded || !bridge) return;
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

  const HOWTO: Partial<Record<KindId, string>> = {
    zigbee_mqtt: 'Hold the device close to the antenna and put it into pairing mode. Usually that means holding its button for five to ten seconds, or switching a bulb off and on six times.',
    zwave: 'Start the inclusion on the device, usually by pressing its button three times.'
  };
</script>

<PageLayout>
  {#snippet header()}
    <PageHeader breadcrumbs={[{ label: 'Devices', href: '/devices' }]} title="Add a device" />
  {/snippet}

  {#if !allowed}
    <Callout tone="info" word="Not allowed">Only people who manage devices and connections can add devices.</Callout>
  {:else}
    <div class="ad">
      <nav class="ad-kinds" aria-label="Kind of device">
        {#each KINDS as k (k.id)}
          {@const b = getBridges().find((x) => x.id === k.id)}
          <button type="button" aria-current={k.id === kindId ? 'true' : undefined} onclick={() => (kindId = k.id)}>
            <b>{k.name}</b>
            <span>{k.what}</span>
            {#if b?.enabled}<small class:is-bad={b.status !== 'online'}>{b.status === 'online' ? `Connected, ${b.deviceCount} ${b.deviceCount === 1 ? 'device' : 'devices'}` : 'Connection fails'}</small>{/if}
          </button>
        {/each}
      </nav>

      <div class="ad-work">
        {#if kindId === 'esphome'}
          <h2>Address of the board</h2>
          <p>The board must already run ESPHome and be in the network. Its name in ESPHome is also its address.</p>
          <form onsubmit={(e) => { e.preventDefault(); void addBoard(); }}>
            <div class="ad-two">
              <Input label="Name" bind:value={board.name} required placeholder="Hallway sensor" />
              <Select label="Room" options={rooms} bind:value={board.area} />
            </div>
            <Input label="Address" bind:value={board.host} required placeholder="hallway-sensor.lan" />
            <Input label="API password" optional type="password" bind:value={board.password} autocomplete="new-password" />
            {#if failure}<p class="ad-fail" role="alert">{failure}</p>{/if}
            <div class="ad-acts"><Button type="submit" variant="primary" loading={connecting} disabled={!board.name.trim() || !board.host.trim()}>Add board</Button></div>
          </form>
        {:else if !online || editing}
          <h2>{kindId === 'nut' ? 'Connect the UPS' : kindId === 'matter' ? 'Connect the Matter server' : 'Connect the antenna'}</h2>
          <p>{kind.via}</p>
          <form onsubmit={(e) => { e.preventDefault(); void connect(); }}>
            <ConnectionFields {form} />
            {#if connecting}
              <p class="ad-say" role="status">Connecting…</p>
            {:else if failure || (bridge?.enabled && bridge.status !== 'online' && !editing)}
              <p class="ad-fail" role="alert">{failure ?? (bridge ? connectionProblem(bridge) : '')}</p>
            {/if}
            <div class="ad-acts">
              <Button type="submit" variant="primary" loading={connecting} disabled={!form.complete}>Connect</Button>
              {#if editing}<Button variant="ghost" onclick={() => (editing = false)}>Cancel</Button>{/if}
            </div>
          </form>
        {:else}
          <h2>{kindId === 'nut' ? 'Connected' : 'Find the device'}</h2>
          {#if kindId === 'nut'}
            <p>Homemanager reads {bridge?.deviceCount} UPS from {bridge?.endpoint}. It is listed under Solar &amp; energy.</p>
          {:else if kindId === 'matter'}
            <p>The code is on the device, its manual or its box, next to the Matter logo.</p>
            <form class="ad-code" onsubmit={(e) => { e.preventDefault(); void search(); }}>
              <Input label="Pairing code" bind:value={code} required placeholder="3497 011 2332" />
              <Button type="submit" variant="primary" loading={starting} disabled={!code.trim() || left > 0}>Add</Button>
            </form>
          {:else}
            <p>{HOWTO[kindId]}</p>
            <div class="ad-acts">
              <Button variant={left ? 'secondary' : 'primary'} loading={starting} onclick={() => void search()}>{left ? 'Start again' : 'Search'}</Button>
            </div>
          {/if}
          {#if left}<p class="ad-say" role="status">Searching for another <span class="ad-clock">{clock}</span></p>{/if}
          {#if failure}<p class="ad-fail" role="alert">{failure}</p>{/if}
          <button type="button" class="ad-change" onclick={() => (editing = true)}>Connected to {bridge?.endpoint.replace(/^\w+:\/\//, '')}. Change</button>
        {/if}

        {#if found.length}
          <h2 class="ad-found">{found.length === 1 ? 'Found' : `Found ${found.length}`}</h2>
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
        {/if}
      </div>
    </div>
  {/if}
</PageLayout>

<style>
  .ad { display: grid; grid-template-columns: minmax(260px, 360px) minmax(0, 1fr); gap: var(--space-8); align-items: start; }
  .ad-kinds { display: flex; flex-direction: column; border-top: 1px solid var(--line); }
  .ad-kinds button { display: flex; flex-direction: column; align-items: flex-start; padding: var(--space-3); border: 0; border-bottom: 1px solid var(--line); background: none; color: var(--ink-muted); font: inherit; font-size: 13px; line-height: 19px; text-align: left; cursor: pointer; }
  .ad-kinds button:hover { background: var(--hover); }
  .ad-kinds button[aria-current] { background: var(--bg-200); }
  .ad-kinds button:focus-visible, .ad-change:focus-visible { outline: 2px solid var(--focus); outline-offset: -2px; }
  .ad-kinds b { font-size: 14px; line-height: 20px; font-weight: 600; color: var(--ink); }
  .ad-kinds small { font-size: 13px; color: var(--ink); }
  .ad-kinds small.is-bad, .ad-fail { color: var(--danger); }
  .ad-work h2 { margin: 0 0 var(--space-1); font-size: 16px; line-height: 24px; font-weight: 600; }
  .ad-work > p { margin: 0 0 var(--space-4); max-width: 68ch; font-size: 14px; line-height: 21px; color: var(--ink-muted); }
  .ad-work > form:not(.ad-item) { display: flex; flex-direction: column; gap: var(--space-4); max-width: 560px; }
  .ad-work .ad-code { flex-direction: row !important; align-items: flex-end; }
  .ad-code > :global(:first-child) { flex: 1; }
  .ad-two { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-3); }
  .ad-acts { display: flex; gap: var(--space-2); }
  .ad-work .ad-fail, .ad-work .ad-say { margin: 0; font-size: 14px; line-height: 21px; }
  .ad-work > .ad-fail, .ad-work > .ad-say { margin-top: var(--space-4); }
  .ad-work .ad-fail { color: var(--danger); }
  .ad-work .ad-say { color: var(--ink); }
  .ad-clock { font-variant-numeric: tabular-nums; }
  .ad-change { margin-top: var(--space-6); padding: 0; border: 0; background: none; color: var(--ink-muted); font: inherit; font-size: 13px; text-decoration: underline; text-underline-offset: 3px; cursor: pointer; }
  .ad-work .ad-found { margin-top: var(--space-8); padding-bottom: var(--space-2); border-bottom: 1px solid var(--line-strong); }
  .ad-item { display: grid; grid-template-columns: minmax(140px, 1fr) minmax(0, 1.4fr) minmax(0, 1fr) auto; gap: var(--space-4); align-items: end; padding: var(--space-3) 0; border-bottom: 1px solid var(--line); }
  .ad-item p { margin: 0; align-self: center; font-size: 14px; }
  @media (max-width: 860px) { .ad, .ad-item { grid-template-columns: 1fr; } }
</style>
