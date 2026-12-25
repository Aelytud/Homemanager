<script lang="ts">
  import {
    AreaChart,
    Button,
    ConfirmDialog,
    FilterBar,
    Icon,
    Input,
    Inspector,
    KeyValue,
    PageHeader,
    PageLayout,
    SectionDisclosure,
    Select,
    Slider,
    Status,
    Switch,
    Table,
    ThermostatDial,
    applyFilters,
    errorMessage,
    pushToast,
    type ActiveFilter,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { page } from '$app/state';
  import FoundDevices from '$lib/components/FoundDevices.svelte';
  import {
    entityBrightness,
    entityCurrentTemp,
    entityIcon,
    entityPosition,
    entityTargetTemp,
    deviceIcon,
    deviceSummary,
    isControllable,
    isDiagnostic,
    isOn,
    mainEntity,
    readingLabel,
    stateText,
    toggleCommand
  } from '$lib/entity.js';
  import { api } from '$lib/api/client.js';
  import { discovery } from '$lib/state/discovery.svelte.js';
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
  let selectedDeviceId = $state<string | null>(page.url.searchParams.get('device'));
  /** The reading whose history and settings are open in the panel. */
  let pickedEntityId = $state<string | null>(null);
  let historyPoints = $state<number[]>([]);
  let historyLabels = $state<string[]>([]);

  const areas = $derived(getAreas());
  const entities = $derived(getEntities());
  const canControl = $derived(session.can('devices.control'));
  const canManageDevices = $derived(session.can('devices.manage'));
  const canManageEnergy = $derived(session.can('energy.manage'));

  const entitiesOf = $derived.by(() => {
    const map = new Map<string, EntityItem[]>();
    for (const e of entities) map.set(e.deviceId, [...(map.get(e.deviceId) ?? []), e]);
    return map;
  });
  // Entities whose device is not listed still need a row of their own.
  const devices = $derived.by<DeviceItem[]>(() => {
    const known = getDevices();
    const ids = new Set(known.map((d) => d.id));
    const orphans = [...entitiesOf].filter(([id]) => !ids.has(id)).map(([id, list]) => {
      const e = list[0]!;
      return { id, name: e.name, areaId: e.areaId, protocol: e.protocol, bridgeId: e.bridgeId, manufacturer: '', model: '', swVersion: '', ieeeOrNodeId: '', status: 'online' as const, lastSeen: e.lastUpdated, metadata: { orphan: true } };
    });
    return [...known, ...orphans].sort((a, b) => a.name.localeCompare(b.name));
  });
  const areaById = $derived(new Map(areas.map((a) => [a.id, a])));

  // Links from the Home chips and room cards: /devices?area=office, ?domain=light
  let filters = $state<ActiveFilter[]>(
    ['area', 'domain', 'status', 'protocol'].flatMap((f) => {
      const value = page.url.searchParams.get(f);
      return value ? [{ field: f, op: 'is' as const, value }] : [];
    })
  );

  const DOMAINS: Record<string, string> = { light: 'Light', switch: 'Switch or plug', climate: 'Thermostat', sensor: 'Sensor', binary_sensor: 'Door, motion, alarm', lock: 'Lock', cover: 'Blind', fan: 'Fan', power: 'Power meter' };
  const filterFields = $derived([
    { key: 'area', label: 'Room', options: [...areas.map((a) => ({ value: a.id, label: a.name })), { value: 'none', label: 'No room' }] },
    { key: 'domain', label: 'Type', options: Object.entries(DOMAINS).map(([value, label]) => ({ value, label })) },
    { key: 'protocol', label: 'Connection', options: [...new Set(devices.map((d) => d.protocol))].map((p) => ({ value: p, label: protocolName(p) })) },
    { key: 'status', label: 'Status', options: [{ value: 'online', label: 'Online' }, { value: 'offline', label: 'Offline' }, { value: 'low', label: 'Battery low' }] }
  ]);

  function field(d: DeviceItem, f: string): unknown {
    if (f === 'area') return d.areaId ?? 'none';
    if (f === 'room') return areaById.get(d.areaId ?? '')?.name;
    if (f === 'maker') return `${d.manufacturer} ${d.model}`;
    if (f === 'readings') return (entitiesOf.get(d.id) ?? []).map((e) => `${e.name} ${e.id}`).join(' ');
    return (d as unknown as Record<string, unknown>)[f];
  }
  const special = (f: ActiveFilter) => f.field === 'domain' || (f.field === 'status' && f.value === 'low');
  function passes(d: DeviceItem, f: ActiveFilter): boolean {
    const hit = f.field === 'domain' ? (entitiesOf.get(d.id) ?? []).some((e) => e.domain === f.value && !isDiagnostic(e)) : d.batteryPct != null && d.batteryPct < 15;
    return f.op === 'is' ? hit : !hit;
  }
  const rows = $derived(
    applyFilters(devices, filters.filter((f) => !special(f)), field, query, ['name', 'room', 'maker', 'readings', 'ieeeOrNodeId']).filter((d) => filters.filter(special).every((f) => passes(d, f)))
  );

  function protocolName(p: string): string {
    return { zigbee: 'Zigbee', matter: 'Matter', esphome: 'ESPHome', mqtt: 'MQTT', zwave: 'Z-Wave', nut: 'UPS (NUT)', virtual: 'Virtual' }[p] ?? p;
  }
  const roomName = (d: DeviceItem) => areaById.get(d.areaId ?? '')?.name ?? '';
  const columns: TableColumn<DeviceItem>[] = [
    { key: 'name', label: 'Name', sortable: true, render: nameCell },
    { key: 'room', label: 'Room', sortable: true, text: (d) => roomName(d) || 'No room', sortValue: roomName },
    { key: 'state', label: 'State', text: (d) => deviceSummary(entitiesOf.get(d.id) ?? []) },
    { key: 'battery', label: 'Battery', num: true, optional: true, sortable: true, text: (d) => (d.batteryPct != null ? `${d.batteryPct} %` : ''), sortValue: (d) => d.batteryPct ?? 999 },
    { key: 'protocol', label: 'Connection', optional: true, sortable: true, text: (d) => protocolName(d.protocol), sortValue: (d) => d.protocol },
    { key: 'status', label: 'Status', sortable: true, render: statusCell, sortValue: (d) => d.status }
  ];

  async function bulk(on: boolean): Promise<void> {
    const targets = entities.filter((e) => selection.includes(e.deviceId) && ['light', 'switch', 'fan'].includes(e.domain));
    const results = await Promise.allSettled(targets.map((e) => sendCommand(e.id, on ? 'turn_on' : 'turn_off')));
    const failed = results.filter((r) => r.status === 'rejected').length;
    if (failed) pushToast({ title: `${failed} of ${targets.length} did not answer`, tone: 'danger' });
    selection = [];
  }

  const selectedDevice = $derived(devices.find((d) => d.id === selectedDeviceId) ?? null);
  const parts = $derived(selectedDevice ? [...(entitiesOf.get(selectedDevice.id) ?? [])].filter((e) => isControllable(e) || e.domain === 'climate' || (e.state !== 'unknown' && stateText(e) !== 'No reading yet')).sort((a, b) => Number(isDiagnostic(a)) - Number(isDiagnostic(b))) : []);
  const main = $derived(mainEntity(parts));
  /** A temperature moves by a few degrees: a scale from zero would hide that. */
  const historyRange = $derived.by(() => {
    const min = Math.min(...historyPoints);
    const max = Math.max(...historyPoints);
    const pad = Math.max((max - min) * 0.1, 0.5);
    return { min: min >= 0 ? Math.max(0, Math.floor(min - pad)) : Math.floor(min - pad), max: Math.ceil(max + pad) };
  });
  const selectedEntity = $derived(parts.find((e) => e.id === pickedEntityId) ?? main);

  let editEntityName = $state('');
  let editEnergyRole = $state('');
  let savingEntity = $state(false);
  let editDeviceName = $state('');
  let editDeviceArea = $state('');
  let savingDevice = $state(false);
  let deleteEntityOpen = $state(false);
  let deleteDeviceOpen = $state(false);
  let syncedEntity: string | null = null;
  let syncedDevice: string | null = null;

  // The forms follow what is selected, not every new reading.
  $effect(() => {
    if (selectedDevice && selectedDevice.id !== syncedDevice) {
      syncedDevice = selectedDevice.id;
      editDeviceName = selectedDevice.name;
      editDeviceArea = selectedDevice.areaId ?? '';
      pickedEntityId = null;
    }
    if (selectedEntity && selectedEntity.id !== syncedEntity) {
      syncedEntity = selectedEntity.id;
      editEntityName = selectedEntity.name;
      editEnergyRole = String(selectedEntity.attributes.energy_role ?? '');
    }
  });

  async function toggle(e: EntityItem): Promise<void> {
    const c = toggleCommand(e, !isOn(e));
    try {
      await sendCommand(e.id, c.action, c.params);
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    }
  }
  const statusWord = (d: DeviceItem) => ({ online: 'Online', offline: 'Offline', degraded: 'Unstable', pairing: 'Joining' })[d.status];
  const statusTone = (d: DeviceItem) => (d.status === 'online' ? 'success' : d.status === 'offline' ? 'danger' : 'warning');

  const areaOptions = $derived([
    { value: '', label: 'No room' },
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
      const body: { name?: string; energyRole?: string | null } = {};
      if (canManageDevices) body.name = editEntityName.trim();
      if (canManageEnergy && (selectedEntity.domain === 'sensor' || selectedEntity.domain === 'power')) {
        body.energyRole = editEnergyRole || null;
      }
      await updateEntity(selectedEntity.id, body);
      pushToast({ title: `${editEntityName.trim() || selectedEntity.name} saved`, tone: 'success' });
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
      syncedEntity = null;
      pushToast({ title: `${editDeviceName.trim()} saved`, tone: 'success' });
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
      pickedEntityId = null;
      pushToast({ title: 'Reading removed', tone: 'info' });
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
      selectedDeviceId = null;
      pushToast({ title: 'Device removed', tone: 'info' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      deleteDeviceOpen = false;
    }
  }

  const historyOf = $derived(selectedEntity?.id ?? null);
  $effect(() => {
    if (!historyOf) {
      historyPoints = [];
      historyLabels = [];
      return;
    }
    let cancelled = false;
    void api
      .get<{ points: Array<{ recordedAt: string; numericValue?: number | null }> }>(
        `/api/v1/entities/${encodeURIComponent(historyOf)}/history?range=24h`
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

{#snippet nameCell(d: DeviceItem)}
  {@const list = entitiesOf.get(d.id) ?? []}
  {@const m = mainEntity(list)}
  <button type="button" class="dv-name" onclick={() => (selectedDeviceId = d.id)}>
    <span class="dv-icon" class:is-on={m ? isOn(m) && isControllable(m) : false}><Icon name={deviceIcon(list)} size={16} /></span>
    <span class="dv-what">{d.name}<small>{[d.manufacturer, d.model].filter((x) => x && x !== 'Unknown').join(' ')}</small></span>
  </button>
{/snippet}

{#snippet statusCell(d: DeviceItem)}
  <Status tone={statusTone(d)}>{statusWord(d)}</Status>
{/snippet}

<PageLayout variant="split">
  {#snippet header()}
    <PageHeader breadcrumbs={[{ label: 'Automation & devices' }]} title="Devices">
      {#snippet actions()}
        {#if canManageDevices && session.can('bridges.manage')}<Button variant="primary" icon="plus" href="/devices/add">Add device</Button>{/if}
      {/snippet}
    </PageHeader>
  {/snippet}

  <FoundDevices />

  <FilterBar fields={filterFields} bind:filters bind:search={query} searchPlaceholder="Search name, room or maker" summary={rows.length === devices.length ? `${devices.length} ${devices.length === 1 ? 'device' : 'devices'}` : `${rows.length} of ${devices.length}`} />

  <Table {columns} {rows} selectable bind:selection onrowclick={(d) => (selectedDeviceId = d.id)} selected={selectedDeviceId}>
    {#snippet bulkActions()}
      <Button size="sm" disabled={!canControl} onclick={() => void bulk(true)}>Turn on</Button>
      <Button size="sm" disabled={!canControl} onclick={() => void bulk(false)}>Turn off</Button>
    {/snippet}
    {#snippet empty()}{devices.length ? 'No device matches these filters.' : discovery.items.length ? 'No devices yet. Add what was found above.' : 'No devices yet. Add device looks for them in the network.'}{/snippet}
  </Table>

  {#snippet inspector()}
    {#if selectedDevice}
      <Inspector title={selectedDevice.name} subtitle={[roomName(selectedDevice) || 'No room', protocolName(selectedDevice.protocol)].join(', ')} key={selectedDevice.id} onclose={() => (selectedDeviceId = null)}>
        {#snippet status()}<Status tone={statusTone(selectedDevice)}>{statusWord(selectedDevice)}</Status>{/snippet}

        <div class="dv-inspector">
          {#if selectedEntity && canControl}
            {#if selectedEntity.domain === 'climate'}
              <div class="dv-dial"><ThermostatDial
                target={entityTargetTemp(selectedEntity) ?? 21}
                current={entityCurrentTemp(selectedEntity) ?? entities.find((e) => e.areaId && e.areaId === selectedEntity.areaId && e.domain === 'sensor' && e.unit === '°C')?.numericValue ?? null}
                unit="°C"
                onchange={(t) => void sendCommand(selectedEntity.id, 'set_temperature', { temperature: t })}
              /></div>
            {:else if selectedEntity.domain === 'cover'}
              <Slider label="Position (%)" value={entityPosition(selectedEntity)} min={0} max={100} onchange={(pos) => void sendCommand(selectedEntity.id, 'set_position', { position: pos })} />
            {:else if selectedEntity.capabilities.includes('brightness')}
              <Slider label="Brightness (%)" value={entityBrightness(selectedEntity)} min={0} max={100} onchange={(b) => void sendCommand(selectedEntity.id, 'set_brightness', { brightness: b })} />
            {/if}
          {/if}

          <ul class="dv-parts" aria-label="Readings and switches">
            {#each parts as e (e.id)}
              <li class:is-picked={e.id === selectedEntity?.id}>
                <button type="button" aria-pressed={e.id === selectedEntity?.id} onclick={() => (pickedEntityId = e.id)}>
                  <Icon name={entityIcon(e)} size={15} />
                  <span>{readingLabel(e, selectedDevice.name)}</span>
                  <b>{stateText(e)}</b>
                </button>
                {#if canControl && isControllable(e) && e.domain !== 'cover'}
                  <Switch checked={isOn(e)} label="{readingLabel(e, selectedDevice.name)} of {selectedDevice.name}" hideLabel onchange={() => void toggle(e)} />
                {/if}
              </li>
            {/each}
          </ul>
          {#if !parts.length}<p class="dv-none">It has not reported anything yet.</p>{/if}

          {#if selectedEntity && historyPoints.length > 2 && selectedEntity.unit}
            <AreaChart
              label="{readingLabel(selectedEntity, selectedDevice.name)}, last 24 hours"
              series={[{ name: readingLabel(selectedEntity, selectedDevice.name), color: selectedEntity.domain === 'power' ? 'amber' : selectedEntity.domain === 'climate' ? 'orange' : 'sky', data: historyPoints }]}
              labels={historyLabels}
              unit={selectedEntity.unit ?? ''}
              height={170}
              fill
              legend={false}
              points="never"
              yMin={historyRange.min}
              yMax={historyRange.max}
            />
          {/if}

          {#if canManageDevices && !selectedDevice.metadata.orphan}
            <form onsubmit={saveDeviceMeta} class="dv-meta">
              <Input label="Name" bind:value={editDeviceName} required />
              <Select label="Room" options={areaOptions} bind:value={editDeviceArea} />
              <div class="dv-meta-actions">
                <Button type="submit" size="sm" variant="secondary" loading={savingDevice} disabled={!editDeviceName.trim()}>Save</Button>
                <Button type="button" size="sm" variant="ghost" aria-keyshortcuts="X" title="Delete device (X)" onclick={() => (deleteDeviceOpen = true)}>Delete device</Button>
              </div>
            </form>
          {/if}

          {#if selectedEntity && (canManageDevices || canManageEnergy)}
            <SectionDisclosure title="{readingLabel(selectedEntity, selectedDevice.name)} settings">
              <form onsubmit={saveEntityMeta} class="dv-meta">
                {#if canManageDevices}<Input label="Name" bind:value={editEntityName} required />{/if}
                {#if canManageEnergy && (selectedEntity.domain === 'sensor' || selectedEntity.domain === 'power')}
                  <Select label="Use on the energy page" options={energyRoleOptions} bind:value={editEnergyRole} />
                {/if}
                <div class="dv-meta-actions">
                  <Button type="submit" size="sm" variant="secondary" loading={savingEntity}>Save</Button>
                  {#if canManageDevices}<Button type="button" size="sm" variant="ghost" onclick={() => (deleteEntityOpen = true)}>Delete reading</Button>{/if}
                </div>
              </form>
            </SectionDisclosure>
          {/if}

          <SectionDisclosure title="Technical details">
            <KeyValue
              items={[
                { label: 'Maker', value: selectedDevice.manufacturer || 'Unknown' },
                { label: 'Model', value: selectedDevice.model || 'Unknown' },
                { label: 'Address', value: selectedDevice.ieeeOrNodeId || 'Unknown', mono: true },
                ...(selectedDevice.lqi != null ? [{ label: 'Signal', value: `${selectedDevice.lqi} of 255` }] : []),
                ...(selectedDevice.swVersion ? [{ label: 'Firmware', value: selectedDevice.swVersion }] : []),
                ...(selectedEntity ? [{ label: 'Id in automations', value: selectedEntity.id, mono: true }] : [])
              ]}
            />
          </SectionDisclosure>
        </div>
      </Inspector>
    {/if}
  {/snippet}
</PageLayout>

<ConfirmDialog
  open={deleteEntityOpen}
  title="Delete reading"
  description={`Remove "${selectedEntity?.name ?? ''}" from this device? It comes back if the device reports it again.`}
  confirmLabel="Delete"
  tone="danger"
  onconfirm={() => void confirmRemoveEntity()}
  onclose={() => (deleteEntityOpen = false)}
/>

<ConfirmDialog
  open={deleteDeviceOpen}
  title="Delete device"
  description={`Remove "${selectedDevice?.name ?? ''}" with its readings and history?`}
  confirmLabel="Delete"
  tone="danger"
  onconfirm={() => void confirmRemoveDevice()}
  onclose={() => (deleteDeviceOpen = false)}
/>

<style>
  .dv-none { margin: 0; font-size: 14px; line-height: 20px; color: var(--ink-muted); }
  .dv-dial { display: grid; justify-items: center; }
  .dv-name { display: inline-flex; align-items: center; gap: var(--space-3); padding: 0; border: 0; background: none; color: var(--ink); font: inherit; font-weight: 500; text-align: left; cursor: pointer; }
  .dv-name:hover .dv-what { text-decoration: underline; text-underline-offset: 3px; }
  .dv-what small { display: block; font-size: 12px; line-height: 16px; font-weight: 400; color: var(--ink-muted); }
  .dv-icon { display: grid; place-items: center; width: 28px; height: 28px; flex: none; border-radius: 50%; background: var(--bg-200); color: var(--ink-muted); }
  .dv-icon.is-on { color: var(--warning); }
  .dv-inspector { display: flex; flex-direction: column; gap: var(--space-4); }
  .dv-parts { list-style: none; margin: 0 calc(-1 * var(--space-2)); padding: 0; }
  .dv-parts li { display: flex; align-items: center; gap: var(--space-2); padding-right: var(--space-2); border-radius: var(--radius-md); }
  .dv-parts li.is-picked { background: var(--bg-200); }
  .dv-parts button { flex: 1; min-width: 0; }
  .dv-parts li > button:first-child { display: flex; align-items: center; gap: var(--space-2); min-height: 36px; padding: 0 var(--space-2); border: 0; border-radius: inherit; background: none; color: var(--ink-muted); font: inherit; font-size: 14px; text-align: left; cursor: pointer; }
  .dv-parts li > button:first-child:hover { background: var(--bg-200); }
  .dv-parts li > button:first-child:focus-visible { outline: 2px solid var(--focus); outline-offset: -2px; }
  .dv-parts span { flex: 1; min-width: 0; color: var(--ink); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dv-parts b { font-weight: 400; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  .dv-meta { display: flex; flex-direction: column; gap: var(--space-3); padding-top: var(--space-4); border-top: 1px solid var(--line); }
  .dv-meta-actions { display: flex; flex-wrap: wrap; gap: var(--space-2); }
</style>
