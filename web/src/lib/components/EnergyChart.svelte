<script lang="ts">
  /**
   * Energy per hour or day: what was used stands on the zero line, stacked by where it came from.
   * What went into the battery or was sold hangs below it. The readout stays in one place.
   */
  import type { EnergyBucket } from '$lib/types/homemanager.js';

  interface Props {
    buckets: EnergyBucket[];
  }
  let { buckets }: Props = $props();

  let at = $state<number | null>(null);

  const rows = $derived(
    buckets.map((b) => ({
      b,
      solar: Math.max(0, b.solarKwh - b.gridExportKwh - b.batteryChargeKwh),
      battery: b.batteryDischargeKwh,
      grid: b.gridImportKwh,
      charge: b.batteryChargeKwh,
      sold: b.gridExportKwh
    }))
  );
  const up = $derived(Math.max(0, ...rows.map((r) => r.solar + r.battery + r.grid)));
  const down = $derived(Math.max(0, ...rows.map((r) => r.charge + r.sold)));
  /** Round step (1, 2 or 5 times a power of ten) that gives about four lines. */
  const step = $derived.by(() => {
    const raw = Math.max(up + down, 0.01) / 4;
    const p = 10 ** Math.floor(Math.log10(raw));
    return ([1, 2, 5, 10].find((m) => m * p >= raw) ?? 10) * p;
  });
  const top = $derived(Math.max(step, Math.ceil(up / step - 1e-9) * step));
  const bottom = $derived(Math.ceil(down / step - 1e-9) * step);
  const span = $derived(top + bottom);
  const ticks = $derived(Array.from({ length: Math.round(span / step) + 1 }, (_, i) => top - i * step));
  const digits = $derived(step >= 1 ? 0 : step >= 0.1 ? 1 : 2);
  const every = $derived(Math.max(1, Math.ceil(buckets.length / 12)));
  const h = (v: number) => `${(v / span) * 100}%`;
  const kwh = (n: number) => `${n.toFixed(2)} kWh`;

  const shown = $derived(at === null ? null : rows[at]);
  const readout = $derived(
    shown
      ? [
          `Used ${kwh(shown.b.homeKwh)}`,
          shown.b.solarKwh > 0 && `solar ${kwh(shown.b.solarKwh)}`,
          shown.battery > 0 && `battery ${kwh(shown.battery)}`,
          shown.grid > 0 && `grid ${kwh(shown.grid)}`,
          shown.charge > 0 && `charged ${kwh(shown.charge)}`,
          shown.sold > 0 && `sold ${kwh(shown.sold)}`
        ]
          .filter(Boolean)
          .join(', ')
      : ''
  );
  const names = $derived(
    [
      rows.some((r) => r.solar > 0) && { k: 'solar', n: 'Solar' },
      rows.some((r) => r.battery > 0 || r.charge > 0) && { k: 'battery', n: down > 0 ? 'Battery, charging below the line' : 'Battery' },
      rows.some((r) => r.grid > 0 || r.sold > 0) && { k: 'grid', n: rows.some((r) => r.sold > 0) ? 'Grid, sold below the line' : 'Grid' }
    ].filter((x): x is { k: string; n: string } => Boolean(x))
  );
</script>

<div class="ec">
  <p class="ec-read" aria-live="off">
    {#if shown}<b>{shown.b.tip}</b> {readout}{:else}{#each names as n (n.k)}<span class="ec-key"><i class="is-{n.k}"></i>{n.n}</span>{/each}{/if}
  </p>
  <div class="ec-plot" role="img" aria-label={`Energy in kWh, ${buckets.length} columns, at most ${kwh(up)}`}>
    {#each ticks as t (t)}
      <span class="ec-line" class:is-zero={Math.abs(t) < step / 100} style:top={h(top - t)}><em>{Math.abs(t).toFixed(digits)}</em></span>
    {/each}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="ec-cols" onpointerleave={() => (at = null)}>
      {#each rows as r, i (i)}
        <div class="ec-col" class:is-at={at === i} onpointerenter={() => (at = i)}>
          <div class="ec-up" style:height={h(top)}>
            <span class="is-grid" style:height="{(r.grid / top) * 100}%"></span>
            <span class="is-battery" style:height="{(r.battery / top) * 100}%"></span>
            <span class="is-solar" style:height="{(r.solar / top) * 100}%"></span>
          </div>
          {#if bottom > 0}
            <div class="ec-down" style:height={h(bottom)}>
              <span class="is-battery" style:height="{(r.charge / bottom) * 100}%"></span>
              <span class="is-grid" style:height="{(r.sold / bottom) * 100}%"></span>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  </div>
  <div class="ec-x" aria-hidden="true">
    {#each buckets as b, i (i)}<span>{i % every === 0 ? b.label : ''}</span>{/each}
  </div>
</div>

<style>
  .ec { --axis: 40px; }
  .ec-read { display: flex; flex-wrap: wrap; gap: 0 var(--space-4); margin: 0 0 var(--space-3); min-height: 20px; font-size: 13px; line-height: 20px; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  .ec-read b { color: var(--ink); font-weight: 600; }
  .ec-key { display: inline-flex; align-items: center; gap: var(--space-2); }
  .ec-key i { width: 10px; height: 10px; }
  .ec-plot { position: relative; height: var(--ec-height, 260px); margin-left: var(--axis); }
  .ec-line { position: absolute; left: 0; right: 0; border-top: 1px solid var(--line); }
  .ec-line.is-zero { border-top-color: var(--ink-muted); }
  .ec-line em { position: absolute; right: 100%; top: -9px; margin-right: var(--space-2); font-style: normal; font-size: 12px; line-height: 18px; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  .ec-cols { position: absolute; inset: 0; display: flex; }
  .ec-col { flex: 1; min-width: 0; padding: 0 6%; }
  .ec-col.is-at { background: var(--hover); }
  .ec-up { display: flex; flex-direction: column-reverse; }
  .ec-down { display: flex; flex-direction: column; }
  .ec-up span, .ec-down span { display: block; }
  .ec-down span { opacity: 0.6; }
  .is-solar { background: var(--energy-solar); }
  .is-battery { background: var(--energy-battery); }
  .is-grid { background: var(--energy-grid); }
  .ec-x { display: flex; margin: var(--space-2) 0 0 var(--axis); font-size: 12px; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  .ec-x span { flex: 1; min-width: 0; white-space: nowrap; overflow: visible; }
</style>
