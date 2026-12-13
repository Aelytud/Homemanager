<script lang="ts">
  import {
    AreaChart,
    Badge,
    Button,
    EntityTile,
    FilterBar,
    Inspector,
    Table,
    applyFilters,
    type ActiveFilter,
    type TableColumn,
    KeyValue,
    PageHeader,
    Segmented,
    Slider,
    Status,
    Icon,
    ThermostatDial,
  } from '@aelytud/kronos-ui';
  import { page } from '$app/state';
  import DeviceTile from '$lib/tiles/DeviceTile.svelte';
  import { protocolTone } from '$lib/types/homemanager.js';
  import { entityIcon, isOn, stateText, toggleCommand } from '$lib/entity.js';
  import { api } from '$lib/api/client.js';
  import { session } from '$lib/state/session.svelte.js';
  import {
    getAreas,
    getDevices,
    getEntities,
    sendCommand
  } from '$lib/state/home.svelte.js';
  import type { DeviceItem, EntityItem } from '$lib/types/homemanager.js';

  let query = $state('');
  let view = $state<'tiles' | 'table'>('tiles');
  let selection = $state<(string | number)[]>([]);
  let selectedEntityId = $state<string | null>(null);
  let historyPoints = $state<number[]>([]);
  let historyLabels = $state<string[]>([]);

  const areas = $derived(getAreas());
  const devices = $derived(getDevices());
  const entities = $derived(getEntities());
  const canControl = $derived(session.can('devices.control'));

  const deviceById = $derived(new Map(devices.map((d) => [d.id, d])));
  const areaById = $derived(new Map(areas.map((a) => [a.id, a])));

  // Links from the Home chips and room cards: /devices?area=office, ?domain=light
  let filters = $state<ActiveFilter[]>(
    [
      page.url.searchParams.get('area') ? { field: 'area', op: 'is' as const, value: page.url.searchParams.get('area') ?? '' } : null,
      page.url.searchParams.get('domain') ? { field: 'domain', op: 'is' as const, value: page.url.searchParams.get('domain') ?? '' } : null
    ].filter((f) => f !== null)
  );

  const DOMAINS = ['light', 'switch', 'climate', 'sensor', 'binary_sensor', 'lock', 'cover', 'fan', 'power'];
  const filterFields = $derived([
    { key: 'area', label: 'Room', options: areas.map((a) => ({ value: a.id, label: a.name })) },
    { key: 'domain', label: 'Type', options: DOMAINS.map((d) => ({ value: d, label: d.replace('_', ' ') })) },
    { key: 'protocol', label: 'Protocol', options: ['zigbee', 'matter', 'esphome', 'mqtt', 'zwave'].map((p) => ({ value: p, label: p })) },
    { key: 'status', label: 'Device status', options: ['online', 'degraded', 'offline'].map((p) => ({ value: p, label: p })) }
  ]);

  function field(e: EntityItem, f: string): unknown {
    if (f === 'area') return e.areaId;
    if (f === 'status') return deviceById.get(e.deviceId)?.status;
    if (f === 'room') return areaById.get(e.areaId ?? '')?.name;
    return (e as unknown as Record<string, unknown>)[f];
  }

  const filteredEntities = $derived(applyFilters(entities, filters, field, query, ['name', 'id', 'protocol', 'room']));

  const columns: TableColumn<EntityItem>[] = [
    { key: 'name', label: 'Name', sortable: true, render: nameCell },
    { key: 'room', label: 'Room', sortable: true, text: (e) => areaById.get(e.areaId ?? '')?.name ?? '—', sortValue: (e) => areaById.get(e.areaId ?? '')?.name ?? '' },
    { key: 'state', label: 'State', text: (e) => stateText(e), live: true },
    { key: 'protocol', label: 'Protocol', mono: true, optional: true },
    { key: 'battery', label: 'Battery', num: true, optional: true, sortable: true, text: (e) => (deviceById.get(e.deviceId)?.batteryPct != null ? `${deviceById.get(e.deviceId)?.batteryPct} %` : '—'), sortValue: (e) => deviceById.get(e.deviceId)?.batteryPct ?? 999 },
    { key: 'status', label: 'Device', render: statusCell }
  ];

  async function bulk(on: boolean): Promise<void> {
    const targets = entities.filter((e) => selection.includes(e.id) && ['light', 'switch', 'fan'].includes(e.domain));
    await Promise.allSettled(targets.map((e) => sendCommand(e.id, on ? 'turn_on' : 'turn_off')));
    selection = [];
  }

  const groupedByRoom = $derived.by(() => {
    const groups = new Map<string, { label: string; entities: EntityItem[] }>();
    for (const e of filteredEntities) {
      const key = e.areaId ?? '_unassigned';
      const label = areaById.get(key)?.name ?? 'Unassigned';
      const entry = groups.get(key) ?? { label, entities: [] };
      entry.entities.push(e);
      groups.set(key, entry);
    }
    return [...groups.entries()];
  });

  const selectedEntity = $derived(
    entities.find((e) => e.id === selectedEntityId) ?? null
  );
  const selectedDevice = $derived<DeviceItem | null>(
    selectedEntity ? deviceById.get(selectedEntity.deviceId) ?? null : null
  );

  $effect(() => {
    if (!selectedEntity) {
      historyPoints = [];
      historyLabels = [];
      return;
    }
    void api
      .get<{ points: Array<{ recordedAt: string; numericValue?: number | null }> }>(
        `/api/v1/entities/${selectedEntity.id}/history?range=24h`
      )
      .then((res) => {
        historyPoints = res.points
          .map((p) => p.numericValue ?? 0)
          .slice(-48);
        historyLabels = res.points
          .slice(-48)
          .map((p) => p.recordedAt.slice(11, 16));
      })
      .catch(() => {
        historyPoints = [];
      });
  });

  function tileKind(e: EntityItem): 'toggle' | 'dimmer' | 'sensor' {
    if (e.capabilities.includes('brightness')) return 'dimmer';
    if (['light', 'switch', 'fan', 'lock', 'cover'].includes(e.domain)) return 'toggle';
    return 'sensor';
  }

  async function toggleEntity(e: EntityItem, next: boolean): Promise<void> {
    if (!canControl) return;
    const c = toggleCommand(e, next);
    await sendCommand(e.id, c.action, c.params);
  }

  async function setLights(lights: EntityItem[], on: boolean): Promise<void> {
    if (!canControl) return;
    await Promise.all(lights.map((e) => sendCommand(e.id, on ? 'turn_on' : 'turn_off'))).catch(() => undefined);
  }
</script>

{#snippet nameCell(e: EntityItem)}
  <button type="button" class="dv-name" onclick={() => (selectedEntityId = e.id)}>
    <span class="dv-icon" class:is-on={isOn(e)}><Icon name={entityIcon(e)} size={16} /></span>
    <span>{e.name}<span class="u-muted u-mono dv-id">{e.id}</span></span>
  </button>
{/snippet}

{#snippet statusCell(e: EntityItem)}
  {@const d = deviceById.get(e.deviceId)}
  <Status tone={d?.status === 'online' ? 'success' : d?.status === 'offline' ? 'danger' : 'warning'}>{d?.status ?? '—'}</Status>
{/snippet}

<div style="display: flex; flex: 1; min-width: 0; min-height: 0">
  <div class="u-main-col">
    <PageHeader
      breadcrumbs={[{ label: 'Home & Control' }]}
      title="Devices & entities"
      description="Control lights, climate, blinds, locks, and sensors organized by room."
      meta={[
        { value: devices.length, label: 'devices' },
        { value: entities.length, label: 'entities' },
        { value: areas.length, label: 'rooms' }
      ]}
    />

    <div class="u-main-body" style="padding: 0 var(--space-6) var(--space-8); display: flex; flex-direction: column; gap: var(--space-5)">
      <FilterBar
        fields={filterFields}
        bind:filters
        bind:search={query}
        searchPlaceholder="Search name, id or protocol"
        summary={`${filteredEntities.length} of ${entities.length}`}
      >
        {#snippet actions()}
          <Segmented value={view} items={[{ value: 'tiles', label: 'Tiles' }, { value: 'table', label: 'Table' }]} onchange={(v) => (view = v as 'tiles' | 'table')} />
        {/snippet}
      </FilterBar>

      {#if view === 'table'}
        <Table {columns} rows={filteredEntities} selectable bind:selection onrowclick={(e) => (selectedEntityId = e.id)} selected={selectedEntityId}>
          {#snippet bulkActions()}
            <Button size="sm" disabled={!canControl} onclick={() => void bulk(true)}>Turn on</Button>
            <Button size="sm" disabled={!canControl} onclick={() => void bulk(false)}>Turn off</Button>
          {/snippet}
          {#snippet empty()}No device matches these filters.{/snippet}
        </Table>
      {:else}
      {#each groupedByRoom as [roomId, group] (roomId)}
        {@const lights = group.entities.filter((e) => e.domain === 'light')}
        <section class="dv-room">
          <div class="dv-room-top">
            <h2 class="dv-room-h">{group.label} <span>{group.entities.length}</span></h2>
            {#if lights.length && canControl}
              <div class="dv-room-actions">
                <Button size="sm" variant="ghost" icon="lightbulb" onclick={() => void setLights(lights, true)}>All on</Button>
                <Button size="sm" variant="ghost" onclick={() => void setLights(lights, false)}>All off</Button>
              </div>
            {/if}
          </div>
          <div class="dv-grid">
            {#each group.entities as entity (entity.id)}
              <div class="dv-cell" class:is-wide={(entity.domain === 'light' && entity.capabilities.includes('brightness')) || entity.domain === 'climate'}>
                <DeviceTile {entity} fill />
                <button type="button" class="dv-more" aria-label="Details for {entity.name}" onclick={() => (selectedEntityId = entity.id)}><Icon name="more" size={16} /></button>
              </div>
            {/each}
          </div>
        </section>
      {/each}
      {/if}
    </div>
  </div>

  {#if selectedEntity}
    <Inspector
      title={selectedEntity.name}
      subtitle={`${selectedEntity.id} · ${selectedEntity.protocol}`}
      key={selectedEntity.id}
      onclose={() => (selectedEntityId = null)}
    >
      {#snippet status()}
        <Status tone={selectedDevice?.status === 'online' ? 'success' : 'warning'}>
          {selectedDevice?.status ?? 'online'}
        </Status>
        <Badge tone={protocolTone(selectedEntity.protocol)} dot>{selectedEntity.protocol}</Badge>
      {/snippet}

      <div style="display: flex; flex-direction: column; gap: var(--space-4)">
        {#if selectedEntity.domain === 'climate'}
          <ThermostatDial
            target={selectedEntity.numericValue ?? 21}
            current={entities.find((e) => e.id === 'sensor.office_temperature')?.numericValue ?? null}
            unit="°C"
            onchange={(t) =>
              void (canControl && sendCommand(selectedEntity.id, 'set_temperature', { temperature: t }))}
          />
        {:else if selectedEntity.domain === 'cover'}
          {#if canControl}
            <Slider
              label="Position (%)"
              value={selectedEntity.numericValue ?? 0}
              min={0}
              max={100}
              onchange={(pos) =>
                void sendCommand(selectedEntity.id, 'set_position', { position: pos })}
            />
          {/if}
        {:else if selectedEntity.capabilities.includes('brightness')}
          {#if canControl}
            <Slider
              label="Brightness (%)"
              value={selectedEntity.numericValue ?? 0}
              min={0}
              max={100}
              onchange={(b) =>
                void sendCommand(selectedEntity.id, 'set_brightness', { brightness: b })}
            />
          {/if}
        {/if}

        {#if selectedEntity.domain === 'lock'}
          <div style="display: flex; gap: var(--space-2)">
            <Button
              size="sm"
              variant="secondary"
              disabled={!canControl}
              onclick={() => void sendCommand(selectedEntity.id, 'lock')}
            >
              Lock
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={!canControl}
              onclick={() => void sendCommand(selectedEntity.id, 'unlock')}
            >
              Unlock
            </Button>
          </div>
        {/if}

        <KeyValue
          items={[
            { label: 'State', value: `${selectedEntity.state}${selectedEntity.unit ? ` ${selectedEntity.unit}` : ''}` },
            { label: 'Bridge', value: selectedEntity.bridgeId, mono: true },
            { label: 'Manufacturer', value: selectedDevice?.manufacturer ?? '—' },
            { label: 'Model', value: selectedDevice?.model ?? '—' },
            { label: 'Address', value: selectedDevice?.ieeeOrNodeId ?? '—', mono: true },
            { label: 'LQI', value: selectedDevice?.lqi != null ? `${selectedDevice.lqi}` : '—' }
          ]}
        />

        {#if historyPoints.length > 1}
          <AreaChart
            label="24h trend"
            series={[{ name: selectedEntity.name, color: selectedEntity.domain === 'power' ? 'amber' : selectedEntity.domain === 'climate' ? 'orange' : 'sky', data: historyPoints }]}
            labels={historyLabels}
            unit={selectedEntity.unit ?? ''}
            height={170}
            fill
            toolbar
            exportable
            legend={false}
          />
        {/if}
      </div>
    </Inspector>
  {/if}
</div>

<style>
  .dv-room { display: flex; flex-direction: column; gap: var(--space-3); margin-top: var(--space-4); }
  .dv-room + .dv-room { margin-top: var(--space-6); }
  .dv-room-h { display: flex; align-items: baseline; gap: var(--space-2); margin: 0; font-size: 18px; font-weight: 650; }
  .dv-room-top { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2); }
  .dv-room-actions { display: flex; gap: 4px; }
  .dv-grid { display: grid; grid-auto-flow: dense; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); grid-auto-rows: minmax(132px, auto); gap: 10px; }
  .dv-cell { position: relative; }
  .dv-cell.is-wide { grid-column: span 2; }
  .dv-more { position: absolute; top: 10px; right: 10px; display: grid; place-items: center; width: 30px; height: 30px; border: 0; border-radius: 50%; background: none; color: var(--ink-subtle); cursor: pointer; opacity: 0; transition: opacity 120ms ease; }
  .dv-cell.is-wide .dv-more { top: auto; bottom: 10px; }
  .dv-cell:hover .dv-more, .dv-more:focus-visible { opacity: 1; }
  .dv-more:hover { background: var(--bg-200); color: var(--ink); }
  .dv-more:focus-visible { outline: 2px solid var(--focus); }
  @media (hover: none) { .dv-more { opacity: 1; } }
  .dv-room-h span { font-size: 12px; font-weight: 400; color: var(--ink-subtle); font-variant-numeric: tabular-nums; }
  .dv-name { display: inline-flex; align-items: center; gap: var(--space-3); padding: 0; border: 0; background: none; color: var(--ink); font: inherit; font-weight: 500; text-align: left; cursor: pointer; }
  .dv-name:hover { text-decoration: underline; text-underline-offset: 3px; }
  .dv-id { margin-left: var(--space-2); font-size: 12px; font-weight: 400; }
  .dv-icon { display: grid; place-items: center; width: 28px; height: 28px; flex: none; border-radius: 50%; background: var(--bg-200); color: var(--ink-muted); }
  .dv-icon.is-on { color: var(--warning); }
</style>
