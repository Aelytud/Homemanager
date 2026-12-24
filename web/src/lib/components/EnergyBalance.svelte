<script lang="ts">
  /**
   * The power balance as two bars of the same length: where the power comes from and where it
   * goes, both drawn to scale. What does not fit into its piece is written behind the bar.
   */
  import type { EnergyDeviceBreakdown, EnergyFlow } from '$lib/types/homemanager.js';
  import { watts } from '$lib/energy.js';

  interface Props {
    flow: EnergyFlow;
    devices: EnergyDeviceBreakdown[];
  }
  let { flow, devices }: Props = $props();

  interface Part {
    name: string;
    w: number;
    kind: 'solar' | 'battery' | 'grid' | 'use' | 'rest';
  }

  const sources = $derived<Part[]>(
    (
      [
        { name: 'Solar', w: flow.solarW, kind: 'solar' },
        { name: 'Battery', w: flow.batteryDischargeW, kind: 'battery' },
        { name: 'Grid', w: flow.gridImportW, kind: 'grid' }
      ] satisfies Part[]
    ).filter((p) => p.w > 0)
  );

  /** The largest devices by name, the rest of the home as one piece. Overlapping meters are left out. */
  const uses = $derived.by<Part[]>(() => {
    const top: Part[] = [];
    let left = flow.homeW;
    for (const d of [...devices].sort((a, b) => b.powerW - a.powerW).slice(0, 5)) {
      if (d.powerW < 1 || d.powerW > left + 1) continue;
      top.push({ name: d.name, w: d.powerW, kind: 'use' });
      left -= d.powerW;
    }
    if (left >= 1) top.push({ name: top.length ? 'Everything else' : 'Home', w: left, kind: top.length ? 'rest' : 'use' });
    if (flow.batteryChargeW > 0) top.push({ name: 'Into the battery', w: flow.batteryChargeW, kind: 'battery' });
    if (flow.gridExportW > 0) top.push({ name: 'Sold', w: flow.gridExportW, kind: 'grid' });
    return top;
  });

  const rows = $derived([
    { title: 'From', parts: sources },
    { title: 'To', parts: uses }
  ]);
  const sum = (parts: Part[]) => parts.reduce((n, p) => n + p.w, 0);
  /** Both bars share one scale; measured values never add up exactly. */
  const full = $derived(Math.max(1, sum(sources), sum(uses)));
  let width = $state(0);
  const fits = (p: Part) => (p.w / full) * width >= 92;
</script>

<div class="eb-box">
<div class="eb">
  {#each rows as r (r.title)}
    <span class="eb-title">{r.title}</span>
    <div class="eb-bar" bind:clientWidth={width} role="img" aria-label={`${r.title}: ${r.parts.map((p) => `${p.name} ${watts(p.w)}`).join(', ') || 'nothing'}`}>
      {#each r.parts as p (p.name)}
        <span class="eb-part is-{p.kind}" style:width="{(p.w / full) * 100}%" title={`${p.name} ${watts(p.w)}`}>
          {#if fits(p)}<b>{p.name}</b><i>{watts(p.w)}</i>{/if}
        </span>
      {/each}
    </div>
    <span class="eb-sum">{watts(sum(r.parts))}</span>
    {#if r.parts.some((p) => !fits(p))}
      <span class="eb-small">{r.parts.filter((p) => !fits(p)).map((p) => `${p.name} ${watts(p.w)}`).join(', ')}</span>
    {/if}
  {/each}
</div>
</div>

<style>
  .eb-box { container-type: inline-size; }
  .eb { display: grid; grid-template-columns: 48px minmax(0, 1fr) auto; gap: var(--space-2) var(--space-4); align-items: center; }
  .eb-title { font-size: 14px; color: var(--ink-muted); }
  .eb-bar { display: flex; gap: 2px; height: 52px; min-width: 0; }
  .eb-part { display: flex; flex-direction: column; justify-content: center; min-width: 2px; padding: 0; overflow: hidden; white-space: nowrap; font-size: 13px; line-height: 18px; transition: width 400ms ease; }
  .eb-part b { font-weight: 600; overflow: hidden; text-overflow: ellipsis; padding: 0 var(--space-3); }
  .eb-part i { font-style: normal; font-variant-numeric: tabular-nums; padding: 0 var(--space-3); }
  .is-solar { background: var(--en-solar); color: var(--en-on); }
  .is-battery { background: var(--en-battery); color: var(--en-on); }
  .is-grid { background: var(--en-grid); color: var(--en-on-grid); }
  .is-use { background: var(--ink); color: var(--bg-000); }
  .is-rest { background: var(--bg-300); color: var(--ink); }
  .eb-sum { min-width: 72px; text-align: right; font-size: 18px; font-weight: 600; font-variant-numeric: tabular-nums; }
  .eb-small { grid-column: 2 / -1; font-size: 13px; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  @container (max-width: 620px) {
    .eb { grid-template-columns: minmax(0, 1fr) auto; grid-auto-flow: row dense; }
    .eb-bar, .eb-small { grid-column: 1 / -1; }
    .eb-title { grid-column: 1; }
    .eb-sum { grid-column: 2; }
  }
</style>
