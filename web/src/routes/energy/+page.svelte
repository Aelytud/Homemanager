<script lang="ts">
  import {
    AreaChart,
    BarChart,
    Button,
    Callout,
    ChartPanel,
    EnergyFlowDiagram,
    KeyValue,
    PageHeader,
    PageLayout,
    Progress,
    TimeRangePicker,
    errorMessage,
    type AreaSeries,
    type BarDatum,
    type BarStack,
    type RangeOption
  } from '@aelytud/kronos-ui';
  import { getEnergy, getEntities, getOverview, refreshEnergy, refreshOverview } from '$lib/state/home.svelte.js';
  import { untrack } from 'svelte';
  import { session } from '$lib/state/session.svelte.js';
  import { hasPowerMeter } from '$lib/entity.js';

  let range = $state<'day' | 'week' | 'month'>('day');
  let refreshSec = $state(30);
  let loading = $state(false);

  const rangeOptions: RangeOption[] = [
    { value: 'day', label: 'Today (24 h)', short: 'Today', shortcut: '1' },
    { value: 'week', label: 'Last 7 days', short: '7 d', shortcut: '2' },
    { value: 'month', label: 'Last 30 days', short: '30 d', shortcut: '3' }
  ];

  const energy = $derived(getEnergy(range));
  const overview = $derived(getOverview(range));
  /** Something measures power: a meter, a plug, an inverter. Without one there is nothing "live". */
  const metered = $derived(hasPowerMeter(getEntities()));
  const live = $derived(metered && refreshSec > 0);

  let failure = $state<string | null>(null);
  let generation = 0;

  async function selectRange(next: string): Promise<void> {
    const current = ++generation;
    range = next === 'week' || next === 'month' ? next : 'day';
    loading = true;
    failure = null;
    try {
      await Promise.all([refreshEnergy(range), refreshOverview(range)]);
    } catch (err) {
      if (current === generation) failure = errorMessage(err);
    } finally {
      if (current === generation) loading = false;
    }
  }

  // The layout and the page share the initial request via the per-range cache.
  $effect(() => {
    if (session.can('energy.read')) void untrack(() => selectRange(range));
  });

  $effect(() => {
    if (!live) return;
    const timer = setInterval(() => {
      if (!loading && !document.hidden) void selectRange(range);
    }, refreshSec * 1000);
    return () => clearInterval(timer);
  });

  const t = $derived(energy?.totals);

  const ENERGY_STACKS: BarStack[] = [
    { name: 'Solar', tone: 'amber' },
    { name: 'Battery', tone: 'emerald' },
    { name: 'Grid', tone: 'sky' }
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

  const period = $derived(range === 'day' ? '24 hours' : range === 'week' ? '7 days' : '30 days');
  const powerSeries = $derived<AreaSeries[]>([
    { name: `Last ${period}`, color: 'amber', data: overview?.telemetry.currentW ?? [] },
    { name: `Previous ${period}`, color: 'sky', data: overview?.telemetry.yesterdayW ?? [], muted: true }
  ]);

  const devicesByPower = $derived((energy?.byDevice ?? []).slice().sort((a, b) => b.powerW - a.powerW));
  const maxPowerW = $derived(Math.max(1, ...devicesByPower.map((d) => d.powerW)));
  const kwh = (n: number | undefined) => `${(n ?? 0).toFixed(1)} kWh`;
  const battery = $derived(
    energy
      ? energy.flow.batteryChargeW
        ? `charging at ${Math.round(energy.flow.batteryChargeW)} W`
        : energy.flow.batteryDischargeW
          ? `giving ${Math.round(energy.flow.batteryDischargeW)} W to the home`
          : 'idle'
      : ''
  );
</script>

<PageLayout class="en-page">
  {#snippet header()}
    <PageHeader
      breadcrumbs={[{ label: 'Home' }]}
      title="Solar & energy"
      description="Where the home's power comes from right now, and how the day went."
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
  {/snippet}

  <div class="en">
    {#if failure}<Callout tone="danger" word="Refresh failed">{failure}</Callout>{/if}
    {#if !metered}
      <section class="en-none">
        <div>
          <h2>No power meter connected yet</h2>
          <p>
            This page fills in once something measures power: a smart meter reader, a plug with power
            measurement or your solar inverter. Connect it through a bridge, then tell Homemanager what it
            measures (home total, solar, grid or battery) in its device settings.
          </p>
          <div class="en-none-actions">
            <Button variant="primary" href="/settings?tab=integrations">Connect a bridge</Button>
            <Button variant="ghost" href="/devices">Assign a meter</Button>
          </div>
        </div>
      </section>
    {/if}
    <section class="en-hero" class:is-idle={!metered}>
      <div class="en-flow" aria-label="Power right now">
        {#if energy}
          <EnergyFlowDiagram
            solarW={energy.flow.solarW}
            homeW={energy.flow.homeW}
            gridImportW={energy.flow.gridImportW}
            gridExportW={energy.flow.gridExportW}
            batteryChargeW={energy.flow.batteryChargeW}
            batteryDischargeW={energy.flow.batteryDischargeW}
            batterySocPct={energy.flow.batterySocPct}
            hasBattery={energy.flow.hasBattery}
            solarKwh={t?.solarKwh}
            homeKwh={t?.homeKwh}
            gridImportKwh={t?.gridImportKwh}
            gridExportKwh={t?.gridExportKwh}
          />
        {/if}
      </div>
      {#if energy && t}
        <div class="en-day">
          <h2>{range === 'day' ? 'Today' : range === 'week' ? 'Last 7 days' : 'Last 30 days'}</h2>
          <KeyValue
            items={[
              { label: 'Solar made', value: kwh(t.solarKwh) },
              { label: 'Home used', value: kwh(t.homeKwh) },
              { label: 'Bought from the grid', value: kwh(t.gridImportKwh) },
              { label: 'Sold to the grid', value: kwh(t.gridExportKwh) }
            ]}
          />
          <p class="en-note">
            The home covered <strong>{Math.round(t.selfSufficiencyPct)}&nbsp;%</strong> of what it used without the grid,
            and kept {Math.round(t.selfConsumptionPct)}&nbsp;% of the solar power for itself.
          </p>
          {#if energy.flow.batterySocPct !== null}
            <div class="en-battery">
              <Progress label={`Battery ${Math.round(energy.flow.batterySocPct)} %`} meta={battery} value={energy.flow.batterySocPct} max={100} />
            </div>
          {/if}
        </div>
      {/if}
    </section>

    <ChartPanel title="Where the power came from" {live} {loading}>
      <BarChart label="Energy sources" unit="kWh" data={barData} stack={ENERGY_STACKS} legend stats={false} height={220} {loading} />
    </ChartPanel>

    <div class="en-split">
      <ChartPanel title="Power use by period" {live} {loading}>
        <AreaChart label="Load" unit="W" series={powerSeries} labels={overview?.telemetry.labels ?? []} height={220} fill legend="list" syncGroup="homemanager-energy" />
      </ChartPanel>

      <section class="en-users">
        <h2>Using power now</h2>
        {#if devicesByPower.length}
          <ol>
            {#each devicesByPower as d (d.entityId)}
              <li>
                <div class="en-user-head"><span>{d.name}<em>{d.area}</em></span><span>{Math.round(d.powerW)} W</span></div>
                <div class="en-user-bar"><span style:width="{(d.powerW / maxPowerW) * 100}%"></span></div>
                <div class="en-user-day">{kwh(d.energyKwh)} so far</div>
              </li>
            {/each}
          </ol>
        {:else}
          <p class="en-note">No device reports its power use.</p>
        {/if}
      </section>
    </div>
  </div>
</PageLayout>

<style>
  .en { display: flex; flex-direction: column; gap: var(--space-8); }
  .en-none { display: block; padding: var(--space-8); border-radius: var(--radius-lg); background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line); }
  .en-none h2 { margin: 0 0 var(--space-2); font-size: 18px; line-height: 26px; font-weight: 600; }
  .en-none p { margin: 0; max-width: 62ch; color: var(--ink-muted); font-size: 14px; line-height: 22px; }
  .en-none-actions { display: flex; gap: var(--space-2); margin-top: var(--space-4); }
  .en-hero.is-idle { opacity: 0.45; }
  .en-hero { display: grid; grid-template-columns: minmax(0, 1.6fr) minmax(280px, 1fr); gap: var(--space-8); align-items: center; }
  .en-flow { min-width: 0; display: flex; align-items: center; justify-content: center; }
  .en-day h2, .en-users h2 { margin: 0 0 var(--space-3); font-size: 16px; line-height: 24px; font-weight: 600; }
  .en-note { margin: var(--space-4) 0 0; font-size: 14px; line-height: 22px; color: var(--ink-muted); }
  .en-note strong { color: var(--ink); font-weight: 500; }
  .en-battery { margin-top: var(--space-4); }
  .en-user-head { display: flex; justify-content: space-between; gap: var(--space-3); font-size: 14px; font-variant-numeric: tabular-nums; }
  .en-user-bar { height: 6px; margin-top: var(--space-2); border-radius: 3px; background: var(--bg-200); overflow: hidden; }
  .en-split { display: grid; grid-template-columns: minmax(0, 1.6fr) minmax(280px, 1fr); gap: var(--space-8); align-items: start; }
  .en-users ol { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--space-4); }
  .en-user-head em { margin-left: var(--space-2); font-style: normal; color: var(--ink-subtle); font-size: 13px; }
  .en-user-bar span { display: block; height: 100%; border-radius: inherit; background: var(--ink-muted); }
  .en-user-day { margin-top: var(--space-1); font-size: 13px; color: var(--ink-subtle); font-variant-numeric: tabular-nums; }
  @media (max-width: 960px) { .en-hero, .en-split { grid-template-columns: 1fr; } }
</style>
