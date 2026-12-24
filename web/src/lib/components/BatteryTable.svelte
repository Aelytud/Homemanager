<script lang="ts">
  /**
   * The batteries of the home: how full, what they do right now, how long they last. A storage
   * (solar, house) takes part in the power flow; a backup (UPS) waits for an outage.
   */
  import { Table, type TableColumn } from '@aelytud/kronos-ui';
  import { minutes, watts } from '$lib/energy.js';
  import type { EnergyBattery } from '$lib/types/homemanager.js';
  import BatteryTrend from './BatteryTrend.svelte';

  interface Props {
    batteries: EnergyBattery[];
    range: 'day' | 'week' | 'month';
    period: string;
  }
  let { batteries, range, period }: Props = $props();

  function doing(b: EnergyBattery): string {
    if (b.kind === 'backup') {
      const load = b.loadW !== null ? watts(b.loadW) : null;
      if (b.state === 'discharging' || b.state === 'low') return `Power is out, feeds ${load ?? 'the rack'}`;
      return load ? `On mains, ${load} behind it` : 'On mains';
    }
    if (b.state === 'charging') return `Charges with ${watts(b.chargeW)}`;
    if (b.state === 'discharging') return `Gives ${watts(b.dischargeW)}`;
    return 'Idle';
  }
  const low = (b: EnergyBattery) => b.state === 'low' || (b.socPct !== null && b.socPct < 20);

  const columns = $derived<TableColumn<EnergyBattery>[]>([
    { key: 'name', label: 'Name', render: name },
    { key: 'soc', label: 'Charge', render: level },
    { key: 'state', label: 'Now', text: doing },
    { key: 'lasts', label: 'Lasts', num: true, text: (b) => (b.runtimeMin === null ? '' : minutes(b.runtimeMin)) },
    ...(batteries.some((b) => b.trendEntityId) ? [{ key: 'trend', label: period, width: '40%', optional: true, render: trend }] : [])
  ]);
</script>

{#snippet name(b: EnergyBattery)}
  <span class="hm-cell"><b>{b.name}</b><small>{b.kind === 'backup' ? 'Backup for power cuts' : 'Solar or house battery'}</small></span>
{/snippet}
{#snippet level(b: EnergyBattery)}
  {#if b.socPct === null}Not measured{:else}
    <span class="bl"><span class="bl-pct">{Math.round(b.socPct)} %</span><span class="bl-bar" class:is-low={low(b)} aria-hidden="true"><span style:width="{b.socPct}%"></span></span></span>
  {/if}
{/snippet}
{#snippet trend(b: EnergyBattery)}<BatteryTrend battery={b} {range} />{/snippet}

<Table {columns} rows={batteries} rowKey={(b) => b.kind + b.deviceId} />

<style>
  .bl { display: inline-flex; align-items: center; white-space: nowrap; }
  .bl-pct { width: 52px; font-weight: 600; font-variant-numeric: tabular-nums; }
  .bl-bar { width: 120px; height: 14px; padding: 2px; border: 1px solid var(--ink-muted); }
  .bl-bar span { display: block; height: 100%; background: var(--energy-battery); }
  .bl-bar.is-low span { background: var(--danger); }
  @media (max-width: 720px) { .bl-bar { display: none; } }
</style>
