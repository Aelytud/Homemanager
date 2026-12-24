<script lang="ts">
  /*
   * What turned up by itself: devices that just joined and still need a name and a room, and
   * boards or services in the network that can be connected. Adding happens in the row, and the
   * row says whether it worked before it goes away.
   */
  import { Button, Icon, Input, Select, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import { goto } from '$app/navigation';
  import { connectionProblem, integrationName } from '$lib/connection.svelte.js';
  import { deviceIcon, deviceSummary } from '$lib/entity.js';
  import { discovery, type FoundItem } from '$lib/state/discovery.svelte.js';
  import { getAreas, getBridges, getDevices, getEntities, refreshAll, updateDevice } from '$lib/state/home.svelte.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { DeviceItem } from '$lib/types/homemanager.js';

  interface Props {
    /** Only devices of this integration, for the pairing page. */
    bridge?: string;
    /** Boards and services in the network. */
    network?: boolean;
  }
  let { bridge, network = true }: Props = $props();

  const canDevices = $derived(session.can('devices.manage'));
  const canBridges = $derived(session.can('bridges.manage'));
  const rooms = $derived([{ value: '', label: 'No room yet' }, ...getAreas().map((a) => ({ value: a.id, label: a.name }))]);

  let added = $state<{ id: string; name: string; room: string }[]>([]);
  const fresh = $derived(
    canDevices ? getDevices().filter((d) => d.metadata.is_new === true && (!bridge || d.bridgeId === bridge)) : []
  );
  const services = $derived(network && canBridges ? discovery.visible : []);

  $effect(() => {
    if (!network) return;
    void discovery.refresh().catch(() => null);
    const t = setInterval(() => {
      if (!document.hidden) void discovery.refresh().catch(() => null);
    }, 20_000);
    return () => clearInterval(t);
  });

  let drafts = $state<Record<string, { name: string; area: string }>>({});
  const draft = (d: DeviceItem) => drafts[d.id] ?? { name: d.name, area: d.areaId ?? '' };
  function change(d: DeviceItem, part: Partial<{ name: string; area: string }>): void {
    drafts[d.id] = { ...draft(d), ...part };
  }

  let busy = $state<string | null>(null);
  let problem = $state<Record<string, string>>({});

  async function addDevice(d: DeviceItem): Promise<void> {
    const { name, area } = draft(d);
    busy = d.id;
    delete problem[d.id];
    try {
      const saved = await updateDevice(d.id, { name: name.trim() || d.name, areaId: area || null });
      added = [...added, { id: d.id, name: saved.name, room: getAreas().find((a) => a.id === area)?.name ?? '' }];
    } catch (e) {
      problem[d.id] = errorMessage(e);
    } finally {
      busy = null;
    }
  }

  // --- Network --------------------------------------------------------------------------------
  let open = $state<string | null>(null);
  let secret = $state({ name: '', area: '', username: '', password: '', key: '' });
  function start(f: FoundItem): void {
    if (f.needs === 'code') {
      void goto('/devices/add?kind=matter');
      return;
    }
    secret = { name: f.bridge === 'esphome' ? f.name : '', area: '', username: '', password: '', key: '' };
    if (f.needs === 'nothing' && f.bridge !== 'esphome') void connect(f);
    else open = f.id;
  }
  async function connect(f: FoundItem): Promise<void> {
    busy = f.id;
    delete problem[f.id];
    try {
      await discovery.add(f.id, { name: secret.name, areaId: secret.area, username: secret.username, password: secret.password, key: secret.key });
      const until = Date.now() + 12_000;
      const up = () => {
        const b = getBridges().find((x) => x.id === f.bridge);
        return f.bridge === 'esphome'
          ? getDevices().some((d) => d.bridgeId === 'esphome' && d.ieeeOrNodeId === `${f.host}:${f.port}` && d.status === 'online')
          : b?.status === 'online';
      };
      while (!up() && Date.now() < until) await new Promise((r) => setTimeout(r, 400));
      if (up()) {
        open = null;
        added = [...added, { id: f.id, name: secret.name || f.name, room: rooms.find((r) => r.value === secret.area && r.value)?.label ?? '' }];
        await refreshAll();
        await discovery.refresh();
      } else {
        const b = getBridges().find((x) => x.id === f.bridge);
        problem[f.id] = b ? connectionProblem(b) : 'No answer.';
        open = f.id;
      }
    } catch (e) {
      problem[f.id] = errorMessage(e);
    } finally {
      busy = null;
    }
  }
  const summary = (d: DeviceItem) =>
    d.status === 'pairing'
      ? 'Joined, its details are being read'
      : [[d.manufacturer, d.model].filter((x) => x && x !== 'Unknown').join(' '), deviceSummary(getEntities().filter((e) => e.deviceId === d.id))].filter(Boolean).join(', ');
  const iconOf = (d: DeviceItem) => deviceIcon(getEntities().filter((e) => e.deviceId === d.id));
</script>

{#if fresh.length || services.length || added.length}
  <section class="fd" aria-label="Found">
    <h2>Found{#if fresh.length + services.length > 0}<span>{fresh.length + services.length}</span>{/if}</h2>
    <ul>
      {#each added as a (a.id)}
        <li class="fd-done" role="status">
          <Icon name="check" size={20} />
          <span class="fd-text"><b>{a.name}</b><small>{a.room ? `Added to ${a.room}` : 'Added'}</small></span>
          <Button size="sm" variant="ghost" onclick={() => (added = added.filter((x) => x !== a))}>OK</Button>
        </li>
      {/each}
      {#each fresh as d (d.id)}
        <li>
          <form onsubmit={(e) => { e.preventDefault(); void addDevice(d); }}>
            <Icon name={iconOf(d)} size={20} />
            <span class="fd-text"><b>{d.name}</b><small>{summary(d)}</small></span>
            {#if d.status !== 'pairing'}
              <span class="fd-fields">
              <span class="fd-in"><Input aria-label="Name of {d.name}" value={draft(d).name} oninput={(e: Event) => change(d, { name: (e.currentTarget as HTMLInputElement).value })} /></span>
              <span class="fd-in"><Select aria-label="Room of {d.name}" options={rooms} value={draft(d).area} onchange={(v: string) => change(d, { area: v })} /></span>
              <Button type="submit" variant="primary" loading={busy === d.id}>Add</Button>
              </span>
            {/if}
          </form>
          {#if problem[d.id]}<p class="fd-problem" role="alert">{problem[d.id]}</p>{/if}
        </li>
      {/each}
      {#each services as f (f.id)}
        <li>
          <form onsubmit={(e) => { e.preventDefault(); if (open === f.id) void connect(f); else start(f); }}>
            <Icon name="broadcast" size={20} />
            <span class="fd-text"><b>{f.name}</b><small>{f.detail}{f.needs === 'code' ? '' : `, ${f.host}`}</small></span>
            {#if open !== f.id}
              <Button variant="ghost" onclick={() => { discovery.hide(f.id); pushToast({ title: `${f.name} is hidden`, description: 'Add device shows it again.' }); }}>Ignore</Button>
              <Button type="submit" variant="secondary" loading={busy === f.id}>{f.needs === 'code' ? 'Pair' : 'Add'}</Button>
            {:else}
              <span class="fd-more">
                {#if f.bridge === 'esphome'}
                  <Input label="Name" bind:value={secret.name} required />
                  <Select label="Room" options={rooms} bind:value={secret.area} />
                {/if}
                {#if f.needs === 'key'}
                  <Input label="Encryption key" bind:value={secret.key} required autocomplete="off" hint="In the YAML of the board under api, encryption, key" />
                {:else if f.needs === 'login'}
                  <Input label="User" bind:value={secret.username} autocomplete="off" />
                  <Input label="Password" type="password" bind:value={secret.password} autocomplete="new-password" />
                {/if}
              </span>
              <span class="fd-acts">
                <Button variant="ghost" onclick={() => (open = null)}>Cancel</Button>
                <Button type="submit" variant="primary" loading={busy === f.id}>Connect {f.bridge === 'esphome' ? '' : integrationName(f.bridge)}</Button>
              </span>
            {/if}
          </form>
          {#if problem[f.id]}<p class="fd-problem" role="alert">{problem[f.id]}</p>{/if}
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .fd h2 { display: flex; gap: var(--space-2); margin: 0 0 var(--space-2); font-size: 16px; line-height: 24px; font-weight: 600; }
  .fd h2 span { color: var(--ink-muted); font-weight: 400; font-variant-numeric: tabular-nums; }
  .fd ul { list-style: none; margin: 0; padding: 0; border: 1px solid var(--line); border-radius: var(--radius-lg); overflow: hidden; }
  .fd li { padding: var(--space-3) var(--space-4); }
  .fd li + li { border-top: 1px solid var(--line); }
  .fd form, .fd-done { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-3); }
  .fd-done { color: var(--success); }
  .fd-text { flex: 1 1 220px; min-width: 0; color: var(--ink); }
  .fd-text b, .fd-text small { display: block; }
  .fd-text b { font-weight: 500; }
  .fd-text small { font-size: 13px; line-height: 18px; color: var(--ink-muted); }
  .fd-fields { flex: 1 1 400px; display: flex; justify-content: flex-end; gap: var(--space-3); }
  .fd-in { flex: 1 1 0; min-width: 0; max-width: 220px; }
  .fd-more { flex: 1 0 100%; display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: var(--space-3); padding-left: var(--space-8); }
  .fd-acts { flex: 1 0 100%; display: flex; justify-content: flex-end; gap: var(--space-2); }
  .fd-problem { margin: var(--space-2) 0 0 var(--space-8); font-size: 13px; line-height: 20px; color: var(--danger); }
  @media (max-width: 640px) { .fd-in { max-width: none; } .fd-more, .fd-problem { padding-left: 0; margin-left: 0; } }
</style>
