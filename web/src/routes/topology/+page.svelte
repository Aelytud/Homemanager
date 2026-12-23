<script lang="ts">
  import {
    Button,
    EmptyState,
    Icon,
    Input,
    Inspector,
    KeyValue,
    PageHeader,
    PageLayout,
    ResourceOverview,
    SignalBars,
    Status,
    type KeyValueItem,
    type ResourceItem,
    type Tone
  } from '@aelytud/kronos-ui';
  import { getAreas, getBridges, getDevices } from '$lib/state/home.svelte.js';
  import type { BridgeItem, DeviceItem, DeviceStatus } from '$lib/types/homemanager.js';

  const bridges = $derived(getBridges());
  const devices = $derived(getDevices());
  const areas = $derived(getAreas());
  const areaName = (id?: string | null) => areas.find((a) => a.id === id)?.name ?? 'No room';

  function shortName(d: DeviceItem): string {
    const a = areaName(d.areaId);
    const n = d.name.startsWith(`${a} `) ? d.name.slice(a.length + 1) : d.name;
    return n === d.name ? n : n.charAt(0).toUpperCase() + n.slice(1);
  }

  const TONE: Record<DeviceStatus, Tone> = {
    online: 'success',
    degraded: 'warning',
    offline: 'danger',
    pairing: 'info'
  };
  const WORD: Record<DeviceStatus, string> = {
    online: 'Online',
    degraded: 'Unstable',
    offline: 'Offline',
    pairing: 'Pairing'
  };

  /** A bridge that is switched off is not a fault. */
  const bridgeTone = (b: BridgeItem): Tone | undefined => (b.enabled === false ? undefined : TONE[b.status]);
  const bridgeWord = (b: BridgeItem) => (b.enabled === false ? 'Off' : WORD[b.status]);

  let query = $state('');
  let issues = $state(false);
  let selected = $state('');
  let folded = $state<string[]>([]);

  const weak = (d: DeviceItem) => typeof d.lqi === 'number' && d.lqi < 80;
  const lowBattery = (d: DeviceItem) => typeof d.batteryPct === 'number' && d.batteryPct <= 20;
  const problem = (d: DeviceItem) => d.status !== 'online' || weak(d) || lowBattery(d);

  const overviewItems = $derived.by<ResourceItem[]>(() => {
    const total = devices.length;
    const online = devices.filter((d) => d.status === 'online').length;
    const offline = devices.filter((d) => d.status === 'offline').length;

    const withSignal = devices.filter((d) => typeof d.lqi === 'number');
    const weakCount = withSignal.filter(weak).length;
    const goodSignal = withSignal.length - weakCount;

    const withBattery = devices.filter((d) => typeof d.batteryPct === 'number');
    const lowBat = withBattery.filter(lowBattery).length;
    const healthyBat = withBattery.length - lowBat;

    return [
      {
        label: 'Online devices',
        value: total ? online : null,
        total,
        caption: total ? `${online} of ${total} online` : 'No devices paired',
        detail: offline ? `${offline} offline` : 'All reachable',
        tone: offline > 0 ? 'warning' : 'success'
      },
      {
        label: 'Signal quality',
        value: withSignal.length ? goodSignal : null,
        total: withSignal.length,
        caption: withSignal.length
          ? `${goodSignal} of ${withSignal.length} strong or fair`
          : 'No signal telemetry',
        detail: weakCount ? `${weakCount} weak signal` : 'No weak links',
        tone: weakCount > 0 ? 'warning' : 'success'
      },
      {
        label: 'Battery health',
        value: withBattery.length ? healthyBat : null,
        total: withBattery.length,
        caption: withBattery.length
          ? `${healthyBat} of ${withBattery.length} above 20%`
          : 'No battery devices',
        detail: lowBat ? `${lowBat} low battery` : 'All charged',
        tone: lowBat > 0 ? 'warning' : 'success'
      }
    ];
  });

  const lanes = $derived.by(() => {
    const term = query.trim().toLowerCase();
    const groups = new Map<string, DeviceItem[]>(bridges.map((b) => [b.id, []]));
    for (const d of devices) {
      const key = groups.has(d.bridgeId) ? d.bridgeId : '';
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key)!.push(d);
    }
    return [...bridges, ...(groups.has('') ? [null] : [])].flatMap((b) => {
      const all = groups.get(b?.id ?? '') ?? [];
      const match = (b?.name ?? 'Unassigned').toLowerCase().includes(term);
      const rows = all
        .filter(
          (d) =>
            (!issues || problem(d) || !b || b.status !== 'online') &&
            (match ||
              [d.name, areaName(d.areaId), d.model, d.ieeeOrNodeId]
                .join(' ')
                .toLowerCase()
                .includes(term))
        )
        .sort((a, x) => Number(problem(x)) - Number(problem(a)) || a.name.localeCompare(x.name));
      return rows.length || (match && (!issues || b?.status !== 'online'))
        ? [{ b, rows, total: all.length }]
        : [];
    });
  });

  type Sel = { kind: 'hub' } | { kind: 'bridge'; b: BridgeItem } | { kind: 'device'; d: DeviceItem };
  const sel = $derived.by((): Sel | null => {
    if (selected === 'hub') return { kind: 'hub' };
    for (const { b, rows } of lanes) {
      if (b && selected === 'b-' + b.id) return { kind: 'bridge', b };
      const d = rows.find((item) => selected === 'd-' + item.id);
      if (d) return { kind: 'device', d };
    }
    return null;
  });

  const lqiWord = (q?: number | null) =>
    typeof q !== 'number' ? 'Unknown' : q >= 150 ? `Strong (${q})` : q >= 80 ? `Good (${q})` : `Weak (${q})`;

  const ago = (iso: string) => {
    const m = Math.round((Date.now() - new Date(iso).getTime()) / 60000);
    return m < 1 ? 'just now' : m < 60 ? `${m} min ago` : `${Math.round(m / 60)} h ago`;
  };

  function toggleIssues(): void {
    issues = !issues;
  }

  function onWindowKey(ev: KeyboardEvent): void {
    if (
      ev.key.toLowerCase() === 'y' &&
      !ev.metaKey &&
      !ev.ctrlKey &&
      !ev.altKey &&
      !document.activeElement?.matches('input, textarea, select')
    ) {
      ev.preventDefault();
      toggleIssues();
    }
  }

  const inspectorKv = $derived.by<KeyValueItem[]>(() => {
    if (!sel) return [];
    if (sel.kind === 'hub') {
      return [
        { label: 'Bridges', value: bridges.length },
        { label: 'Devices', value: devices.length }
      ];
    }
    if (sel.kind === 'bridge') {
      const b = sel.b;
      return [
        { label: 'Protocol', value: b.protocol },
        { label: 'Address', value: b.endpoint, mono: true },
        { label: 'Version', value: b.version, mono: true },
        { label: 'Devices', value: b.deviceCount }
      ];
    }
    const d = sel.d;
    const bridgeName = bridges.find((b) => b.id === d.bridgeId)?.name ?? 'Unassigned';
    return [
      { label: 'Bridge', value: bridgeName },
      { label: 'Protocol', value: d.protocol },
      { label: 'Room', value: areaName(d.areaId) },
      { label: 'Signal', value: lqiWord(d.lqi) },
      ...(typeof d.batteryPct === 'number' ? [{ label: 'Battery', value: `${d.batteryPct} %` }] : []),
      { label: 'Last seen', value: ago(d.lastSeen) },
      { label: 'Address', value: d.ieeeOrNodeId, mono: true, copy: true }
    ];
  });
</script>

<svelte:window onkeydown={onWindowKey} />

<PageLayout variant="split" class="tp">
  {#snippet header()}
    <PageHeader
      breadcrumbs={[{ label: 'Automation & devices' }]}
      title="Topology"
      description="Connections, signal quality and battery levels"
    />
  {/snippet}

  <ResourceOverview label="Device health" items={overviewItems} />

  <div class="u-toolbar tp-tools">
    <Button
      size="sm"
      variant={selected === 'hub' ? 'primary' : 'secondary'}
      onclick={() => (selected = selected === 'hub' ? '' : 'hub')}
    >
      <Icon name="home" size={14} />
      Homemanager
    </Button>
    <span class="u-muted u-type-small">
      {bridges.length} {bridges.length === 1 ? 'bridge' : 'bridges'} · {devices.length} {devices.length === 1 ? 'device' : 'devices'}
    </span>
    <span class="u-spacer"></span>
    <Input
      hotkey="f"
      type="search"
      placeholder="Device, room or bridge"
      aria-label="Filter topology"
      bind:value={query}
    />
    <Button
      size="sm"
      variant={issues ? 'primary' : 'secondary'}
      shortcut="Y"
      onclick={toggleIssues}
    >
      Issues only
    </Button>
  </div>

  {#if lanes.length === 0}
    <EmptyState
      align="start"
      title={bridges.length || devices.length ? 'No matching connections' : 'No bridges or devices connected'}
      description="Adjust the filter or inspect integrations in Settings."
    >
      {#snippet action()}
        {#if query || issues}
          <Button
            size="sm"
            variant="secondary"
            onclick={() => {
              query = '';
              issues = false;
            }}
          >
            Clear filters
          </Button>
        {/if}
      {/snippet}
    </EmptyState>
  {:else}
    <div class="tree">
      {#each lanes as { b, rows, total } (b?.id ?? '')}
        {@const id = b?.id ?? ''}
        {@const closed = folded.includes(id) && !query && !issues}
        <section>
          <div class="lane-head">
            {#if b}
              <button
                type="button"
                class="branch"
                aria-pressed={selected === 'b-' + b.id}
                onclick={() => (selected = 'b-' + b.id)}
              >
                <Icon name="router" size={16} />
                <strong>{b.name}</strong>
                <span class="branch-meta">{b.protocol} · {rows.length}/{total}</span>
                <Status tone={bridgeTone(b)}>{bridgeWord(b)}</Status>
              </button>
            {:else}
              <h2 class="unassigned-title">Unassigned devices</h2>
            {/if}
            {#if total && !query && !issues}
              <Button
                size="sm"
                variant="ghost"
                icon={closed ? 'chevron-right' : 'chevron-down'}
                label={(closed ? 'Expand ' : 'Collapse ') + (b?.name ?? 'unassigned devices')}
                onclick={() =>
                  (folded = closed ? folded.filter((k) => k !== id) : [...folded, id])}
              />
            {:else}
              <span class="fold-space" aria-hidden="true"></span>
            {/if}
          </div>

          {#if !closed}
            {#each rows as d (d.id)}
              <button
                type="button"
                class="device"
                aria-pressed={selected === 'd-' + d.id}
                onclick={() => (selected = 'd-' + d.id)}
              >
                <span class="device-name">
                  <strong>{shortName(d)}</strong>
                  <small>{areaName(d.areaId)}</small>
                </span>
                <span class="device-signal">
                  {#if typeof d.lqi === 'number'}<SignalBars lqi={d.lqi} />{/if}
                </span>
                <span class="device-bat" class:warn={lowBattery(d)}>
                  {#if typeof d.batteryPct === 'number'}
                    {d.batteryPct}%
                  {/if}
                </span>
                <Status tone={TONE[d.status]}>{WORD[d.status]}</Status>
              </button>
            {:else}
              <p class="u-muted u-type-small lane-empty">No devices connected</p>
            {/each}
          {/if}
        </section>
      {/each}
    </div>
  {/if}

  {#snippet inspector()}
    {#if sel}
      <Inspector
        title={sel.kind === 'hub' ? 'Homemanager' : sel.kind === 'bridge' ? sel.b.name : shortName(sel.d)}
        subtitle={sel.kind === 'hub'
          ? 'The hub talking to every bridge'
          : sel.kind === 'bridge'
            ? sel.b.detail
            : `${sel.d.manufacturer} ${sel.d.model}`}
        widthKey="homemanager-topology"
        onclose={() => (selected = '')}
      >
        {#snippet status()}
          {#if sel.kind === 'bridge'}
            <Status tone={bridgeTone(sel.b)}>{bridgeWord(sel.b)}</Status>
          {:else if sel.kind === 'device'}
            <Status tone={TONE[sel.d.status]}>{WORD[sel.d.status]}</Status>
          {/if}
        {/snippet}

        <KeyValue items={inspectorKv} />

        {#snippet actions()}
          {#if sel.kind === 'bridge'}
            <Button size="sm" variant="secondary" href="/settings?tab=integrations">
              Bridge settings
            </Button>
          {:else if sel.kind === 'device'}
            <Button size="sm" variant="secondary" href="/devices">
              All devices
            </Button>
          {/if}
        {/snippet}
      </Inspector>
    {/if}
  {/snippet}
</PageLayout>

<style>
  .tp-tools { gap: var(--space-3); }
  .tree {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    border-left: 1px solid var(--line-strong);
    margin-left: var(--space-3);
    padding-left: var(--space-5);
  }
  section { position: relative; }
  section::before,
  .device::before {
    content: '';
    position: absolute;
    top: 24px;
    left: calc(-1 * var(--space-5));
    width: var(--space-5);
    border-top: 1px solid var(--line-strong);
  }
  .lane-head {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1);
    border-radius: var(--radius-md);
    background: var(--bg-100);
    border: 1px solid var(--line);
  }
  /* Keeps the states in one column whether or not a lane can be folded. */
  .fold-space { flex: none; width: var(--control-md); }
  .unassigned-title { flex: 1; margin: 0; padding-left: var(--space-3); font-size: 14px; font-weight: 500; }
  .branch {
    flex: 1;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
    min-height: var(--row);
    padding: var(--space-2) var(--space-3);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .branch:hover { background: var(--hover); }
  .branch[aria-pressed='true'] { background: var(--bg-300); }
  .branch strong { font-size: 14px; font-weight: 500; }
  .branch-meta { flex: 1; min-width: 0; font-size: 13px; color: var(--ink-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .device > :global(.u-status) { justify-self: end; }
  .device {
    display: grid;
    align-items: center;
    gap: var(--space-3);
    grid-template-columns: minmax(0, 1fr) auto 48px 72px;
    position: relative;
    width: calc(100% - var(--space-6));
    margin-left: var(--space-6);
    margin-top: 2px;
    padding: var(--space-2) calc(var(--control-md) + var(--space-5)) var(--space-2) var(--space-3);
    border: 0;
    border-bottom: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
    font-variant-numeric: tabular-nums;
  }
  .device:hover { background: var(--hover); }
  .device[aria-pressed='true'] { background: var(--bg-300); }
  .device:last-child { border-bottom-color: transparent; }
  .device::before {
    top: -2px;
    left: calc(-1 * var(--space-6));
    width: var(--space-6);
    height: calc(100% + 2px);
    border: 0;
    border-left: 1px solid var(--line-strong);
    background: linear-gradient(var(--line-strong), var(--line-strong)) left center / var(--space-4) 1px no-repeat;
  }
  .device:last-child::before { height: 50%; background-position: left bottom; }
  .device-name { display: flex; flex-direction: column; min-width: 0; }
  .device-name strong { font-size: 14px; font-weight: 500; overflow-wrap: anywhere; }
  .device-name small { font-size: 12px; color: var(--ink-muted); }
  .device-signal,
  .device-bat { font-size: 13px; color: var(--ink-muted); white-space: nowrap; }
  .device-bat.warn { color: var(--warning); font-weight: 500; }
  .lane-empty { padding: var(--space-2) var(--space-3); }
</style>
