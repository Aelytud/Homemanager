<script lang="ts">
  /*
   * What turned up by itself: devices that just joined and still need a name and a room, and
   * boards, brokers and servers in the network that can be connected. Name and room are filled
   * in with a guess, so one press is usually enough. All rows share the same columns.
   */
  import { Button, Icon, Input, Select, errorMessage, pushToast, reveal } from '@aelytud/kronos-ui';
  import { goto } from '$app/navigation';
  import { connectionProblem, integrationName, slug } from '$lib/connection.svelte.js';
  import { deviceIcon, deviceSummary } from '$lib/entity.js';
  import { discovery, type FoundItem, type RoomGuess } from '$lib/state/discovery.svelte.js';
  import { getAreas, getBridges, getDevices, getEntities, refreshAll, saveArea, updateDevice } from '$lib/state/home.svelte.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { DeviceItem } from '$lib/types/homemanager.js';

  interface Props {
    /** Only devices of this integration, for the pairing page. */
    bridge?: string;
    /** Boards and services in the network. */
    network?: boolean;
    /** Also list what was recognised but has no integration. */
    everything?: boolean;
  }
  let { bridge, network = true, everything = false }: Props = $props();

  const canDevices = $derived(session.can('devices.manage'));
  const canBridges = $derived(session.can('bridges.manage'));

  const FEW = 6;
  let showAll = $state(false);
  let added = $state<{ id: string; name: string; note: string; pair?: string }[]>([]);
  const fresh = $derived(
    canDevices ? getDevices().filter((d) => d.metadata.is_new === true && (!bridge || d.bridgeId === bridge)) : []
  );
  const ready = $derived(fresh.filter((d) => d.status !== 'pairing'));
  const freshShown = $derived(showAll || fresh.length <= FEW + 1 ? fresh : fresh.slice(0, FEW));
  const services = $derived(network && canBridges ? discovery.items : []);
  const unsupported = $derived(network && everything && canBridges ? discovery.unsupported : []);

  $effect(() => {
    void discovery.refresh().catch(() => null);
  });

  // --- Name and room --------------------------------------------------------------------------
  // A guessed room may not exist yet; it is created when the device is added.
  const NEW = 'new:';
  const roomValue = (g: RoomGuess | null | undefined) => (g ? (g.id ?? NEW + g.name) : '');
  function roomOptions(g: RoomGuess | null | undefined): { value: string; label: string }[] {
    return [
      { value: '', label: 'No room yet' },
      ...(g && !g.id ? [{ value: NEW + g.name, label: `${g.name} (new room)` }] : []),
      ...getAreas().map((a) => ({ value: a.id, label: a.name }))
    ];
  }
  async function roomId(value: string): Promise<string> {
    if (!value.startsWith(NEW)) return value;
    const name = value.slice(NEW.length);
    const there = getAreas().find((a) => a.name.toLowerCase() === name.toLowerCase());
    return there?.id ?? (await saveArea({ id: slug(name), name, floor: 'ground' }, true)).id;
  }
  const roomName = (id: string) => getAreas().find((a) => a.id === id)?.name ?? '';

  let drafts = $state<Record<string, { name?: string; area?: string }>>({});
  const nameOf = (id: string, fallback: string) => drafts[id]?.name ?? fallback;
  const areaOf = (id: string, fallback: string) => drafts[id]?.area ?? fallback;
  function change(id: string, part: { name?: string; area?: string }): void {
    drafts[id] = { ...drafts[id], ...part };
  }
  const deviceArea = (d: DeviceItem) => areaOf(d.id, d.areaId ?? roomValue(discovery.rooms[d.id]));

  let busy = $state<string | null>(null);
  let problem = $state<Record<string, string>>({});

  async function takeDevice(d: DeviceItem): Promise<{ name: string; area: string }> {
    const area = await roomId(deviceArea(d));
    const saved = await updateDevice(d.id, { name: nameOf(d.id, d.name).trim() || d.name, areaId: area || null });
    return { name: saved.name, area };
  }
  async function addDevice(d: DeviceItem): Promise<void> {
    busy = d.id;
    delete problem[d.id];
    try {
      const r = await takeDevice(d);
      added = [...added, { id: d.id, name: r.name, note: r.area ? `Added to ${roomName(r.area)}` : 'Added, no room yet' }];
    } catch (e) {
      problem[d.id] = errorMessage(e);
    } finally {
      busy = null;
    }
  }
  async function addAll(): Promise<void> {
    busy = 'all';
    const list = [...ready];
    let done = 0;
    for (const d of list) {
      try {
        await takeDevice(d);
        done += 1;
      } catch (e) {
        problem[d.id] = errorMessage(e);
      }
    }
    busy = null;
    pushToast({ title: `${done} ${done === 1 ? 'device' : 'devices'} added`, description: done < list.length ? `${list.length - done} could not be saved.` : undefined, tone: done < list.length ? 'warning' : 'success' });
  }

  // --- Network --------------------------------------------------------------------------------
  let open = $state<string | null>(null);
  let secret = $state({ username: '', password: '', key: '' });
  const board = (f: FoundItem) => f.bridge === 'esphome';
  function press(f: FoundItem): void {
    if (f.needs === 'code') return void goto('/devices/add?kind=matter');
    if (f.needs !== 'nothing' && open !== f.id) {
      secret = { username: '', password: '', key: '' };
      open = f.id;
      return;
    }
    void connect(f);
  }
  async function connect(f: FoundItem): Promise<void> {
    busy = f.id;
    delete problem[f.id];
    try {
      const name = nameOf(f.id, f.name).trim() || f.name;
      const areaId = board(f) ? await roomId(areaOf(f.id, roomValue(f.room))) : '';
      const own = open === f.id ? secret : { username: '', password: '', key: '' };
      await discovery.add(f.id, { name, areaId, ...own });
      const until = Date.now() + 12_000;
      const up = () =>
        board(f)
          ? getDevices().some((d) => d.bridgeId === 'esphome' && d.ieeeOrNodeId === `${f.host}:${f.port}` && d.status === 'online')
          : getBridges().find((x) => x.id === f.bridge)?.status === 'online';
      while (!up() && Date.now() < until) await new Promise((r) => setTimeout(r, 400));
      if (up()) {
        open = null;
        // Its devices arrive a moment after the connection stands.
        if (!board(f)) await new Promise((r) => setTimeout(r, 1200));
        await refreshAll();
        const n = getDevices().filter((d) => d.bridgeId === f.bridge).length;
        added = [
          ...added,
          board(f)
            ? { id: f.id, name, note: areaId ? `Added to ${roomName(areaId)}` : 'Added, no room yet' }
            : {
                id: f.id,
                name: `${integrationName(f.bridge)} is connected`,
                note: n ? `${n} ${n === 1 ? 'device' : 'devices'} imported` : 'It has no devices yet',
                pair: f.bridge === 'nut' ? undefined : f.bridge
              }
        ];
      } else {
        const b = getBridges().find((x) => x.id === f.bridge);
        problem[f.id] = b ? connectionProblem(b) : 'No answer.';
        if (f.needs !== 'nothing') open = f.id;
      }
    } catch (e) {
      problem[f.id] = errorMessage(e);
    } finally {
      busy = null;
    }
  }
  async function ignore(f: FoundItem): Promise<void> {
    try {
      await discovery.ignore(f.id, true);
      pushToast({ title: `${f.name} is ignored`, description: 'You can show it again under Add device, Network search.' });
    } catch (e) {
      pushToast({ title: errorMessage(e), tone: 'danger' });
    }
  }

  const product = (d: DeviceItem) => [d.manufacturer, d.model].filter((x) => x && x !== 'Unknown').join(' ') || d.name;
  const summary = (d: DeviceItem) =>
    d.status === 'pairing' ? 'Joined, its details are being read' : deviceSummary(getEntities().filter((e) => e.deviceId === d.id)) || integrationName(d.bridgeId);
  const iconOf = (d: DeviceItem) => deviceIcon(getEntities().filter((e) => e.deviceId === d.id));
  const count = $derived(fresh.length + services.length);
</script>

{#snippet fields(id: string, name: string, room: string, guess: RoomGuess | null | undefined)}
  <span class="fd-name"><Input aria-label="Name of {name}" value={nameOf(id, name)} oninput={(e: Event) => change(id, { name: (e.currentTarget as HTMLInputElement).value })} /></span>
  <span class="fd-room"><Select aria-label="Room of {name}" options={roomOptions(guess)} value={room} onchange={(v: string) => change(id, { area: v })} /></span>
{/snippet}

{#if count || added.length || unsupported.length}
  <section class="fd" aria-label="Found">
    {#if count || added.length}
      <header>
        <h2>Found{#if count}<span>{count}</span>{/if}</h2>
        {#if ready.length > 1}<Button size="sm" variant="secondary" loading={busy === 'all'} disabled={busy !== null} onclick={() => void addAll()}>Add all {ready.length} devices</Button>{/if}
      </header>
      <ul>
        {#each added as a (a.id)}
          <li role="status">
            <Icon name="check" size={20} class="fd-ok" />
            <span class="fd-text"><b>{a.name}</b><small>{a.note}</small></span>
            <span class="fd-acts">
              <Button variant="ghost" onclick={() => (added = added.filter((x) => x !== a))}>Close</Button>
              {#if a.pair}<Button href="/devices/add?kind={a.pair}">Pair a new device</Button>{/if}
            </span>
          </li>
        {/each}
        {#each services as f (f.id)}
          <li>
            <form onsubmit={(e) => { e.preventDefault(); press(f); }}>
              <Icon name={board(f) ? 'cpu' : f.bridge === 'nut' ? 'battery' : 'server'} size={20} />
              <span class="fd-text" class:is-wide={!board(f)}><b>{f.name}</b><small>{f.detail}{f.needs === 'code' ? '' : `, ${f.host}`}{f.hint ? `. ${f.hint}` : ''}</small></span>
              {#if board(f)}{@render fields(f.id, f.name, areaOf(f.id, roomValue(f.room)), f.room)}{/if}
              {#if open === f.id}
                {#if f.needs === 'key'}
                  <span class="fd-key" transition:reveal><Input label="Encryption key" bind:value={secret.key} required autocomplete="off" hint="In the YAML of the board under api, encryption, key" /></span>
                {:else if f.needs === 'login'}
                  <span class="fd-user" transition:reveal><Input label="User" bind:value={secret.username} autocomplete="off" /></span>
                  <span class="fd-pass" transition:reveal><Input label="Password" type="password" bind:value={secret.password} autocomplete="new-password" /></span>
                {/if}
              {/if}
              {#if problem[f.id]}<p class="fd-problem" role="alert" transition:reveal>{problem[f.id]}</p>{/if}
              <span class="fd-acts">
                {#if open === f.id}
                  <Button variant="ghost" onclick={() => (open = null)}>Cancel</Button>
                {:else}
                  <Button variant="ghost" onclick={() => void ignore(f)}>Ignore</Button>
                {/if}
                <Button type="submit" variant={open === f.id ? 'primary' : 'secondary'} loading={busy === f.id} disabled={busy !== null && busy !== f.id}>{f.needs === 'code' ? 'Pair' : 'Add'}</Button>
              </span>
            </form>
          </li>
        {/each}
        {#each freshShown as d (d.id)}
          <li>
            <form onsubmit={(e) => { e.preventDefault(); void addDevice(d); }}>
              <Icon name={iconOf(d)} size={20} />
              <span class="fd-text" class:is-wide={d.status === 'pairing'}><b>{product(d)}</b><small>{summary(d)}</small></span>
              {#if d.status !== 'pairing'}
                {@render fields(d.id, d.name, deviceArea(d), discovery.rooms[d.id])}
                {#if problem[d.id]}<p class="fd-problem" role="alert" transition:reveal>{problem[d.id]}</p>{/if}
                <span class="fd-acts"><Button type="submit" variant="secondary" loading={busy === d.id} disabled={busy !== null && busy !== d.id}>Add</Button></span>
              {/if}
            </form>
          </li>
        {/each}
        {#if fresh.length > FEW + 1}
          <li class="fd-more"><Button size="sm" variant="ghost" iconRight={showAll ? 'chevron-up' : 'chevron-down'} aria-expanded={showAll} onclick={() => (showAll = !showAll)}>{showAll ? 'Show fewer' : `Show ${fresh.length - FEW} more`}</Button></li>
        {/if}
      </ul>
    {/if}
    {#if unsupported.length}
      <header class="fd-second"><h2>Cannot be added yet<span>{unsupported.length}</span></h2></header>
      <ul>
        {#each unsupported as f (f.id)}
          <li>
            <Icon name={f.kind === 'cast' || f.kind === 'sonos' ? 'speaker' : f.kind === 'camera' ? 'camera' : f.kind === 'home_assistant' ? 'home' : 'broadcast'} size={20} />
            <span class="fd-text is-wide"><b>{f.name}</b><small>{f.detail}, {f.host}. {f.hint}</small></span>
            <span class="fd-acts"><Button variant="ghost" onclick={() => void ignore(f)}>Ignore</Button></span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/if}

<style>
  .fd { container-type: inline-size; }
  .fd header { display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); min-height: 32px; margin-bottom: var(--space-2); }
  .fd .fd-second:not(:first-child) { margin-top: var(--space-4); }
  .fd h2 { display: flex; gap: var(--space-2); margin: 0; font-size: 16px; line-height: 24px; font-weight: 600; }
  .fd h2 span { color: var(--ink-muted); font-weight: 400; font-variant-numeric: tabular-nums; }
  .fd ul { display: grid; grid-template-columns: calc(var(--space-4) + 20px) minmax(0, 1.3fr) minmax(0, 1fr) minmax(0, 1fr) auto; column-gap: var(--space-3); list-style: none; margin: 0; padding: 0; border: 1px solid var(--line); border-radius: var(--radius-lg); }
  .fd li, .fd form { display: grid; grid-template-columns: subgrid; grid-column: 1 / -1; align-items: center; gap: var(--space-2) var(--space-3); }
  .fd li { padding: var(--space-3) var(--space-4); }
  .fd li + li { border-top: 1px solid var(--line); }
  .fd li :global(.fd-ok) { color: var(--success); }
  .fd-text { grid-column: 2; min-width: 0; }
  .fd-text.is-wide { grid-column: 2 / 5; }
  .fd-text b, .fd-text small { display: block; overflow-wrap: anywhere; }
  .fd-text b { font-size: 14px; line-height: 20px; font-weight: 500; }
  .fd-text small { font-size: 13px; line-height: 18px; color: var(--ink-muted); }
  .fd-name { grid-column: 3; }
  .fd-room { grid-column: 4; }
  .fd-acts { grid-column: 5; grid-row: 1; display: flex; justify-content: flex-end; gap: var(--space-1); }
  .fd-key { grid-column: 3 / 5; }
  .fd-user { grid-column: 3; }
  .fd-pass { grid-column: 4; }
  .fd-problem { grid-column: 2 / -1; margin: 0; font-size: 13px; line-height: 20px; color: var(--danger); }
  .fd .fd-more { display: block; padding: var(--space-2) var(--space-4) var(--space-2) calc(var(--space-8) + var(--space-2)); }
  /* Narrow: the fields go under the text and start where it starts. */
  @container (max-width: 760px) {
    .fd ul { grid-template-columns: calc(var(--space-4) + 20px) minmax(0, 1fr) minmax(0, 1fr) auto; }
    .fd-text, .fd-text.is-wide { grid-column: 2 / 4; }
    .fd-acts { grid-column: 4; }
    .fd-name, .fd-user { grid-column: 2; }
    .fd-room, .fd-pass { grid-column: 3 / 5; }
    .fd-key { grid-column: 2 / 5; }
  }
  @container (max-width: 480px) {
    .fd-text, .fd-text.is-wide, .fd-name, .fd-user, .fd-room, .fd-pass { grid-column: 2 / 5; }
    .fd-acts { grid-column: 2 / 5; grid-row: auto; flex-direction: row-reverse; }
    .fd li > :global(svg), .fd form > :global(svg) { align-self: start; margin-top: var(--space-2); }
  }
</style>
