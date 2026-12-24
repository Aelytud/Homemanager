<script lang="ts">
  import {
    Button,
    EmptyState,
    Input,
    Inspector,
    KeyValue,
    PageHeader,
    PageLayout,
    ResourceOverview,
    Segmented,
    Select,
    SignalBars,
    Status,
    TOPO_NODE,
    Table,
    Topology,
    TopologyNode,
    layoutTree,
    topoNodeHeight,
    type IconName,
    type KeyValueItem,
    type RailIconName,
    type ResourceItem,
    type TableColumn,
    type TopoDetail,
    type TopoLink,
    type TopoZone,
    type Tone
  } from '@aelytud/kronos-ui';
  import { entityIcon } from '$lib/entity.js';
  import { getAreas, getBridges, getDevices, getEntities } from '$lib/state/home.svelte.js';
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
  let room = $state('');
  // A map needs width to be read; the choice made by hand stays for this browser.
  const VIEW_KEY = 'homemanager-topology-view';
  const small = matchMedia('(max-width: 720px)').matches;
  let view = $state<string>(localStorage.getItem(VIEW_KEY) ?? (small ? 'list' : 'map'));
  function setView(v: string): void {
    view = v;
    localStorage.setItem(VIEW_KEY, v);
  }
  let expanded = $state<string[]>([]);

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

  /** Switched off connections without devices say nothing about the network. */
  const shownBridges = $derived(bridges.filter((b) => b.enabled !== false || devices.some((d) => d.bridgeId === b.id)));
  const bridgeOf = (d: DeviceItem) => bridges.find((b) => b.id === d.bridgeId) ?? null;

  const shown = $derived.by(() => {
    const term = query.trim().toLowerCase();
    return devices
      .filter(
        (d) =>
          (!issues || problem(d)) &&
          (!room || (d.areaId ?? '') === (room === '-' ? '' : room)) &&
          [d.name, areaName(d.areaId), d.model, d.ieeeOrNodeId, bridgeOf(d)?.name ?? ''].join(' ').toLowerCase().includes(term)
      )
      .sort((a, x) => Number(problem(x)) - Number(problem(a)) || areaName(a.areaId).localeCompare(areaName(x.areaId)) || a.name.localeCompare(x.name));
  });
  const filtered = $derived(Boolean(query.trim() || issues || room));
  const roomOptions = $derived([
    { value: '', label: 'All rooms' },
    ...areas.filter((a) => devices.some((d) => d.areaId === a.id)).map((a) => ({ value: a.id, label: a.name })),
    ...(devices.some((d) => !d.areaId) ? [{ value: '-', label: 'No room' }] : [])
  ]);

  // The most telling entity gives a device its icon: what it switches before what it measures.
  const DOMAIN_RANK = ['light', 'climate', 'cover', 'lock', 'fan', 'switch', 'binary_sensor', 'power', 'sensor'];
  const rank = (domain: string) => (DOMAIN_RANK.indexOf(domain) + 1 || 99);
  const icons = $derived.by(() => {
    const out: Record<string, IconName | RailIconName> = {};
    for (const e of [...getEntities()].sort((a, x) => rank(x.domain) - rank(a.domain))) out[e.deviceId] = entityIcon(e);
    return out;
  });

  interface MapNode {
    id: string;
    parent: string | null;
    name: string;
    icon: IconName | RailIconName;
    kindLabel: string;
    sub?: string;
    tone?: Tone;
    word: string;
    count?: number;
    details: TopoDetail[];
  }
  const mapNodes = $derived.by<MapNode[]>(() => {
    const list: MapNode[] = [
      { id: 'hub', parent: null, name: 'Homemanager', icon: 'home', kindLabel: 'Hub', sub: `${devices.length} ${devices.length === 1 ? 'device' : 'devices'}`, word: 'Online', tone: 'success', details: [] }
    ];
    const used = new Set(shown.map((d) => d.bridgeId));
    for (const b of shownBridges) {
      if (filtered && !used.has(b.id) && !(issues && b.enabled !== false && b.status !== 'online')) continue;
      list.push({
        id: 'b-' + b.id,
        parent: 'hub',
        name: b.name,
        icon: 'router',
        kindLabel: 'Bridge',
        sub: b.protocol,
        tone: bridgeTone(b),
        word: bridgeWord(b),
        count: devices.filter((d) => d.bridgeId === b.id).length,
        details: [
          { label: 'Version', value: b.version || 'Unknown', mono: true },
          { label: 'Devices', value: String(b.deviceCount) },
          { label: 'Entities', value: String(b.entityCount) }
        ]
      });
    }
    if (shown.some((d) => !bridgeOf(d))) list.push({ id: 'b-', parent: 'hub', name: 'Unassigned', icon: 'router', kindLabel: 'No bridge', word: 'Unknown', details: [] });
    for (const d of shown) {
      const word = d.status !== 'online' ? WORD[d.status] : lowBattery(d) ? `Battery ${d.batteryPct} %` : weak(d) ? 'Weak signal' : WORD.online;
      list.push({
        id: 'd-' + d.id,
        parent: 'b-' + (bridgeOf(d)?.id ?? ''),
        name: shortName(d),
        icon: icons[d.id] ?? 'gauge',
        kindLabel: d.model || 'Device',
        sub: areaName(d.areaId),
        tone: d.status !== 'online' ? TONE[d.status] : problem(d) ? 'warning' : 'success',
        word,
        details: [
          ...(typeof d.lqi === 'number' ? [{ label: 'Signal', value: `${Math.round((d.lqi / 255) * 100)} %`, tone: weak(d) ? ('warning' as const) : undefined }] : []),
          ...(typeof d.batteryPct === 'number' ? [{ label: 'Battery', value: `${d.batteryPct} %`, tone: lowBattery(d) ? ('warning' as const) : undefined }] : []),
          { label: 'Last seen', value: ago(d.lastSeen) }
        ]
      });
    }
    return list;
  });
  const nodeById = $derived(new Map(mapNodes.map((n) => [n.id, n])));
  const layout = $derived(
    layoutTree(mapNodes, {
      nodeW: TOPO_NODE.w,
      nodeH: TOPO_NODE.h,
      heights: Object.fromEntries(mapNodes.map((n) => [n.id, topoNodeHeight(n.details.length, expanded.includes(n.id))])),
      colGap: 64,
      rowGap: 12,
      packCols: shown.length > 40 ? 5 : 3,
      packFrom: 4,
      packGap: 16
    })
  );
  const links = $derived<TopoLink[]>(
    layout.links.map((l) => {
      const from = nodeById.get(l.from);
      const group = l.to.startsWith('grp:');
      const members = group ? mapNodes.filter((n) => n.parent === l.from) : [];
      const to = nodeById.get(l.to);
      const tone = group ? from?.tone : to?.tone;
      return {
        ...l,
        speed: l.from === 'hub' ? '1g' : 'virtual',
        state: tone === 'danger' ? 'idle' : tone === 'warning' ? 'degraded' : 'active',
        title: group ? `${from?.name}: ${members.length} devices` : `${from?.name} to ${to?.name}`,
        note: group ? undefined : to?.word
      };
    })
  );
  const zones = $derived<TopoZone[]>(
    layout.groups.map((g) => {
      const bad = mapNodes.filter((n) => n.parent === g.parent && n.tone !== 'success').length;
      return { id: g.id, x: g.x, y: g.y, w: g.w, h: g.h, label: `${g.count} devices${bad ? `, ${bad} need attention` : ''}` };
    })
  );
  const toggle = (id: string) => (expanded = expanded.includes(id) ? expanded.filter((x) => x !== id) : [...expanded, id]);

  const columns: TableColumn<DeviceItem>[] = [
    { key: 'name', label: 'Device', sortValue: (d) => d.name, render: deviceName },
    { key: 'room', label: 'Room', optional: true, sortValue: (d) => areaName(d.areaId), text: (d) => areaName(d.areaId) },
    { key: 'bridge', label: 'Bridge', optional: true, sortValue: (d) => bridgeOf(d)?.name ?? '', text: (d) => bridgeOf(d)?.name ?? 'Unassigned' },
    { key: 'signal', label: 'Signal', optional: true, sortValue: (d) => d.lqi ?? -1, render: signal },
    { key: 'battery', label: 'Battery', num: true, sortValue: (d) => d.batteryPct ?? 101, render: battery },
    { key: 'status', label: 'Status', sortValue: (d) => WORD[d.status], render: state }
  ];

  type Sel = { kind: 'hub' } | { kind: 'bridge'; b: BridgeItem } | { kind: 'device'; d: DeviceItem };
  const sel = $derived.by((): Sel | null => {
    if (selected === 'hub') return { kind: 'hub' };
    const b = bridges.find((x) => selected === 'b-' + x.id);
    if (b) return { kind: 'bridge', b };
    const d = devices.find((x) => selected === 'd-' + x.id);
    return d ? { kind: 'device', d } : null;
  });

  const lqiWord = (q?: number | null) =>
    typeof q !== 'number' ? 'Unknown' : q >= 150 ? `Strong (${q})` : q >= 80 ? `Good (${q})` : `Weak (${q})`;

  const ago = (iso: string) => {
    const m = Math.round((Date.now() - new Date(iso).getTime()) / 60000);
    return m < 1 ? 'just now' : m < 60 ? `${m} min ago` : `${Math.round(m / 60)} h ago`;
  };

  function clearFilters(): void {
    query = '';
    room = '';
    issues = false;
  }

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

{#snippet deviceName(d: DeviceItem)}<span class="hm-cell"><b>{shortName(d)}</b><small>{[d.manufacturer, d.model].filter(Boolean).join(' ')}</small></span>{/snippet}
{#snippet signal(d: DeviceItem)}{#if typeof d.lqi === 'number'}<SignalBars lqi={d.lqi} />{/if}{/snippet}
{#snippet battery(d: DeviceItem)}{#if typeof d.batteryPct === 'number'}<span class:tp-low={lowBattery(d)}>{d.batteryPct} %</span>{/if}{/snippet}
{#snippet state(d: DeviceItem)}<Status tone={TONE[d.status]}>{WORD[d.status]}</Status>{/snippet}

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
    <Segmented value={view} onchange={setView} items={[{ value: 'map', label: 'Map' }, { value: 'list', label: 'List' }]} />
    <span class="u-spacer"></span>
    <Input hotkey="f" type="search" placeholder="Device, room or bridge" aria-label="Filter topology" bind:value={query} />
    {#if roomOptions.length > 2}<Select aria-label="Room" options={roomOptions} bind:value={room} />{/if}
    <Button variant={issues ? 'primary' : 'secondary'} shortcut="Y" aria-pressed={issues} onclick={toggleIssues}>Issues only</Button>
  </div>

  {#if filtered && shown.length === 0 && mapNodes.length < 2}
    <EmptyState align="start" title={issues && !query && !room ? 'No issues' : 'No matching devices'} description={issues && !query && !room ? 'Every device is reachable, with enough signal and battery.' : 'Nothing fits this filter.'}>
      {#snippet action()}<Button size="sm" variant="secondary" onclick={clearFilters}>Clear filters</Button>{/snippet}
    </EmptyState>
  {:else if !devices.length && !shownBridges.length}
    <EmptyState align="start" title="Nothing connected yet" description="Connect a bridge, for example Zigbee, and its devices show up here.">
      {#snippet action()}<Button size="sm" variant="secondary" href="/devices/add">Add devices</Button>{/snippet}
    </EmptyState>
  {:else if view === 'map'}
    <div class="tp-map">
      <Topology
        width={layout.width}
        height={layout.height}
        {links}
        {zones}
        fitKey="{mapNodes.length}:{room}:{issues}"
        activeNodeId={selected || null}
        legend={[
          { label: 'Reachable', speed: '1g', state: 'active' },
          { label: 'Weak signal, low battery or unstable', speed: '1g', state: 'degraded' },
          { label: 'Offline', speed: '1g', state: 'idle' }
        ]}
      >
        {#each mapNodes as n (n.id)}
          {@const p = layout.pos[n.id]}
          {#if p}
            <TopologyNode
              x={p.x}
              y={p.y}
              id={n.id}
              name={n.name}
              icon={n.icon}
              kindLabel={n.kindLabel}
              sub={n.sub}
              status={{ tone: n.tone, label: n.word }}
              count={n.count}
              details={n.details}
              expanded={expanded.includes(n.id)}
              ontoggle={() => toggle(n.id)}
              selected={selected === n.id}
              onclick={() => (selected = selected === n.id ? '' : n.id)}
            />
          {/if}
        {/each}
      </Topology>
    </div>
  {:else}
    <Table {columns} rows={shown} rowKey={(d) => d.id} selected={sel?.kind === 'device' ? sel.d.id : null} onrowclick={(d) => (selected = 'd-' + d.id)} />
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
            <Button size="sm" variant="secondary" href={`/devices?device=${encodeURIComponent(sel.d.id)}`}>
              Open in Devices
            </Button>
          {/if}
        {/snippet}
      </Inspector>
    {/if}
  {/snippet}
</PageLayout>

<style>
  .tp-tools { gap: var(--space-3); }
  .tp-map { display: flex; flex-direction: column; height: max(440px, calc(100dvh - 312px)); }
  .tp-low { color: var(--warning); font-weight: 500; }
</style>
