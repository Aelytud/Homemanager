<script lang="ts">
  /** A UPS or house battery: how full it is, what it does and how long it lasts. */
  import { minutes, watts } from '$lib/energy.js';
  import type { EnergyBattery } from '$lib/types/homemanager.js';
  import CardFrame from './CardFrame.svelte';

  interface Props {
    title: string;
    battery: EnergyBattery;
  }
  let { title, battery: b }: Props = $props();
  const out = $derived(b.kind === 'backup' && (b.state === 'discharging' || b.state === 'low'));
  const state = $derived(
    out ? 'Power is out' : b.kind === 'backup' ? (b.state === 'unknown' ? 'State unknown' : b.state === 'charging' ? 'On mains, charging' : 'On mains') : b.state === 'charging' ? `Charges with ${watts(b.chargeW)}` : b.state === 'discharging' ? `Gives ${watts(b.dischargeW)}` : 'Idle'
  );
  const low = $derived(b.state === 'low' || (b.socPct !== null && b.socPct < 20));
</script>

<CardFrame title={title || b.name} aside={state} href="/energy">
  <div class="bc">
    <span class="bc-soc">{b.socPct === null ? '?' : Math.round(b.socPct)}<small>%</small></span>
    <span class="bc-bar" class:is-low={low} class:is-out={out && !low} role="meter" aria-label="Charge of {b.name}" aria-valuemin={0} aria-valuemax={100} aria-valuenow={b.socPct ?? 0}><i style:width="{b.socPct ?? 0}%"></i></span>
    <p>
      {#if b.loadW !== null}<span>{watts(b.loadW)} connected</span>{/if}
      {#if b.runtimeMin !== null}<span>{out ? `${minutes(b.runtimeMin)} left` : `Lasts ${minutes(b.runtimeMin)}`}</span>{/if}
    </p>
  </div>
</CardFrame>

<style>
  .bc { flex: 1; min-height: 0; display: flex; flex-direction: column; justify-content: center; gap: var(--space-2); }
  .bc-soc { font-size: 40px; line-height: 44px; font-weight: 300; font-variant-numeric: tabular-nums; }
  .bc-soc small { margin-left: var(--space-1); font-size: 18px; color: var(--ink-muted); }
  .bc-bar { height: 8px; border-radius: 4px; background: var(--data-track); overflow: hidden; }
  .bc-bar i { display: block; height: 100%; border-radius: inherit; background: var(--energy-battery); }
  .bc-bar.is-out i { background: var(--warning); }
  .bc-bar.is-low i { background: var(--danger); }
  p { display: flex; justify-content: space-between; gap: var(--space-3); margin: 0; min-height: 20px; font-size: 14px; line-height: 20px; color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; }
</style>
