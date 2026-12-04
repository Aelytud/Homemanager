<script lang="ts">
  import { goto } from '$app/navigation';
  import {
    Button,
    Callout,
    Input,
    Inspector,
    PageHeader,
    Segmented,
    Slider,
    Status,
    Switch,
    Table,
    registerHotkey,
    type TableColumn,
    type Tone
  } from '@aelytud/kronos-ui';
  import {
    getAreas,
    getDevices,
    getEntities,
    getOverview,
    refreshAll,
    sendCommand
  } from '$lib/state/home.svelte.js';
  import type { DeviceItem, EntityItem } from '$lib/types/homemanager.js';

  type DeviceRow = DeviceItem & {
    area_name: string;
    primary: string;
  } & Record<string, unknown>;

  let filterText = $state('');
  let areaFilter = $state('all');
  let protocolFilter = $state('all');
  let selectedDeviceId = $state<string | null>(null);
  let pendingEntity = $state<string | null>(null);

  const sliderTimers = new Map<string, ReturnType<typeof setTimeout>>();

  const areas = $derived(getAreas());
  const devices = $derived(getDevices());
  const entities = $derived(getEntities());
  const overview = $derived(getOverview());

  $effect(() => {
    if (!selectedDeviceId && devices[0]) {
      selectedDeviceId = devices[0].id;
    }
  });

  $effect(() => {
    return () => {
      for (const timer of sliderTimers.values()) clearTimeout(timer);
      sliderTimers.clear();
    };
  });

  const areaMap = $derived.by(() => {
    const m = new Map<string, string>();
    for (const a of areas) m.set(a.id, a.name);
    return m;
  });

  const filteredDevices = $derived.by(() => {
    const q = filterText.trim().toLowerCase();
    return devices.filter((d) => {
      if (areaFilter !== 'all' && d.area_id !== areaFilter) return false;
      if (protocolFilter !== 'all' && d.protocol !== protocolFilter) return false;
      if (
        q &&
        !`${d.name} ${d.manufacturer} ${d.model} ${d.protocol} ${d.ieee_or_node_id}`
          .toLowerCase()
          .includes(q)
      ) {
        return false;
      }
      return true;
    });
  });

  const selectedDevice = $derived<DeviceItem | null>(
    devices.find((d) => d.id === selectedDeviceId) || filteredDevices[0] || null
  );

  const deviceEntities = $derived<EntityItem[]>(
    selectedDevice ? entities.filter((e) => e.device_id === selectedDevice.id) : []
  );

  function primaryStateFor(deviceId: string): string {
    const ents = entities.filter((e) => e.device_id === deviceId);
    const first = ents[0];
    if (!first) return '–';
    return first.unit ? `${first.state} ${first.unit}` : first.state;
  }

  const columns: TableColumn<DeviceRow>[] = [
    { key: 'name', label: 'Name', sortable: true, render: nameCell },
    { key: 'area_name', label: 'Area', muted: true, sortable: true },
    { key: 'protocol', label: 'Protocol', mono: true, muted: true, sortable: true },
    { key: 'model', label: 'Model', muted: true },
    {
      key: 'lqi',
      label: 'LQI',
      num: true,
      muted: true,
      sortable: true,
      text: (r) => (r.lqi != null ? r.lqi : '–')
    },
    { key: 'primary', label: 'State', mono: true },
    { key: 'status', label: 'Status', width: '110px', sortable: true, render: statusCell }
  ];

  const tableRows = $derived<DeviceRow[]>(
    filteredDevices.map((d) => ({
      ...d,
      area_name: d.area_id ? areaMap.get(d.area_id) || d.area_id : 'Unassigned',
      primary: primaryStateFor(d.id)
    }))
  );

  function toneFor(status: string): Tone {
    if (status === 'online') return 'success';
    if (status === 'degraded' || status === 'pairing') return 'warning';
    return 'danger';
  }

  $effect(() => {
    const unsubs = [
      registerHotkey(
        'j',
        () => {
          const list = filteredDevices;
          if (!list.length) return;
          const idx = list.findIndex((d) => d.id === selectedDevice?.id);
          selectedDeviceId = list[(idx + 1) % list.length]?.id ?? null;
        },
        { label: 'Next device', group: 'Navigation' }
      ),
      registerHotkey(
        'k',
        () => {
          const list = filteredDevices;
          if (!list.length) return;
          const idx = list.findIndex((d) => d.id === selectedDevice?.id);
          selectedDeviceId = list[(idx - 1 + list.length) % list.length]?.id ?? null;
        },
        { label: 'Previous device', group: 'Navigation' }
      )
    ];
    return () => {
      for (const off of unsubs) off();
    };
  });

  async function toggleEntity(ent: EntityItem, on: boolean): Promise<void> {
    pendingEntity = ent.id;
    try {
      await sendCommand(ent.id, on ? 'turn_on' : 'turn_off');
    } finally {
      pendingEntity = null;
    }
  }

  function scheduleEntityNumeric(ent: EntityItem, val: number): void {
    const existing = sliderTimers.get(ent.id);
    if (existing) clearTimeout(existing);
    sliderTimers.set(
      ent.id,
      setTimeout(() => {
        sliderTimers.delete(ent.id);
        const action =
          ent.domain === 'climate'
            ? 'set_temperature'
            : ent.domain === 'cover'
              ? 'set_position'
              : 'set_brightness';
        const key =
          ent.domain === 'climate'
            ? 'temperature'
            : ent.domain === 'cover'
              ? 'position'
              : 'brightness';
        void sendCommand(ent.id, action, { [key]: val });
      }, 250)
    );
  }

  async function toggleLock(ent: EntityItem): Promise<void> {
    const action = ent.state === 'locked' ? 'unlock' : 'lock';
    await sendCommand(ent.id, action);
  }
</script>

{#snippet nameCell(row: DeviceRow)}
  <span class="u-name">{row.name}</span>
{/snippet}

{#snippet statusCell(row: DeviceRow)}
  <Status tone={toneFor(row.status)}>{row.status}</Status>
{/snippet}

<div style="display: flex; flex: 1; min-width: 0; min-height: 0">
  <div class="u-main-col">
    <PageHeader
      breadcrumbs={[{ label: 'Devices' }]}
      title="Devices & entities"
      meta={[
        { value: devices.length, label: 'devices' },
        { value: entities.length, label: 'entities' },
        {
          value: overview?.summary.degraded || 0,
          label: 'degraded',
          tone: (overview?.summary.degraded || 0) > 0 ? 'warning' : 'success'
        }
      ]}
    >
      {#snippet actions()}
        <Button icon="refresh" onclick={() => void refreshAll()}>Refresh</Button>
        <Button variant="primary" shortcut="g b" onclick={() => void goto('/bridges')}>
          Pair device
        </Button>
      {/snippet}
    </PageHeader>

    <div class="u-main-body">
      <div class="u-toolbar">
        <Input bind:value={filterText} icon="search" placeholder="Filter devices" hotkey="/" />
        <Segmented
          bind:value={protocolFilter}
          items={[
            { value: 'all', label: 'All' },
            { value: 'matter', label: 'Matter' },
            { value: 'zigbee', label: 'Zigbee' },
            { value: 'zwave', label: 'Z-Wave' },
            { value: 'esphome', label: 'ESPHome' }
          ]}
        />
        <span class="u-spacer"></span>
        <Segmented
          bind:value={areaFilter}
          items={[
            { value: 'all', label: 'All areas' },
            ...areas.map((a) => ({ value: a.id, label: a.name }))
          ]}
        />
      </div>

      <Table
        {columns}
        rows={tableRows}
        selected={selectedDevice?.id ?? null}
        defaultSort={{ key: 'name', dir: 'asc' }}
        onrowclick={(row) => {
          selectedDeviceId = row.id;
        }}
      />
    </div>
  </div>

  {#if selectedDevice}
    <Inspector
      title={selectedDevice.name}
      subtitle={`${selectedDevice.protocol} · ${selectedDevice.ieee_or_node_id}`}
    >
      {#snippet status()}
        <Status tone={toneFor(selectedDevice.status)}>{selectedDevice.status}</Status>
      {/snippet}

      {#if selectedDevice.status === 'degraded'}
        <Callout tone="warning" word={`LQI ${selectedDevice.lqi ?? '–'}`}>
          Weak mesh link detected. Check router placement in Topology.
        </Callout>
      {/if}

      <section class="u-section">
        <div class="u-section-head">
          <h3 class="u-section-title">Controls</h3>
        </div>
        <div class="h-control-stack">
          {#each deviceEntities as ent (ent.id)}
            <div class="u-card">
              <div class="u-card-row">
                <span class="u-card-title">{ent.name}</span>
                <span class="u-mono">{ent.state}{ent.unit ? ` ${ent.unit}` : ''}</span>
              </div>
              <span class="u-card-desc u-mono">{ent.id}</span>

              {#if ent.capabilities.includes('on_off')}
                <div style="margin-top: 8px">
                  <Switch
                    checked={ent.state === 'on'}
                    disabled={pendingEntity === ent.id}
                    label="Power"
                    onchange={(on) => void toggleEntity(ent, on)}
                  />
                </div>
              {/if}

              {#if ent.capabilities.includes('brightness')}
                <div style="margin-top: 8px">
                  <Slider
                    value={Number(ent.attributes?.brightness ?? ent.numeric_value ?? 0)}
                    label="Brightness"
                    unit="%"
                    min={0}
                    max={100}
                    onchange={(val) => scheduleEntityNumeric(ent, val)}
                  />
                </div>
              {/if}

              {#if ent.capabilities.includes('position')}
                <div style="margin-top: 8px">
                  <Slider
                    value={Number(ent.attributes?.position ?? ent.numeric_value ?? 0)}
                    label="Position"
                    unit="%"
                    min={0}
                    max={100}
                    onchange={(val) => scheduleEntityNumeric(ent, val)}
                  />
                </div>
              {/if}

              {#if ent.capabilities.includes('temperature')}
                <div style="margin-top: 8px">
                  <Slider
                    value={Number(ent.attributes?.target_temp ?? ent.numeric_value ?? 21)}
                    label="Target"
                    unit="°C"
                    min={15}
                    max={28}
                    step={0.5}
                    onchange={(val) => scheduleEntityNumeric(ent, val)}
                  />
                </div>
              {/if}

              {#if ent.capabilities.includes('lock')}
                <div style="margin-top: 8px">
                  <Button size="sm" onclick={() => void toggleLock(ent)}>
                    {ent.state === 'locked' ? 'Unlock door' : 'Lock door'}
                  </Button>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      </section>

      <section class="u-section">
        <div class="u-section-head">
          <h3 class="u-section-title">Hardware</h3>
        </div>
        <dl class="u-kv">
          <dt>Manufacturer</dt>
          <dd>{selectedDevice.manufacturer}</dd>
          <dt>Model</dt>
          <dd>{selectedDevice.model}</dd>
          <dt>Firmware</dt>
          <dd class="is-mono">{selectedDevice.sw_version}</dd>
          <dt>Bridge</dt>
          <dd class="is-mono">{selectedDevice.bridge_id}</dd>
          {#if selectedDevice.battery_pct != null}
            <dt>Battery</dt>
            <dd>{selectedDevice.battery_pct} %</dd>
          {/if}
        </dl>
      </section>
    </Inspector>
  {/if}
</div>
