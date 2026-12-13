<script lang="ts">
  import type { EnergyFlow } from '$lib/types/homemanager.js';

  /**
   * Live power flow between solar, grid, battery and the house, like the Home Assistant
   * energy card. Everything is one SVG, so lines and nodes stay aligned at any size.
   * The split follows the energy balance: solar feeds the house first, then the battery,
   * the rest is exported; what the house still needs comes from the battery, then the grid.
   */
  interface Props {
    flow: EnergyFlow;
    compact?: boolean;
  }
  let { flow, compact = false }: Props = $props();

  const W = 5; // watts below this count as idle
  const f = $derived.by(() => {
    const solarToHome = Math.min(flow.solarW, flow.homeW);
    const surplus = Math.max(0, flow.solarW - solarToHome);
    const solarToBattery = flow.hasBattery ? Math.min(surplus, flow.batteryChargeW) : 0;
    const solarToGrid = Math.max(0, surplus - solarToBattery);
    const need = Math.max(0, flow.homeW - solarToHome);
    const batteryToHome = flow.hasBattery ? Math.min(need, flow.batteryDischargeW) : 0;
    const gridToHome = Math.max(0, need - batteryToHome);
    const gridToBattery = flow.hasBattery ? Math.max(0, flow.batteryChargeW - solarToBattery) : 0;
    return { solarToHome, solarToBattery, solarToGrid, batteryToHome, gridToHome, gridToBattery };
  });

  function kw(w: number): string {
    return Math.abs(w) >= 1000 ? `${(w / 1000).toFixed(w >= 10_000 ? 1 : 2)} kW` : `${Math.round(w)} W`;
  }
  /** Seconds per dash cycle: faster with more power. */
  function speed(w: number): string {
    return `${Math.max(0.6, 3.2 - Math.log10(Math.max(w, 10)) * 0.75).toFixed(2)}s`;
  }

  // Node centres in a 300 × 240 box: solar top, grid left, home right, battery bottom.
  const P = { solar: [150, 40], grid: [40, 120], home: [260, 120], battery: [150, 200] } as const;
  const R = 30;
  type Key = keyof typeof P;
  function path(a: Key, b: Key): string {
    const [x1, y1] = P[a];
    const [x2, y2] = P[b];
    const dx = x2 - x1;
    const dy = y2 - y1;
    const len = Math.hypot(dx, dy);
    const sx = x1 + (dx / len) * R;
    const sy = y1 + (dy / len) * R;
    const ex = x2 - (dx / len) * R;
    const ey = y2 - (dy / len) * R;
    // Curve through the centre for the diagonal links, straight for grid → home.
    if (Math.abs(dy) < 1) return `M ${sx} ${sy} L ${ex} ${ey}`;
    return `M ${sx} ${sy} Q 150 120 ${ex} ${ey}`;
  }

  const links = $derived([
    { id: 'sh', from: 'solar' as Key, to: 'home' as Key, w: f.solarToHome, cls: 'solar' },
    { id: 'sb', from: 'solar' as Key, to: 'battery' as Key, w: f.solarToBattery, cls: 'solar', hide: !flow.hasBattery },
    { id: 'sg', from: 'solar' as Key, to: 'grid' as Key, w: f.solarToGrid, cls: 'export' },
    { id: 'gh', from: 'grid' as Key, to: 'home' as Key, w: f.gridToHome, cls: 'grid' },
    { id: 'bh', from: 'battery' as Key, to: 'home' as Key, w: f.batteryToHome, cls: 'battery', hide: !flow.hasBattery },
    { id: 'gb', from: 'grid' as Key, to: 'battery' as Key, w: f.gridToBattery, cls: 'grid', hide: !flow.hasBattery }
  ].filter((l) => !l.hide));

  const gridNet = $derived(flow.gridImportW - flow.gridExportW);
  const summary = $derived(
    `Solar ${kw(flow.solarW)}, house ${kw(flow.homeW)}, grid ${gridNet >= 0 ? 'import' : 'export'} ${kw(Math.abs(gridNet))}` +
      (flow.hasBattery ? `, battery ${flow.batterySocPct ?? '–'} %` : '')
  );
</script>

<figure class="ef" class:is-compact={compact}>
  <svg viewBox="0 0 300 240" role="img" aria-label={summary}>
    {#each links as l (l.id)}
      {@const on = l.w > W}
      <path d={path(l.from, l.to)} class="ef-track" />
      {#if on}
        <path d={path(l.from, l.to)} class={`ef-flow is-${l.cls}`} style:animation-duration={speed(l.w)} />
      {/if}
    {/each}

    {#snippet node(key: Key, label: string, value: string, sub: string, cls: string, active: boolean)}
      {@const [x, y] = P[key]}
      <g class={`ef-node is-${cls}`} class:is-idle={!active}>
        <circle cx={x} cy={y} r={R} />
        <text x={x} y={y - 4} class="ef-value">{value}</text>
        <text x={x} y={y + 10} class="ef-label">{label}</text>
        {#if sub && !compact}<text x={x} y={key === 'battery' ? y + R + 12 : y - R - 5} class="ef-sub">{sub}</text>{/if}
      </g>
    {/snippet}

    {@render node('solar', 'Solar', kw(flow.solarW), '', 'solar', flow.solarW > W)}
    {@render node('grid', gridNet >= 0 ? 'Import' : 'Export', kw(Math.abs(gridNet)), '', gridNet >= 0 ? 'grid' : 'export', Math.abs(gridNet) > W)}
    {@render node('home', 'House', kw(flow.homeW), '', 'home', true)}
    {#if flow.hasBattery}
      {@render node(
        'battery',
        flow.batteryChargeW > W ? 'Charging' : flow.batteryDischargeW > W ? 'Discharging' : 'Battery',
        `${flow.batterySocPct ?? '–'} %`,
        flow.batteryChargeW > W ? `+${kw(flow.batteryChargeW)}` : flow.batteryDischargeW > W ? `−${kw(flow.batteryDischargeW)}` : '',
        'battery',
        flow.batteryChargeW > W || flow.batteryDischargeW > W
      )}
    {/if}
  </svg>
</figure>

<style>
  .ef { position: relative; flex: 1; margin: 0; min-height: 180px; }
  svg { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; }
  .ef-track { fill: none; stroke: var(--line-strong); stroke-width: 1.5; }
  .ef-flow { fill: none; stroke-width: 2.5; stroke-linecap: round; stroke-dasharray: 2 10; animation: ef-dash linear infinite; }
  @keyframes ef-dash { to { stroke-dashoffset: -24; } }
  @media (prefers-reduced-motion: reduce) { .ef-flow { animation: none; stroke-dasharray: none; } }
  .is-solar { --c: var(--series-3, var(--warning)); }
  .is-grid { --c: var(--series-2, var(--info)); }
  .is-export { --c: var(--series-4, var(--accent)); }
  .is-battery { --c: var(--series-1, var(--success)); }
  .is-home { --c: var(--ink); }
  .ef-flow { stroke: var(--c); }
  .ef-node circle { fill: var(--bg-100); stroke: var(--c); stroke-width: 2; }
  .ef-node.is-idle circle { stroke: var(--line-strong); }
  .ef-value { fill: var(--ink); font-size: 12px; font-weight: 600; text-anchor: middle; font-variant-numeric: tabular-nums; }
  .ef-label { fill: var(--ink-muted); font-size: 9.5px; text-anchor: middle; }
  .ef-sub { fill: var(--ink-muted); font-size: 10px; text-anchor: middle; font-variant-numeric: tabular-nums; }
</style>
