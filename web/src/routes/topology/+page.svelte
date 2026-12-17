<script lang="ts">
  import { Icon, PageHeader, Status, type Tone } from '@aelytud/kronos-ui';
  import { fly, fade } from 'svelte/transition';
  import { cubicOut } from 'svelte/easing';
  import { getAreas, getBridges, getDevices } from '$lib/state/home.svelte.js';
  import type { BridgeItem, DeviceItem, DeviceStatus } from '$lib/types/homemanager.js';

  const bridges = $derived(getBridges());
  const devices = $derived(getDevices());
  const areas = $derived(getAreas());
  const areaName = (id?: string | null) => areas.find((a) => a.id === id)?.name ?? 'No room';
  /** "Living room Ceiling" under "Living room" reads twice: drop the room from the name. */
  function shortName(d: DeviceItem): string {
    const a = areaName(d.areaId);
    const n = d.name.startsWith(`${a} `) ? d.name.slice(a.length + 1) : d.name;
    return n.charAt(0).toUpperCase() + n.slice(1);
  }

  const TONE: Record<DeviceStatus, Tone> = { online: 'success', degraded: 'warning', offline: 'danger', pairing: 'info' };
  const WORD: Record<DeviceStatus, string> = { online: 'Online', degraded: 'Unstable', offline: 'Offline', pairing: 'Pairing' };
  let query = $state('');
  let issues = $state(false);
  let selected = $state('');
  const weak = (d: DeviceItem) => typeof d.lqi === 'number' && d.lqi < 80;
  const problem = (d: DeviceItem) => d.status !== 'online' || weak(d) || (d.batteryPct ?? 100) <= 20;
  let folded = $state<string[]>([]);
  const health = $derived([
    { label: 'Online devices', count: devices.filter(d => d.status === 'online').length, tone: 'success' },
    { label: 'Offline devices', count: devices.filter(d => d.status === 'offline').length, tone: 'danger' },
    { label: 'Weak signal', count: devices.filter(weak).length, tone: 'warning' },
    { label: 'Low battery', count: devices.filter(d => (d.batteryPct ?? 100) <= 20).length, tone: 'warning' }
  ]);
  const lanes = $derived.by(() => {
    const term = query.trim().toLowerCase();
    const groups = new Map<string, DeviceItem[]>(bridges.map(b => [b.id, []]));
    for (const d of devices) {
      const key = groups.has(d.bridgeId) ? d.bridgeId : '';
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key)!.push(d);
    }
    return [...bridges, ...(groups.has('') ? [null] : [])].flatMap(b => {
      const all = groups.get(b?.id ?? '') ?? [];
      const match = (b?.name ?? 'Unassigned').toLowerCase().includes(term);
      const rows = all.filter(d => (!issues || problem(d) || !b || b.status !== 'online')
        && (match || [d.name, areaName(d.areaId), d.model, d.ieeeOrNodeId].join(' ').toLowerCase().includes(term)))
        .sort((a, b) => Number(problem(b)) - Number(problem(a)) || a.name.localeCompare(b.name));
      return rows.length || (match && (!issues || b?.status !== 'online')) ? [{ b, rows, total: all.length }] : [];
    });
  });
  type Sel = { kind: 'hub' } | { kind: 'bridge'; b: BridgeItem } | { kind: 'device'; d: DeviceItem };
  const sel = $derived.by((): Sel | null => {
    if (selected === 'hub') return { kind: 'hub' };
    for (const { b, rows } of lanes) {
      if (b && selected === 'b-' + b.id) return { kind: 'bridge', b };
      const d = rows.find(d => selected === 'd-' + d.id);
      if (d) return { kind: 'device', d };
    }
    return null;
  });
  function key(ev: KeyboardEvent): void {
    if (ev.key === 'Escape' && sel) {
      ev.preventDefault();
      selected = '';
    }
  }
  const lqiWord = (q?: number | null) => (typeof q !== 'number' ? 'Unknown' : q >= 150 ? `Strong (${q})` : q >= 80 ? `Good (${q})` : `Weak (${q})`);
  const ago = (iso: string) => {
    const m = Math.round((Date.now() - new Date(iso).getTime()) / 60000);
    return m < 1 ? 'just now' : m < 60 ? `${m} min ago` : `${Math.round(m / 60)} h ago`;
  };
</script>

<svelte:window onkeydown={key} />

<div class="u-main-col tp">
  <PageHeader breadcrumbs={[{ label: 'Home & Control' }]} title="Topology" description="Connections, signal quality and battery levels" />
  <div class="u-main-body tp-body">
    <div class="health" role="group" aria-label="Device health">
      {#each health as metric}
        <div data-tone={metric.count ? metric.tone : ''}>
          <span>{metric.label}</span><strong>{metric.count}</strong>
        </div>
      {/each}
    </div>
    <div class="tools">
      <button type="button" class="root" aria-pressed={selected === 'hub'} onclick={() => selected = 'hub'}>
        <Icon name="home" size={16} /> Homemanager
      </button>
      <span class="tp-count">{bridges.length} {bridges.length === 1 ? 'bridge' : 'bridges'} &middot; {devices.length} {devices.length === 1 ? 'device' : 'devices'}</span>
      <input aria-keyshortcuts="F" type="search" placeholder="Device, room or bridge" aria-label="Filter topology" bind:value={query} />
      <button type="button" aria-keyshortcuts="Y" aria-pressed={issues} onclick={() => issues = !issues}>Issues only</button>
    </div>
    <div class="tp-layout">
      <div class="tree">
        {#each lanes as { b, rows, total } (b?.id ?? '')}
          {@const id = b?.id ?? ''}
          {@const closed = folded.includes(id) && !query && !issues}
          <section>
            <div class="lane-head">
            {#if b}
              <button type="button" class="branch" aria-pressed={selected === 'b-' + b.id} onclick={() => selected = 'b-' + b.id}>
                <Icon name="router" size={16} /><strong>{b.name}</strong>
                <span>{b.protocol} &middot; {rows.length}/{total}</span>
                <Status tone={TONE[b.status]}>{WORD[b.status]}</Status>
              </button>
            {:else}
              <h2>Unassigned devices</h2>
            {/if}
            {#if total && !query && !issues}
              <button class="fold" type="button" aria-label={(closed ? 'Expand ' : 'Collapse ') + (b?.name ?? 'unassigned devices')} aria-expanded={!closed}
                onclick={() => folded = closed ? folded.filter(k => k !== id) : [...folded, id]}>
                <Icon name="chevron-right" size={16} />
              </button>
            {/if}
            </div>
            {#if !closed}
            {#each rows as d (d.id)}
              <button type="button" class="device" aria-pressed={selected === 'd-' + d.id} onclick={() => selected = 'd-' + d.id}>
                <strong>{shortName(d)}<small>{areaName(d.areaId)}</small></strong>
                <span class="meter" title={lqiWord(d.lqi)} class:warn={weak(d)}>
                  {#if typeof d.lqi === 'number'}
                    <i class="signal" aria-hidden="true">{#each [1, 80, 150, 210] as level, i}<i class:lit={d.lqi >= level} style:height={(i+1)*3+'px'}></i>{/each}</i>
                    LQI {d.lqi}
                  {:else}Unknown{/if}
                </span>
                <span class="meter" title="Battery" class:warn={(d.batteryPct ?? 100) <= 20}>
                  {#if typeof d.batteryPct === 'number'}
                    <i class="battery" aria-hidden="true"><i style:width={Math.max(0, Math.min(100, d.batteryPct))+'%'}></i></i>{d.batteryPct}%
                  {:else}&mdash;{/if}
                </span>
                <Status tone={TONE[d.status]}>{WORD[d.status]}</Status>
              </button>
            {:else}
              <p>No devices connected</p>
            {/each}
            {/if}
          </section>
        {:else}
          {#if query || issues}<button type="button" class="reset" onclick={() => { query = ''; issues = false; }}>Clear filters</button>{/if}
          <p>{bridges.length || devices.length ? 'No matching connections' : 'No bridges or devices connected'}</p>
        {/each}
      </div>
    {#if sel}
      <aside class="tp-card" aria-label="Details" in:fly={{ x: 12, duration: 180, easing: cubicOut }} out:fade={{ duration: 100 }}>
        <button type="button" class="tp-x" aria-label="Close details" onclick={() => (selected = '')}><Icon name="x" size={14} /></button>
        {#if sel.kind === 'hub'}
          <h2>Homemanager</h2>
          <p class="tp-sub">The hub. It talks to every bridge.</p>
          <dl>
            <dt>Bridges</dt><dd>{bridges.length}</dd>
            <dt>Devices</dt><dd>{devices.length}</dd>
          </dl>
        {:else if sel.kind === 'bridge'}
          {@const b = sel.b}
          <h2>{b.name}</h2>
          <p class="tp-sub">{b.detail}</p>
          <dl>
            <dt>State</dt><dd><Status tone={TONE[b.status]}>{WORD[b.status]}</Status></dd>
            <dt>Protocol</dt><dd>{b.protocol}</dd>
            <dt>Address</dt><dd class="is-mono">{b.endpoint}</dd>
            <dt>Version</dt><dd class="is-mono">{b.version}</dd>
            <dt>Devices</dt><dd>{b.deviceCount}</dd>
          </dl>
          <a class="tp-link" href="/settings">Bridge settings <Icon name="arrow-right" size={14} /></a>
        {:else}
          {@const d = sel.d}
          <h2>{shortName(d)}</h2>
          <p class="path">Homemanager &rsaquo; {bridges.find(b => b.id === d.bridgeId)?.name ?? 'Unassigned'} &rsaquo; {d.protocol}</p>
          <p class="tp-sub">{d.manufacturer} {d.model} · {areaName(d.areaId)}</p>
          <dl>
            <dt>State</dt><dd><Status tone={TONE[d.status]}>{WORD[d.status]}</Status></dd>
            <dt>Signal</dt><dd>{lqiWord(d.lqi)}</dd>
            {#if typeof d.batteryPct === 'number'}<dt>Battery</dt><dd>{d.batteryPct} %</dd>{/if}
            <dt>Last seen</dt><dd>{ago(d.lastSeen)}</dd>
            <dt>Address</dt><dd class="is-mono">{d.ieeeOrNodeId}</dd>
          </dl>
          <a class="tp-link" href="/devices">All devices <Icon name="arrow-right" size={14} /></a>
        {/if}
      </aside>
    {/if}
  </div>
  </div>
</div>

<style>
  .tp-body { container-type: inline-size; color: var(--ink); }
  .tools, .tp-layout, .branch, .root { display: flex; gap: 10px; align-items: center; }
  .tools { flex-wrap: wrap; }
  .tools, span, small, p { color: var(--ink-muted); font-size: 13px; }
  input, button { font: inherit; color: var(--ink); background: transparent; border: 0; border-radius: var(--radius-md); padding: 9px 14px; transition: background-color var(--dur-1) var(--ease-out), box-shadow var(--dur-1) var(--ease-out), color var(--dur-1) var(--ease-out); }
  .tools input { height: var(--control-md, 34px); padding: 0 12px; margin-left: auto; max-width: 100%; background: var(--bg-000); box-shadow: inset 0 0 0 1px var(--line-strong); }
  .tools button { height: var(--control-md, 34px); padding: 0 12px; background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line); }
  .tp-count { padding: 0 4px; }
  button { cursor: pointer; text-align: left; }
  button:hover { background: var(--bg-200); }
  button[aria-pressed=true] { background: var(--bg-200); color: var(--ink); box-shadow: inset 0 0 0 1px var(--line-strong); }
  .tools button[aria-pressed=true] { font-weight: 500; }
  .tp-layout { align-items: flex-start; gap: 24px; }
  .tree { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 16px; border-left: 1px solid var(--line-strong); margin-left: 14px; padding-left: 20px; }
  section { position: relative; }
  section::before, .device::before { content: ''; position: absolute; top: 27px; left: -20px; width: 20px; border-top: 1px solid var(--line-strong); }
  .branch { flex: 1; flex-wrap: wrap; min-width: 0; min-height: 44px; padding: 10px 14px; }
  .branch span { margin-right: auto; }
  strong, h2 { font-weight: 550; font-size: 14px; overflow-wrap: anywhere; }
  .device { display: grid; align-items: center; gap: 12px; grid-template-columns: minmax(0,1fr) 92px 74px 90px; position: relative; width: calc(100% - 28px); margin-left: 28px; margin-top: 2px; padding: 10px 14px; border-radius: var(--radius-sm); border-bottom: 1px solid var(--line); font-variant-numeric: tabular-nums; }
  .device:last-child { border-bottom-color: transparent; }
  .device::before { top: -2px; left: -28px; width: 28px; height: calc(100% + 2px); border: 0; border-left: 1px solid var(--line-strong); background: linear-gradient(var(--line-strong),var(--line-strong)) left center / 18px 1px no-repeat; }
  .device:last-child::before { height: 50%; background-position: left bottom; }
  small { display: block; margin-top: 2px; font-weight: 400; }
  .warn { color: var(--warning); }
  .tp-card { position: sticky; top: 16px; z-index: 5; flex: none; width: 300px; padding: 20px; border-radius: var(--radius-lg); background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line-strong), 0 12px 32px rgb(0 0 0 / 0.25); }
  .tp-card h2 { margin: 0 32px 4px 0; font-size: 16px; font-weight: 600; }
  .tp-sub { margin: 0 0 16px; font-size: 13px; color: var(--ink-muted); }
  .tp-card dl { display: grid; grid-template-columns: auto 1fr; gap: 10px 16px; margin: 0 0 16px; font-size: 13px; }
  .tp-card dt { color: var(--ink-muted); }
  .tp-card dd { margin: 0; text-align: right; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tp-card .is-mono { font-family: var(--font-mono); font-size: 12px; }
  .tp-x { position: absolute; top: 12px; right: 12px; display: grid; place-items: center; width: 28px; height: 28px; padding: 0; border: 0; border-radius: 6px; background: none; color: var(--ink-muted); cursor: pointer; }
  .tp-x:hover { background: var(--bg-200); color: var(--ink); }
  .tp-link { display: inline-flex; align-items: center; gap: 6px; font-size: 13px; color: var(--ink); text-decoration: none; }
  .tp-link:hover :global(svg) { translate: 2px 0; }
  .tp-link :global(svg) { transition: translate 140ms ease; }

  .health { display: grid; grid-template-columns: repeat(4, 1fr); border: 1px solid var(--line); background: var(--bg-100); border-radius: var(--radius-lg); overflow: hidden; }
  .health div { display: grid; padding: 16px 20px; gap: 6px; border-inline-start: 1px solid var(--line); }
  .health div:first-child { border-inline-start: none; }
  .health strong { font-size: 26px; font-weight: 550; letter-spacing: -0.035em; font-variant-numeric: tabular-nums; }
  [data-tone=success] strong { color: var(--success); }
  [data-tone=warning] strong { color: var(--warning); }
  [data-tone=danger] strong { color: var(--danger); }
  .lane-head { display: flex; align-items: center; gap: 4px; padding: 4px; border-radius: var(--radius-md); background: var(--bg-100); border: 1px solid var(--line); }
  .lane-head h2 { flex: 1; padding-left: 10px; font-size: 14px; }
  .branch strong { flex: 1; min-width: 88px; }
  .fold { display: grid; place-items: center; padding: 9px; }
  .fold[aria-expanded=true] :global(svg) { transform: rotate(90deg); }
  .meter { display: inline-flex; align-items: center; gap: 7px; font-size: 12px; white-space: nowrap; }
  .signal { display: flex; align-items: end; gap: 2px; }
  .signal i { width: 3px; border-radius: 1px; background: var(--line-strong); }
  .signal .lit { background: currentColor; }
  .battery { width: 17px; height: 10px; border: 1px solid currentColor; border-radius: 3px; padding: 1px; position: relative; }
  .battery i { display: block; height: 100%; background: currentColor; }
  .battery::after { content: ''; position: absolute; right: -3px; top: 2px; width: 2px; height: 4px; background: currentColor; }
  .path { font-size: 12px; overflow-wrap: anywhere; }
  .tp-card dd.is-mono { white-space: normal; overflow-wrap: anywhere; user-select: all; }
  .reset { align-self: start; background: var(--bg-100); }
  .device[aria-pressed=true], .branch[aria-pressed=true] { background: color-mix(in srgb, var(--focus) 9%, var(--bg-100)); box-shadow: inset 0 0 0 1px var(--focus); }
  @container (max-width: 930px) {
    .tp-layout { flex-direction: column; align-items: stretch; }
    .tp-card { order: -1; position: sticky; top: 0; width: auto; max-height: 45dvh; overflow: auto; }
  }
  @container (max-width: 600px) {
    .health { grid-template-columns: repeat(2, 1fr); }
    .health div { padding: 12px; }
    .health div:nth-child(odd) { border-inline-start: none; }
    .health div:nth-child(n+3) { border-top: 1px solid var(--line); }
    .health strong { font-size: 21px; }
    section::before { left: -12px; width: 12px; }
    .tree { margin-left: 0; padding-left: 12px; }
    .device { gap: 5px 10px; width: calc(100% - 16px); margin-left: 16px; }
    .device::before { left: -16px; width: 16px; background-size: 12px 1px; }
    .device strong { grid-column: 1 / -1; }
    .device .meter { grid-row: 2; }
    .device { grid-template-columns: 1fr auto auto; padding-inline: 8px; }
    .tools input { margin: 0; width: 100%; }
  }
  @container (max-width: 340px) {
    .device { grid-template-columns: 1fr auto; }
    .device .meter { grid-row: auto; }
    .device .meter + .meter { grid-column: 1; }
    .device > :global(:last-child) { grid-column: 2; grid-row: 2 / span 2; }
    .tp-card { padding: 14px; }
  }
</style>
