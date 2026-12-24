<script lang="ts">
  import {
    AreaChart,
    Badge,
    Button,
    ConfirmDialog,
    FilterBar,
    Icon,
    Input,
    Inspector,
    KeyValue,
    PageHeader,
    PageLayout,
    Select,
    Slider,
    Status,
    Table,
    ThermostatDial,
    applyFilters,
    errorMessage,
    pushToast,
    type ActiveFilter,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { page } from '$app/state';
  import { protocolTone } from '$lib/types/homemanager.js';
  import {
    entityBrightness,
    entityCurrentTemp,
    entityIcon,
    entityPosition,
    entityTargetTemp,
    isOn,
    stateText
  } from '$lib/entity.js';
  import { api } from '$lib/api/client.js';
  import { session } from '$lib/state/session.svelte.js';
  import {
    getAreas,
    getDevices,
    getEntities,
    removeDevice,
    removeEntity,
    sendCommand,
    updateDevice,
    updateEntity
  } from '$lib/state/home.svelte.js';
  import type { DeviceItem, EntityItem } from '$lib/types/homemanager.js';

  let query = $state('');
  let selection = $state<(string | number)[]>([]);
  let selectedEntityId = $state<string | null>(null);
  // The topology links to a device; its first entity opens.
  const linkedDevice = page.url.searchParams.get('device');
  let linkUsed = false;
  $effect(() => {
    if (!linkedDevice || linkUsed) return;
    const first = entities.find((e) => e.deviceId === linkedDevice);
    if (!first) return;
    linkUsed = true;
    selectedEntityId = first.id;
  });
  let historyPoints = $state<number[]>([]);
  let historyLabels = $state<string[]>([]);

  const areas = $derived(getAreas());
  const devices = $derived(getDevices());
  const entities = $derived(getEntities());
  const canControl = $derived(session.can('devices.control'));
  const canManageDevices = $derived(session.can('devices.manage'));
  const canManageEnergy = $derived(session.can('energy.manage'));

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
    { key: 'protocol', label: 'Protocol', options: ['zigbee', 'matter', 'esphome', 'mqtt', 'zwave', 'nut'].map((p) => ({ value: p, label: p })) },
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
    { key: 'room', label: 'Room', sortable: true, text: (e) => areaById.get(e.areaId ?? '')?.name ?? 'No room', sortValue: (e) => areaById.get(e.areaId ?? '')?.name ?? '' },
    { key: 'state', label: 'State', text: (e) => stateText(e), live: true },
    { key: 'protocol', label: 'Protocol', mono: true, optional: true },
    { key: 'battery', label: 'Battery', num: true, optional: true, sortable: true, text: (e) => (deviceById.get(e.deviceId)?.batteryPct != null ? `${deviceById.get(e.deviceId)?.batteryPct} %` : ''), sortValue: (e) => deviceById.get(e.deviceId)?.batteryPct ?? 999 },
    { key: 'status', label: 'Device', render: statusCell }
  ];

  async function bulk(on: boolean): Promise<void> {
    const targets = entities.filter((e) => selection.includes(e.id) && ['light', 'switch', 'fan'].includes(e.domain));
    await Promise.allSettled(targets.map((e) => sendCommand(e.id, on ? 'turn_on' : 'turn_off')));
    selection = [];
  }

  const selectedEntity = $derived(
    entities.find((e) => e.id === selectedEntityId) ?? null
  );
  const selectedDevice = $derived<DeviceItem | null>(
    selectedEntity ? deviceById.get(selectedEntity.deviceId) ?? null : null
  );

  let editEntityName = $state('');
  let editEntityArea = $state('');
  let editEnergyRole = $state('');
  let savingEntity = $state(false);
  let editDeviceName = $state('');
  let editDeviceArea = $state('');
  let savingDevice = $state(false);
  let deleteEntityOpen = $state(false);
  let deleteDeviceOpen = $state(false);
  let syncedId = $state<string | null>(null);

  $effect(() => {
    const id = selectedEntity?.id ?? null;
    if (id !== syncedId) {
      syncedId = id;
      if (selectedEntity) {
        editEntityName = selectedEntity.name;
        editEntityArea = selectedEntity.areaId ?? '';
        editEnergyRole = String(selectedEntity.attributes.energy_role ?? '');
      }
      if (selectedDevice) {
        editDeviceName = selectedDevice.name;
        editDeviceArea = selectedDevice.areaId ?? '';
      }
    }
  });

  const areaOptions = $derived([
    { value: '', label: 'Unassigned' },
    ...areas.map((a) => ({ value: a.id, label: a.name }))
  ]);

  const energyRoleOptions = [
    { value: '', label: 'None (device meter)' },
    { value: 'home', label: 'Home total power' },
    { value: 'solar', label: 'Solar generation' },
    { value: 'grid', label: 'Grid meter' },
    { value: 'battery', label: 'Solar or house battery: power (+ gives, − charges)' },
    { value: 'battery_soc', label: 'Solar or house battery: charge (%)' }
  ];

  async function saveEntityMeta(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!selectedEntity) return;
    savingEntity = true;
    try {
      const body: { name?: string; areaId?: string | null; energyRole?: string | null } = {};
      if (canManageDevices) {
        body.name = editEntityName.trim();
        body.areaId = editEntityArea || null;
      }
      if (canManageEnergy && (selectedEntity.domain === 'sensor' || selectedEntity.domain === 'power')) {
        body.energyRole = editEnergyRole || null;
      }
      await updateEntity(selectedEntity.id, body);
      pushToast({ title: 'Entity updated', tone: 'success' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingEntity = false;
    }
  }

  async function saveDeviceMeta(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!selectedDevice || !canManageDevices) return;
    savingDevice = true;
    try {
      await updateDevice(selectedDevice.id, {
        name: editDeviceName.trim(),
        areaId: editDeviceArea || null
      });
      pushToast({ title: 'Device updated', tone: 'success' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingDevice = false;
    }
  }

  async function confirmRemoveEntity(): Promise<void> {
    if (!selectedEntity) return;
    const id = selectedEntity.id;
    try {
      await removeEntity(id);
      selectedEntityId = null;
      pushToast({ title: 'Entity removed', tone: 'info' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      deleteEntityOpen = false;
    }
  }

  async function confirmRemoveDevice(): Promise<void> {
    if (!selectedDevice) return;
    const id = selectedDevice.id;
    try {
      await removeDevice(id);
      selectedEntityId = null;
      pushToast({ title: 'Device removed', tone: 'info' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      deleteDeviceOpen = false;
    }
  }

  $effect(() => {
    if (!selectedEntity) {
      historyPoints = [];
      historyLabels = [];
      return;
    }
    let cancelled = false;
    void api
      .get<{ points: Array<{ recordedAt: string; numericValue?: number | null }> }>(
        `/api/v1/entities/${encodeURIComponent(selectedEntity.id)}/history?range=24h`
      )
      .then((res) => {
        if (cancelled) return;
        historyPoints = res.points
          .map((p) => p.numericValue ?? 0)
          .slice(-48);
        historyLabels = res.points
          .slice(-48)
          .map((p) => p.recordedAt.slice(11, 16));
      })
      .catch(() => {
        if (cancelled) return;
        historyPoints = [];
      });
    return () => {
      cancelled = true;
    };
  });
</script>

{#snippet nameCell(e: EntityItem)}
  <button type="button" class="dv-name" onclick={() => (selectedEntityId = e.id)}>
    <span class="dv-icon" class:is-on={isOn(e)}><Icon name={entityIcon(e)} size={16} /></span>
    <span>{e.name}<span class="u-muted u-mono dv-id">{e.id}</span></span>
  </button>
{/snippet}

{#snippet statusCell(e: EntityItem)}
  {@const d = deviceById.get(e.deviceId)}
  <Status tone={d?.status === 'online' ? 'success' : d?.status === 'offline' ? 'danger' : 'warning'}>{d?.status ?? 'unknown'}</Status>
{/snippet}

<PageLayout variant="split">
  {#snippet header()}
    <PageHeader
      breadcrumbs={[{ label: 'Automation & devices' }]}
      title="Devices"
    >
      {#snippet actions()}
        {#if canManageDevices && session.can('bridges.manage')}<Button variant="primary" icon="plus" href="/devices/add">Add device</Button>{/if}
      {/snippet}
    </PageHeader>
  {/snippet}

  <FilterBar
    fields={filterFields}
    bind:filters
    bind:search={query}
    searchPlaceholder="Search name, id or protocol"
    summary={`${filteredEntities.length} of ${entities.length}`}
  />

  <Table {columns} rows={filteredEntities} selectable bind:selection onrowclick={(e) => (selectedEntityId = e.id)} selected={selectedEntityId}>
    {#snippet bulkActions()}
      <Button size="sm" disabled={!canControl} onclick={() => void bulk(true)}>Turn on</Button>
      <Button size="sm" disabled={!canControl} onclick={() => void bulk(false)}>Turn off</Button>
    {/snippet}
    {#snippet empty()}{entities.length ? 'No device matches these filters.' : 'No devices yet.'}{/snippet}
  </Table>

  {#snippet inspector()}
    {#if selectedEntity}
      {@const climateCurrent =
        entityCurrentTemp(selectedEntity) ??
        entities.find((e) => e.areaId && e.areaId === selectedEntity.areaId && e.domain === 'sensor' && e.unit === '°C')?.numericValue ??
        null}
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

        <div class="dv-inspector">
          {#if selectedEntity.domain === 'climate'}
            <ThermostatDial
              target={entityTargetTemp(selectedEntity) ?? 21}
              current={climateCurrent}
              unit="°C"
              onchange={(t) =>
                void (canControl && sendCommand(selectedEntity.id, 'set_temperature', { temperature: t }))}
            />
          {:else if selectedEntity.domain === 'cover'}
            {#if canControl}
              <Slider
                label="Position (%)"
                value={entityPosition(selectedEntity)}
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
                value={entityBrightness(selectedEntity)}
                min={0}
                max={100}
                onchange={(b) =>
                  void sendCommand(selectedEntity.id, 'set_brightness', { brightness: b })}
              />
            {/if}
          {/if}

          {#if selectedEntity.domain === 'lock'}
            <div class="dv-lock-acts">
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
            { label: 'Manufacturer', value: selectedDevice?.manufacturer ?? 'Unknown' },
            { label: 'Model', value: selectedDevice?.model ?? 'Unknown' },
            { label: 'Address', value: selectedDevice?.ieeeOrNodeId ?? 'Unknown', mono: true },
            { label: 'LQI', value: selectedDevice?.lqi != null ? `${selectedDevice.lqi}` : 'Unknown' }
          ]}
        />

        {#if canManageDevices || (canManageEnergy && (selectedEntity.domain === 'sensor' || selectedEntity.domain === 'power'))}
          <form onsubmit={saveEntityMeta} class="dv-meta">
            <strong class="dv-meta-title">Entity settings</strong>
            {#if canManageDevices}
              <Input label="Entity name" bind:value={editEntityName} required />
              <Select label="Room" options={areaOptions} bind:value={editEntityArea} />
            {/if}
            {#if canManageEnergy && (selectedEntity.domain === 'sensor' || selectedEntity.domain === 'power')}
              <Select label="Energy role" options={energyRoleOptions} bind:value={editEnergyRole} />
            {/if}
            <div class="dv-meta-actions">
              <Button type="submit" size="sm" variant="secondary" loading={savingEntity}>Save entity</Button>
              {#if canManageDevices}
                <Button type="button" size="sm" variant="ghost" onclick={() => (deleteEntityOpen = true)}>Delete entity</Button>
              {/if}
            </div>
          </form>
        {/if}

        {#if canManageDevices && selectedDevice}
          <form onsubmit={saveDeviceMeta} class="dv-meta">
            <strong class="dv-meta-title">Device settings</strong>
            <Input label="Device name" bind:value={editDeviceName} required />
            <Select label="Device room" options={areaOptions} bind:value={editDeviceArea} />
            <div class="dv-meta-actions">
              <Button type="submit" size="sm" variant="secondary" loading={savingDevice}>Save device</Button>
              <Button type="button" size="sm" variant="ghost" aria-keyshortcuts="X" title="Delete device (X)" onclick={() => (deleteDeviceOpen = true)}>Delete device</Button>
            </div>
          </form>
        {/if}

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
  {/snippet}
</PageLayout>

<ConfirmDialog
  open={deleteEntityOpen}
  title="Delete entity"
  description={`Remove "${selectedEntity?.name ?? ''}" from the registry?`}
  confirmLabel="Delete"
  tone="danger"
  onconfirm={() => void confirmRemoveEntity()}
  onclose={() => (deleteEntityOpen = false)}
/>

<ConfirmDialog
  open={deleteDeviceOpen}
  title="Delete device"
  description={`Remove "${selectedDevice?.name ?? ''}" and all of its entities?`}
  confirmLabel="Delete"
  tone="danger"
  onconfirm={() => void confirmRemoveDevice()}
  onclose={() => (deleteDeviceOpen = false)}
/>

<style>
  .dv-name { display: inline-flex; align-items: center; gap: var(--space-3); padding: 0; border: 0; background: none; color: var(--ink); font: inherit; font-weight: 500; text-align: left; cursor: pointer; }
  .dv-name:hover { text-decoration: underline; text-underline-offset: 3px; }
  .dv-id { margin-left: var(--space-2); font-size: 12px; font-weight: 400; }
  .dv-icon { display: grid; place-items: center; width: 28px; height: 28px; flex: none; border-radius: 50%; background: var(--bg-200); color: var(--ink-muted); }
  .dv-icon.is-on { color: var(--warning); }
  .dv-meta { display: flex; flex-direction: column; gap: var(--space-3); padding-top: var(--space-3); border-top: 1px solid var(--line); }
  .dv-meta-title { font-size: 13px; color: var(--ink); }
  .dv-meta-actions { display: flex; flex-wrap: wrap; gap: var(--space-2); }
  .dv-inspector { display: flex; flex-direction: column; gap: var(--space-4); }
  .dv-lock-acts { display: flex; gap: var(--space-2); }
</style>
