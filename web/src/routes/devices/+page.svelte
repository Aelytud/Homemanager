<script lang="ts">
  import {
    AreaChart,
    Badge,
    Button,
    EntityTile,
    Input,
    Inspector,
    KeyValue,
    PageHeader,
    Segmented,
    Slider,
    Status,
    ThermostatDial,
    type IconName,
    type RailIconName
  } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import { session } from '$lib/state/session.svelte.js';
  import {
    getAreas,
    getDevices,
    getEntities,
    sendCommand
  } from '$lib/state/home.svelte.js';
  import {
    entityHue,
    protocolTone,
    type DeviceItem,
    type EntityItem
  } from '$lib/types/homemanager.js';

  let areaFilter = $state('all');
  let query = $state('');
  let selectedEntityId = $state<string | null>(null);
  let historyPoints = $state<number[]>([]);
  let historyLabels = $state<string[]>([]);

  const areas = $derived(getAreas());
  const devices = $derived(getDevices());
  const entities = $derived(getEntities());
  const canControl = $derived(session.can('devices.control'));

  const deviceById = $derived(new Map(devices.map((d) => [d.id, d])));
  const areaById = $derived(new Map(areas.map((a) => [a.id, a])));

  const areaTabs = $derived([
    { value: 'all', label: 'All rooms' },
    ...areas.map((a) => ({ value: a.id, label: a.name }))
  ]);

  const filteredEntities = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return entities.filter((e) => {
      if (areaFilter !== 'all' && e.areaId !== areaFilter) return false;
      if (!q) return true;
      return (
        e.name.toLowerCase().includes(q) ||
        e.id.toLowerCase().includes(q) ||
        e.protocol.toLowerCase().includes(q)
      );
    });
  });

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

  function entityIcon(e: EntityItem): IconName | RailIconName {
    switch (e.domain) {
      case 'light':
        return 'lightbulb';
      case 'switch':
        return 'plug';
      case 'fan':
        return 'fan';
      case 'cover':
        return 'blinds';
      case 'lock':
        return e.state === 'locked' ? 'lock' : 'unlock';
      case 'climate':
        return 'thermometer';
      case 'power':
        return 'zap';
      default:
        return 'gauge';
    }
  }

  function tileKind(e: EntityItem): 'toggle' | 'dimmer' | 'sensor' {
    if (e.capabilities.includes('brightness')) return 'dimmer';
    if (['light', 'switch', 'fan', 'lock', 'cover'].includes(e.domain)) return 'toggle';
    return 'sensor';
  }

  function isOn(e: EntityItem): boolean {
    if (e.domain === 'lock') return e.state === 'locked';
    if (e.domain === 'cover') return e.state === 'open';
    return e.state === 'on';
  }

  async function toggleEntity(e: EntityItem, next: boolean): Promise<void> {
    if (!canControl) return;
    if (e.domain === 'lock') {
      await sendCommand(e.id, next ? 'lock' : 'unlock');
    } else if (e.domain === 'cover') {
      await sendCommand(e.id, 'set_position', { position: next ? 100 : 0 });
    } else {
      await sendCommand(e.id, next ? 'turn_on' : 'turn_off');
    }
  }

  async function setRoomLights(roomEntities: EntityItem[], turnOn: boolean): Promise<void> {
    if (!canControl) return;
    const targets = roomEntities.filter((e) => e.domain === 'light');
    await Promise.all(targets.map((e) => sendCommand(e.id, turnOn ? 'turn_on' : 'turn_off')));
  }
</script>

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
      <div style="display: flex; flex-wrap: wrap; gap: var(--space-3); align-items: center; justify-content: space-between">
        <Segmented
          value={areaFilter}
          items={areaTabs}
          onchange={(v) => (areaFilter = v)}
        />
        <div style="width: 260px">
          <Input bind:value={query} placeholder="Filter entities or protocol…" icon="search" />
        </div>
      </div>

      {#each groupedByRoom as [roomId, group] (roomId)}
        {@const lightCount = group.entities.filter((e) => e.domain === 'light').length}
        <section style="display: flex; flex-direction: column; gap: var(--space-3)">
          <div style="display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2)">
            <div style="display: flex; align-items: center; gap: var(--space-2)">
              <h2 style="margin: 0; font-size: 14px; font-weight: 600">{group.label}</h2>
              <Badge tone="sky">{group.entities.length}</Badge>
            </div>
            {#if lightCount > 0 && canControl}
              <div style="display: flex; align-items: center; gap: 6px">
                <Button size="sm" variant="ghost" onclick={() => void setRoomLights(group.entities, true)}>
                  All lights on
                </Button>
                <Button size="sm" variant="ghost" onclick={() => void setRoomLights(group.entities, false)}>
                  All off
                </Button>
              </div>
            {/if}
          </div>
          <div class="h-room-grid">
            {#each group.entities as entity (entity.id)}
              <EntityTile
                name={entity.name}
                icon={entityIcon(entity)}
                kind={tileKind(entity)}
                hue={entityHue(entity)}
                on={isOn(entity)}
                level={entity.numericValue ?? 0}
                state={`${entity.state}${entity.unit ? ` ${entity.unit}` : ''}`}
                area={entity.protocol}
                unavailable={tileKind(entity) !== 'sensor' && !canControl}
                ontoggle={(next) => void toggleEntity(entity, next)}
                onlevel={(lvl) =>
                  void (canControl && sendCommand(entity.id, 'set_brightness', { brightness: lvl }))}
                onopen={() => (selectedEntityId = entity.id)}
              />
            {/each}
          </div>
        </section>
      {/each}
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

        <div style="display: flex; align-items: center; gap: var(--space-2)">
          <Badge tone={protocolTone(selectedEntity.protocol)} dot>{selectedEntity.protocol}</Badge>
          <Badge tone="outline">{selectedEntity.domain}</Badge>
        </div>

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
            series={[
              {
                name: selectedEntity.name,
                color: selectedEntity.domain === 'power' ? 'amber' : selectedEntity.domain === 'climate' ? 'orange' : 'sky',
                data: historyPoints
              }
            ]}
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
