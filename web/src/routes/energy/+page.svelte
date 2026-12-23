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
    Section,
    SettingRow,
    TimeRangePicker,
    errorMessage,
    type AreaSeries,
    type BarDatum,
    type BarStack,
    type RangeOption
  } from '@aelytud/kronos-ui';
  import { getEnergy, getOverview, refreshEnergy, refreshOverview } from '$lib/state/home.svelte.js';
  import { untrack } from 'svelte';
  import { session } from '$lib/state/session.svelte.js';
  import BatteryCard from '$lib/components/BatteryCard.svelte';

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
  const watts = (w: number) => (w >= 1000 ? `${(w / 1000).toFixed(2)} kW` : `${Math.round(w)} W`);

  const storages = $derived((flow?.batteries ?? []).filter((b) => b.kind === 'storage'));
  const backups = $derived((flow?.batteries ?? []).filter((b) => b.kind === 'backup'));
  /** With one source only (the grid) a flow diagram says nothing; a sentence does. */
  const hasFlow = $derived(Boolean(flow && (flow.hasSolar || flow.hasBattery)));
  const hasEnergy = $derived(barData.some((b) => b.value > 0));
  const hasPower = $derived(powerSeries.some((s) => s.data.some((v) => v > 0)));

  /** Everything the page can show, and what is still missing for it. */
  const parts = $derived([
    { title: 'Solar', on: Boolean(flow?.hasSolar), need: 'The power reading of your inverter, with the role “Solar generation”.', href: '/devices' },
    { title: 'Solar or house battery', on: storages.length > 0, need: 'Its power and charge readings, with the two battery roles. Several batteries are fine.', href: '/devices' },
    { title: 'Rack battery', on: backups.length > 0, need: 'A UPS or NAS with a NUT server. Only its address is needed.', href: '/settings?tab=integrations&configure=nut' },
    { title: 'Grid meter', on: Boolean(flow?.hasGridMeter), need: 'A reader on the electricity meter, with the role “Grid meter”. Until then the grid is calculated from the rest.', href: '/devices' }
  ]);
  const missing = $derived(parts.filter((p) => !p.on));
</script>

<PageLayout class="en-page">
  {#snippet header()}
    <PageHeader
      breadcrumbs={[{ label: 'Home' }]}
      title="Solar & energy"
      description="Where the power comes from, where it goes, and how full the batteries are."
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

    {#if energy && flow && t && metered}
      <section class="en-now" class:has-flow={hasFlow}>
        {#if hasFlow}
          <div class="en-flow" aria-label="Power right now">
            <EnergyFlowDiagram
              solarW={flow.solarW}
              homeW={flow.homeW}
              gridImportW={flow.gridImportW}
              gridExportW={flow.gridExportW}
              batteryChargeW={flow.batteryChargeW}
              batteryDischargeW={flow.batteryDischargeW}
              batterySocPct={flow.batterySocPct}
              hasBattery={flow.hasBattery}
              solarKwh={t.solarKwh}
              homeKwh={t.homeKwh}
              gridImportKwh={t.gridImportKwh}
              gridExportKwh={t.gridExportKwh}
              batteryChargedKwh={t.batteryChargedKwh}
              batteryDischargedKwh={t.batteryDischargedKwh}
            />
          </div>
        {:else}
          <div>
            <p class="u-type-label en-muted">Used right now</p>
            <p class="u-type-figure-lg en-figure">{watts(flow.homeW)}</p>
            <p class="en-note">All of it comes from the grid.</p>
          </div>
        {/if}
        <div class="en-day">
          <h2 class="u-type-heading">{range === 'day' ? 'Today' : range === 'week' ? 'Last 7 days' : 'Last 30 days'}</h2>
          <KeyValue
            items={[
              { label: 'Used', value: kwh(t.homeKwh) },
              ...(flow.hasSolar ? [{ label: 'Solar made', value: kwh(t.solarKwh) }] : []),
              ...(flow.hasBattery
                ? [
                    { label: 'Into the battery', value: kwh(t.batteryChargedKwh) },
                    { label: 'Out of the battery', value: kwh(t.batteryDischargedKwh) }
                  ]
                : []),
              { label: 'Bought from the grid', value: kwh(t.gridImportKwh) },
              ...(flow.hasSolar ? [{ label: 'Sold to the grid', value: kwh(t.gridExportKwh) }] : [])
            ]}
          />
          {#if flow.hasSolar}
            <p class="en-note">
              {Math.round(t.selfSufficiencyPct)}&nbsp;% of the use was covered without the grid,
              {Math.round(t.selfConsumptionPct)}&nbsp;% of the solar power stayed in the home.
            </p>
          {/if}
        </div>
      </section>
    {/if}

    {#if storages.length || backups.length}
      <Section title="Batteries">
        <div class="en-batteries">
          {#each [...storages, ...backups] as b (b.kind + b.deviceId)}
            <BatteryCard battery={b} range={range} />
          {/each}
        </div>
      </Section>
    {/if}

    {#if hasPower}
      <div class="en-split">
        <ChartPanel title="Power use" {live} {loading}>
          <AreaChart label="Load" unit="W" series={powerSeries} labels={overview?.telemetry.labels ?? []} height={220} fill legend="list" syncGroup="homemanager-energy" />
        </ChartPanel>
        {#if devicesByPower.length}
          <section class="en-users">
            <h2 class="u-type-heading">Using power now</h2>
            <ol>
              {#each devicesByPower as d (d.entityId)}
                <li>
                  <div class="en-user-head"><span>{d.name}<em>{d.area}</em></span><span>{watts(d.powerW)}</span></div>
                  <div class="en-user-bar"><span style:width="{(d.powerW / maxPowerW) * 100}%"></span></div>
                  <div class="en-user-day">{kwh(d.energyKwh)} so far</div>
                </li>
              {/each}
            </ol>
          </section>
        {/if}
      </div>
    {/if}

    {#if hasFlow && hasEnergy}
      <ChartPanel title="Where the power came from" {live} {loading}>
        <BarChart label="Energy sources" unit="kWh" data={barData} stack={ENERGY_STACKS} legend stats={false} height={220} {loading} />
      </ChartPanel>
    {/if}

    {#if energy && missing.length}
      <Section title={metered || backups.length ? 'Add more' : 'Connect what you have'}>
        {#each missing as p (p.title)}
          <SettingRow title={p.title} description={p.need}>
            <Button size="sm" variant="secondary" href={p.href}>Set up</Button>
          </SettingRow>
        {/each}
      </Section>
    {/if}
  </div>
</PageLayout>

<style>
  .en { display: flex; flex-direction: column; gap: var(--space-8); }
  .en-now { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-8); align-items: center; }
  .en-now.has-flow { grid-template-columns: minmax(0, 1.6fr) minmax(280px, 1fr); }
  .en-flow { min-width: 0; display: flex; align-items: center; justify-content: center; }
  .en-figure { margin: var(--space-1) 0 0; font-variant-numeric: tabular-nums; }
  .en-muted { margin: 0; color: var(--ink-muted); }
  .en-day h2, .en-users h2 { margin: 0 0 var(--space-3); }
  .en-note { margin: var(--space-3) 0 0; font-size: 14px; line-height: 22px; color: var(--ink-muted); }
  .en-batteries { display: grid; grid-template-columns: repeat(auto-fill, minmax(340px, 1fr)); gap: var(--space-4); }
  .en-split { display: grid; grid-template-columns: minmax(0, 1.6fr) minmax(280px, 1fr); gap: var(--space-8); align-items: start; }
  .en-split > :only-child { grid-column: 1 / -1; }
  .en-users ol { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--space-4); }
  .en-user-head { display: flex; justify-content: space-between; gap: var(--space-3); font-size: 14px; font-variant-numeric: tabular-nums; }
  .en-user-head em { margin-left: var(--space-2); font-style: normal; color: var(--ink-subtle); font-size: 13px; }
  .en-user-bar { height: 6px; margin-top: var(--space-2); border-radius: 3px; background: var(--bg-200); overflow: hidden; }
  .en-user-bar span { display: block; height: 100%; border-radius: inherit; background: var(--ink-muted); }
  .en-user-day { margin-top: var(--space-1); font-size: 13px; color: var(--ink-subtle); font-variant-numeric: tabular-nums; }
  @media (max-width: 960px) { .en-now, .en-now.has-flow, .en-split { grid-template-columns: 1fr; } }
</style>
