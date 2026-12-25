<script lang="ts">
  import { EnergyFlow, AreaChart, Button, Callout, PageHeader, PageLayout, Table, TimeRangePicker, errorMessage, type AreaSeries, type RangeOption, type TableColumn, Reveal } from '@aelytud/kronos-ui';
  import { getEnergy, getOverview, refreshEnergy, refreshOverview } from '$lib/state/home.svelte.js';
  import { untrack } from 'svelte';
  import { session } from '$lib/state/session.svelte.js';
  import BatteryTable from '$lib/components/BatteryTable.svelte';
  import EnergyChart from '$lib/components/EnergyChart.svelte';
  import { energyParts, kwh, watts } from '$lib/energy.js';
  import type { EnergyDeviceBreakdown } from '$lib/types/homemanager.js';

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
  const flow = $derived(energy?.flow);
  const metered = $derived(Boolean(flow?.metered));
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

  const period = $derived(range === 'day' ? 'Last 24 hours' : range === 'week' ? 'Last 7 days' : 'Last 30 days');
  const before = $derived(range === 'day' ? 'The 24 hours before' : range === 'week' ? 'The 7 days before' : 'The 30 days before');
  const powerSeries = $derived<AreaSeries[]>([
    { name: period, color: 'amber', data: overview?.telemetry.currentW ?? [] },
    { name: before, color: 'sky', data: overview?.telemetry.yesterdayW ?? [], muted: true }
  ]);
  const hasPower = $derived(powerSeries.some((s) => s.data.some((v) => v > 0)));
  const buckets = $derived(energy?.buckets ?? []);
  const hasEnergy = $derived(buckets.some((b) => b.homeKwh >= 0.05 || b.solarKwh >= 0.05 || b.gridImportKwh >= 0.05));
  const devicesByPower = $derived((energy?.byDevice ?? []).slice().sort((a, b) => b.powerW - a.powerW));
  const batteries = $derived([...(flow?.batteries ?? [])].sort((a, b) => b.kind.localeCompare(a.kind)));

  /** The period as a bill: only columns for what exists in this home. */
  const bill = $derived(
    flow && t
      ? [
          ...(flow.hasSolar ? [{ name: 'Solar made', v: t.solarKwh }] : []),
          { name: 'Bought from the grid', v: t.gridImportKwh },
          ...(flow.hasSolar ? [{ name: 'Sold to the grid', v: t.gridExportKwh }] : []),
          ...(flow.hasBattery
            ? [
                { name: 'Battery charged', v: t.batteryChargedKwh },
                { name: 'Battery discharged', v: t.batteryDischargedKwh }
              ]
            : []),
          { name: 'Used in total', v: t.homeKwh }
        ]
      : []
  );

  const deviceColumns = $derived<TableColumn<EnergyDeviceBreakdown>[]>([
    { key: 'name', label: 'Device' },
    { key: 'area', label: 'Room', muted: true },
    { key: 'powerW', label: 'Now', num: true, text: (d) => watts(d.powerW) },
    { key: 'energyKwh', label: period, num: true, text: (d) => kwh(d.energyKwh) },
    { key: 'sharePct', label: 'Share', num: true, text: (d) => `${Math.round(d.sharePct)} %` }
  ]);

  async function reload(): Promise<boolean> {
    await selectRange(range);
    return failure === null;
  }

  const missing = $derived(
    [
      !flow?.hasSolar && 'solar power',
      !flow?.batteries.some((b) => b.kind === 'storage') && 'a house battery',
      !flow?.hasGridMeter && 'the electricity meter'
    ].filter(Boolean) as string[]
  );
  const list = (w: string[]) => (w.length < 2 ? (w[0] ?? '') : `${w.slice(0, -1).join(', ')} and ${w.at(-1)}`);
</script>

<PageLayout class="en-page">
  {#snippet header()}
    <PageHeader breadcrumbs={[{ label: 'Home' }]} title="Solar & energy">
      {#snippet actions()}
        <TimeRangePicker
          options={rangeOptions}
          value={range}
          refresh={refreshSec}
          refreshing={loading}
          onchange={(v) => void selectRange(v)}
          onrefreshchange={(s) => (refreshSec = s)}
          onrefresh={reload}
        />
      {/snippet}
    </PageHeader>
  {/snippet}

  <div class="en">
    <Reveal when={failure}><Callout tone="danger" word="Refresh failed">{failure}</Callout></Reveal>

    {#if energy && flow && t && metered}
      <section>
        <h2>Right now</h2>
        <EnergyFlow {...energyParts(flow, energy.byDevice)} />
      </section>

      <section>
        <h2>{period}</h2>
        {#if hasEnergy}
          <EnergyChart {buckets} />
          <dl class="en-bill">
            {#each bill as c (c.name)}
              <div><dt>{c.name}</dt><dd>{kwh(c.v)}</dd></div>
            {/each}
            {#if flow.hasSolar}
              <div><dt>Covered without the grid</dt><dd>{Math.round(t.selfSufficiencyPct)} %</dd></div>
            {/if}
          </dl>
        {:else}
          <p class="en-none">Nothing recorded for this time yet. The first hour shows up once it is over.</p>
        {/if}
      </section>
    {/if}

    {#if batteries.length}
      <section>
        <h2>{batteries.length === 1 ? 'Battery' : 'Batteries'}</h2>
        <BatteryTable {batteries} {range} {period} />
      </section>
    {/if}

    {#if hasPower}
      <section>
        <h2>Power drawn</h2>
        <AreaChart label="Load" unit="W" series={powerSeries} labels={overview?.telemetry.labels ?? []} height={240} drawStyle="step" legend="list" />
      </section>
    {/if}

    {#if devicesByPower.length}
      <section>
        <h2>Measured devices</h2>
        <Table columns={deviceColumns} rows={devicesByPower} rowKey={(d) => d.entityId} />
      </section>
    {/if}

    {#if energy && missing.length}
      <p class="en-missing">
        {metered ? 'Not measured yet' : 'Nothing measures power yet. This page fills in from'}{metered ? ': ' : ' '}{list(missing)}.
        <Button size="sm" variant="secondary" href="/devices/add">Add a meter or inverter</Button>
      </p>
    {/if}
  </div>
</PageLayout>

<style>
  .en { display: flex; flex-direction: column; gap: var(--space-10, 40px); }
  .en h2 { margin: 0 0 var(--space-4); font-size: 16px; line-height: 24px; font-weight: 600; }
  .en-bill { display: grid; grid-template-columns: repeat(auto-fit, minmax(280px, 1fr)); column-gap: var(--space-10, 40px); margin: var(--space-6) 0 0; font-size: 14px; line-height: 20px; }
  .en-bill > div { display: flex; justify-content: space-between; gap: var(--space-4); padding: var(--space-3) 0; border-bottom: 1px solid var(--line); }
  .en-bill dt { color: var(--ink-muted); }
  .en-bill dd { margin: 0; font-variant-numeric: tabular-nums; }
  .en-none { margin: 0; font-size: 14px; line-height: 20px; color: var(--ink-muted); }
  .en-missing { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-3); margin: 0; font-size: 14px; color: var(--ink-muted); }
</style>
