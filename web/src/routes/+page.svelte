<script lang="ts">
  import { goto } from '$app/navigation';
  import {
    AreaChart,
    BarChart,
    BarList,
    Button,
    MetricList,
    PageHeader,
    Panel,
    Segmented,
    Timeline,
    UptimeBar,
    type AreaSeries,
    type MetaItem
  } from '@aelytud/kronos-ui';
  import {
    activateScene,
    getOverview,
    getScenes,
    refreshOverview
  } from '$lib/state/home.svelte.js';
  import { toTimelineItems } from '$lib/types/homemanager.js';

  let range = $state('24h');
  let busyScene = $state<string | null>(null);

  const overview = $derived(getOverview());
  const scenes = $derived(getScenes());

  const meta = $derived.by<MetaItem[]>(() => {
    const s = overview?.summary;
    if (!s) return [];
    return [
      { value: s.devices, label: 'devices' },
      { value: s.entities, label: 'entities' },
      { value: s.active_lights, label: 'lights on' },
      {
        value: s.degraded,
        label: 'degraded',
        tone: s.degraded > 0 ? 'warning' : 'success'
      }
    ];
  });

  const powerSeries = $derived.by<AreaSeries[]>(() => {
    const t = overview?.telemetry;
    if (!t) return [];
    return [
      { name: 'Power draw', data: t.current_w },
      { name: 'Yesterday', data: t.yesterday_w, muted: true }
    ];
  });

  async function handleRangeChange(next: string): Promise<void> {
    range = next;
    await refreshOverview(next);
  }

  async function runScene(id: string): Promise<void> {
    busyScene = id;
    try {
      await activateScene(id);
      await refreshOverview(range);
    } finally {
      busyScene = null;
    }
  }
</script>

<div class="u-main-col">
  <PageHeader breadcrumbs={[{ label: 'Home' }]} title="Home overview" {meta}>
    {#snippet actions()}
      <Segmented
        value={range}
        items={[
          { value: '1h', label: '1h' },
          { value: '24h', label: '24h' },
          { value: '7d', label: '7d' },
          { value: '30d', label: '30d' }
        ]}
        onchange={(next) => void handleRangeChange(next)}
      />
      <Button variant="primary" shortcut="g d" onclick={() => void goto('/devices')}>
        Devices
      </Button>
    {/snippet}
  </PageHeader>

  <div class="u-board" style="grid-template-columns: 2fr 1fr">
    <Panel
      title="Total power draw"
      aside={`${Math.round(overview?.telemetry.current_power_w || 0)} W`}
    >
      <AreaChart
        label="Total power draw"
        series={powerSeries}
        labels={overview?.telemetry.labels || []}
        unit="W"
        thresholds={[{ value: 450, tone: 'warning', label: '450 W' }]}
      />
    </Panel>

    <Panel title="Key metrics">
      <MetricList items={overview?.key_metrics || []} />
    </Panel>

    <Panel title="Energy by hour">
      <BarChart
        label="Energy by hour"
        data={overview?.telemetry.hourly_kwh || []}
        series="Consumption"
        unit="kWh"
      />
    </Panel>

    <Panel title="Power by area">
      <BarList items={overview?.telemetry.by_area || []} />
    </Panel>

    <Panel title="Bridge availability, 60 days">
      <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 20px 32px">
        {#each overview?.uptime || [] as u (u.id)}
          <UptimeBar label={u.label} percent={u.percent} days={u.days} />
        {/each}
      </div>
    </Panel>

    <Panel title="Quick scenes">
      <div class="h-control-stack">
        <div class="h-scene-strip">
          {#each scenes as sc (sc.id)}
            <Button
              loading={busyScene === sc.id}
              icon="power"
              onclick={() => void runScene(sc.id)}
            >
              {sc.name}
            </Button>
          {/each}
        </div>
        <p class="u-page-desc">
          Scenes apply across Matter, Zigbee, Z-Wave, and ESPHome entities atomically via the Rust event bus.
        </p>
      </div>
    </Panel>

    <Panel title="Recent activity" class="u-span-full">
      <Timeline items={toTimelineItems(overview?.timeline || [])} dense />
    </Panel>
  </div>
</div>
