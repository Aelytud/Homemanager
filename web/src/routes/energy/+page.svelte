<script lang="ts">
  import {
    AreaChart,
    BarChart,
    BarGauge,
    Card,
    ChartPanel,
    EnergyFlowDiagram,
    Gauge,
    KpiStrip,
    PageHeader,
    TimeRangePicker,
    type AreaSeries,
    type BarDatum,
    type BarGaugeItem,
    type BarStack,
    type KpiItem,
    type RangeOption
  } from '@aelytud/kronos-ui';
  import { getEnergy, getOverview, refreshEnergy } from '$lib/state/home.svelte.js';

  let range = $state<'day' | 'week' | 'month'>('day');
  let refreshSec = $state(30);
  let loading = $state(false);

  const rangeOptions: RangeOption[] = [
    { value: 'day', label: 'Today (24 h)', short: 'Today', shortcut: '1' },
    { value: 'week', label: 'Last 7 days', short: '7 d', shortcut: '2' },
    { value: 'month', label: 'Last 30 days', short: '30 d', shortcut: '3' }
  ];

  const energy = $derived(getEnergy());
  const overview = $derived(getOverview());

  async function selectRange(next: string): Promise<void> {
    const valid = next === 'week' || next === 'month' ? next : 'day';
    range = valid;
    loading = true;
    try {
      await refreshEnergy(valid);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (!energy) {
      void selectRange(range);
    }
  });

  $effect(() => {
    if (refreshSec <= 0) return;
    const timer = setInterval(() => {
      void selectRange(range);
    }, refreshSec * 1000);
    return () => clearInterval(timer);
  });

  const kpis = $derived<KpiItem[]>([
    {
      label: 'Solar produced',
      value: (energy?.totals.solarKwh ?? 0).toFixed(1),
      unit: 'kWh'
    },
    {
      label: 'Home consumed',
      value: (energy?.totals.homeKwh ?? 0).toFixed(1),
      unit: 'kWh'
    },
    {
      label: 'Grid imported',
      value: (energy?.totals.gridImportKwh ?? 0).toFixed(1),
      unit: 'kWh'
    },
    {
      label: 'Grid exported',
      value: (energy?.totals.gridExportKwh ?? 0).toFixed(1),
      unit: 'kWh'
    }
  ]);

  const ENERGY_STACKS: BarStack[] = [
    { name: 'Solar direct', tone: 'amber' },
    { name: 'Battery discharge', tone: 'emerald' },
    { name: 'Grid import', tone: 'sky' }
  ];

  const barData = $derived<BarDatum[]>(
    (energy?.buckets ?? []).map((b) => {
      const solarDirect = Math.max(0, b.solarKwh - b.gridExportKwh - b.batteryChargeKwh);
      const total = solarDirect + b.batteryDischargeKwh + b.gridImportKwh;
      return {
        label: b.label,
        tip: `${b.tip}: ${b.homeKwh.toFixed(2)} kWh home · ${b.solarKwh.toFixed(2)} kWh solar`,
        value: Number(total.toFixed(2)),
        parts: [
          Number(solarDirect.toFixed(2)),
          Number(b.batteryDischargeKwh.toFixed(2)),
          Number(b.gridImportKwh.toFixed(2))
        ]
      };
    })
  );

  const powerSeries = $derived<AreaSeries[]>([
    { name: 'Today load', color: 'amber', data: overview?.telemetry.currentW ?? [] },
    { name: 'Yesterday baseline', color: 'sky', data: overview?.telemetry.yesterdayW ?? [], muted: true }
  ]);

  const maxPowerW = $derived(
    Math.max(500, ...(energy?.byDevice ?? []).map((d) => d.powerW))
  );

  const deviceGauges = $derived<BarGaugeItem[]>(
    (energy?.byDevice ?? []).map((d, idx) => ({
      label: `${d.name} (${d.area})`,
      value: d.powerW,
      max: maxPowerW,
      display: `${Math.round(d.powerW)} W · ${d.energyKwh.toFixed(1)} kWh`,
      color: idx === 0 ? 'amber' : idx === 1 ? 'teal' : 'sky',
      warnAt: 0.78,
      dangerAt: 0.92
    }))
  );
</script>

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Energy' }]}
    title="Solar & energy"
    description="Live photovoltaic generation, battery buffer, grid exchange, and device-level consumption."
  >
    {#snippet actions()}
      <TimeRangePicker
        options={rangeOptions}
        value={range}
        refresh={refreshSec}
        refreshing={loading}
        onchange={(v) => void selectRange(v)}
        onrefreshchange={(s) => (refreshSec = s)}
        onrefresh={() => void selectRange(range)}
      />
    {/snippet}
  </PageHeader>

  <div class="u-main-body" style="padding: 0 var(--space-6) var(--space-8); display: flex; flex-direction: column; gap: var(--space-5)">
    <div class="h-energy-hero">
      <Card title="Power distribution" description="Live flow across solar, battery storage, grid tie, and home load">
        <EnergyFlowDiagram
          solarW={energy?.flow.solarW ?? 0}
          homeW={energy?.flow.homeW ?? 0}
          gridImportW={energy?.flow.gridImportW ?? 0}
          gridExportW={energy?.flow.gridExportW ?? 0}
          batteryChargeW={energy?.flow.batteryChargeW ?? 0}
          batteryDischargeW={energy?.flow.batteryDischargeW ?? 0}
          batterySocPct={energy?.flow.batterySocPct ?? null}
          solarKwh={energy?.totals.solarKwh ?? 0}
          homeKwh={energy?.totals.homeKwh ?? 0}
          gridImportKwh={energy?.totals.gridImportKwh ?? 0}
          gridExportKwh={energy?.totals.gridExportKwh ?? 0}
          batteryChargedKwh={energy?.totals.batteryChargedKwh ?? 0}
          batteryDischargedKwh={energy?.totals.batteryDischargedKwh ?? 0}
          hasBattery={energy?.flow.hasBattery ?? false}
        />
      </Card>

      <div style="display: flex; flex-direction: column; gap: var(--space-4)">
        <Card title="Self-reliance ratios">
          <div class="h-energy-gauges">
            <Gauge
              value={energy?.totals.selfConsumptionPct ?? 0}
              min={0}
              max={100}
              label="Solar self-consumed"
              unit="%"
              tone="info"
              sub="Stays on site"
            />
            <Gauge
              value={energy?.totals.selfSufficiencyPct ?? 0}
              min={0}
              max={100}
              label="Home self-sufficient"
              unit="%"
              tone="success"
              sub="Non-grid share"
            />
          </div>
        </Card>

        <Card title="Battery reserve" description="Home battery storage">
          <div style="display: flex; align-items: center; justify-content: space-between; gap: var(--space-4)">
            <Gauge
              value={energy?.flow.batterySocPct ?? 0}
              min={0}
              max={100}
              label="State of charge"
              unit="%"
              size={112}
              sub={energy?.flow.batteryChargeW
                ? `+${Math.round(energy.flow.batteryChargeW)} W charging`
                : energy?.flow.batteryDischargeW
                  ? `-${Math.round(energy.flow.batteryDischargeW)} W discharging`
                  : 'Idle'}
            />
            <div style="display: flex; flex-direction: column; gap: var(--space-2); font-size: 13px">
              <div>
                <span style="color: var(--ink-muted)">Charged:</span>
                <span class="u-num" style="font-weight: 500"> {(energy?.totals.batteryChargedKwh ?? 0).toFixed(1)} kWh</span>
              </div>
              <div>
                <span style="color: var(--ink-muted)">Discharged:</span>
                <span class="u-num" style="font-weight: 500"> {(energy?.totals.batteryDischargedKwh ?? 0).toFixed(1)} kWh</span>
              </div>
            </div>
          </div>
        </Card>
      </div>
    </div>

    <KpiStrip items={kpis} />

    <ChartPanel
      title="Energy sources over time"
      description="Stacked contribution to household energy demand across solar direct, battery buffer, and grid import"
      live={refreshSec > 0}
      {loading}
    >
      <BarChart
        label="Energy sources"
        unit="kWh"
        data={barData}
        stack={ENERGY_STACKS}
        legend
        height={240}
        {loading}
      />
    </ChartPanel>

    <div class="h-form-grid">
      <ChartPanel
        title="Home demand profile"
        description="Real-time load in Watts compared to yesterday baseline"
        live={refreshSec > 0}
        {loading}
      >
        <AreaChart
          label="Load"
          unit="W"
          series={powerSeries}
          labels={overview?.telemetry.labels ?? []}
          height={230}
          fill
          toolbar
          exportable
          syncGroup="homemanager-energy"
          legend="table"
        />
      </ChartPanel>

      <ChartPanel
        title="Monitored devices"
        description="Largest active household electrical loads"
        {loading}
      >
        <BarGauge items={deviceGauges} {loading} />
      </ChartPanel>
    </div>
  </div>
</div>
