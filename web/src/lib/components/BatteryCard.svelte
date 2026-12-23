<script lang="ts">
  /**
   * One battery: how full it is, what it does right now and how that went lately. A storage
   * (solar, house) takes part in the power flow; a backup (UPS) waits for the grid to fail.
   */
  import { Card, Status } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import type { EnergyBattery } from '$lib/types/homemanager.js';
  import TrendChart from './TrendChart.svelte';

  interface Props {
    battery: EnergyBattery;
    range: 'day' | 'week' | 'month';
  }
  let { battery: b, range }: Props = $props();

  const backup = $derived(b.kind === 'backup');
  const soc = $derived(b.socPct ?? 0);
  const low = $derived(b.state === 'low' || (b.socPct !== null && b.socPct < 20));

  const watts = (w: number) => (w >= 1000 ? `${(w / 1000).toFixed(2)} kW` : `${Math.round(w)} W`);
  const minutes = (m: number) => (m >= 120 ? `${(m / 60).toFixed(1)} h` : `${Math.round(m)} min`);

  const STATE = {
    charging: { word: 'charging', tone: 'success' },
    discharging: { word: 'in use', tone: 'warning' },
    low: { word: 'almost empty', tone: 'danger' },
    standby: { word: 'ready', tone: 'success' },
    unknown: { word: 'no state', tone: undefined }
  } as const;
  const status = $derived(STATE[b.state] ?? STATE.unknown);

  const sentence = $derived.by(() => {
    if (backup) {
      const load = b.loadW !== null ? watts(b.loadW) : null;
      if (b.state === 'discharging' || b.state === 'low') return `The grid is down. It feeds the rack${load ? ` with ${load}` : ''}.`;
      return load ? `The rack draws ${load}.` : 'The grid feeds the rack.';
    }
    if (b.state === 'charging') return `Charging with ${watts(b.chargeW)}.`;
    if (b.state === 'discharging') return `Gives ${watts(b.dischargeW)} to the home.`;
    return 'Neither charging nor giving power.';
  });

  let trend = $state<{ labels: string[]; values: number[] }>({ labels: [], values: [] });
  const RANGE = { day: '24h', week: '7d', month: '30d' } as const;
  $effect(() => {
    const id = b.trendEntityId;
    const span = RANGE[range];
    if (!id) return;
    let stale = false;
    void api
      .get<{ points: { recordedAt: string; numericValue?: number | null }[] }>(`/api/v1/entities/${encodeURIComponent(id)}/history?range=${span}`)
      .then((r) => {
        if (stale) return;
        const points = r.points.filter((p) => typeof p.numericValue === 'number');
        trend = {
          labels: points.map((p) =>
            new Date(p.recordedAt).toLocaleString(undefined, span === '24h' ? { timeStyle: 'short' } : { dateStyle: 'short', timeStyle: 'short' })
          ),
          values: points.map((p) => p.numericValue as number)
        };
      })
      .catch(() => undefined);
    return () => {
      stale = true;
    };
  });
</script>

<Card title={b.name} description={backup ? 'Backup for the rack' : 'Solar or house battery'}>
  {#snippet aside()}<Status tone={status.tone}>{status.word}</Status>{/snippet}
  <div class="bc-row">
    <span class="u-type-figure bc-soc">{b.socPct === null ? '–' : `${Math.round(b.socPct)} %`}</span>
    {#if b.runtimeMin !== null}<span class="bc-muted">lasts {minutes(b.runtimeMin)}</span>{/if}
  </div>
  <div class="bc-bar" class:is-low={low} role="meter" aria-label="Charge" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(soc)}>
    <span style:width="{soc}%"></span>
  </div>
  <p class="bc-text">{sentence}</p>
  {#if trend.values.length > 2}
    <p class="u-type-label bc-muted bc-trend-title">{backup ? 'Load' : 'Charge'}</p>
    <div class="bc-trend"><TrendChart values={trend.values} labels={trend.labels} unit={backup ? 'W' : '%'} label={`${b.name} ${backup ? 'load' : 'charge'}`} /></div>
  {/if}
</Card>

<style>
  .bc-row { display: flex; align-items: baseline; justify-content: space-between; gap: var(--space-3); margin-top: var(--space-3); }
  .bc-soc { font-variant-numeric: tabular-nums; }
  .bc-muted { color: var(--ink-muted); font-size: 13px; }
  .bc-bar { height: 10px; margin-top: var(--space-2); border-radius: 5px; background: var(--bg-200); overflow: hidden; }
  .bc-bar span { display: block; height: 100%; border-radius: inherit; background: var(--success); transition: width 400ms ease; }
  .bc-bar.is-low span { background: var(--danger); }
  .bc-text { margin: var(--space-3) 0 0; font-size: 14px; line-height: 20px; color: var(--ink); }
  .bc-trend-title { margin: var(--space-4) 0 var(--space-1); }
  .bc-trend { height: 72px; }
</style>
