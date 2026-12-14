<script lang="ts">
  /*
   * Power right now, the way you would explain it at the house: the home in the middle, the sun
   * above, the grid on the left, the battery on the right. Each is joined to the home by one line;
   * dots run along it the way the power goes (into the home = it supplies, out = it takes the
   * surplus), faster and thicker the more power. Idle lines stay faint. One sentence underneath
   * says the same in words. Lines and nodes share one fixed-ratio box, so they always meet.
   * Under ~300 px wide or ~200 px high it becomes a short list.
   */
  import { Icon } from '@aelytud/kronos-ui';
  import type { EnergyFlow } from '$lib/types/homemanager.js';

  interface Props {
    flow: EnergyFlow;
    /** Kept for callers; the layout follows the space it gets. */
    compact?: boolean;
  }
  let { flow }: Props = $props();

  const IDLE = 20;
  const kw = (w: number) => (Math.abs(w) >= 1000 ? `${(Math.abs(w) / 1000).toFixed(Math.abs(w) >= 10_000 ? 1 : 2)} kW` : `${Math.round(Math.abs(w))} W`);

  type Key = 'solar' | 'grid' | 'battery';
  // Box is 400 × 240. Home in the middle, the others around it.
  const W = 400;
  const H = 240;
  const P: Record<Key | 'home', [number, number]> = { home: [200, 150], solar: [200, 40], grid: [56, 150], battery: [344, 150] };
  const R = 28;
  const RH = 34;

  /** Net flow per spoke, positive = into the home. */
  const spokes = $derived.by(() => {
    const list: Array<{ key: Key; w: number }> = [
      { key: 'solar', w: flow.solarW },
      { key: 'grid', w: flow.gridImportW - flow.gridExportW }
    ];
    if (flow.hasBattery) list.push({ key: 'battery', w: flow.batteryDischargeW - flow.batteryChargeW });
    return list;
  });
  const maxW = $derived(Math.max(500, flow.homeW, ...spokes.map((s) => Math.abs(s.w))));

  function line(key: Key): { x1: number; y1: number; x2: number; y2: number } {
    const [ax, ay] = P[key];
    const [bx, by] = P.home;
    const len = Math.hypot(bx - ax, by - ay);
    const ux = (bx - ax) / len;
    const uy = (by - ay) / len;
    return { x1: ax + ux * (R + 8), y1: ay + uy * (R + 8), x2: bx - ux * (RH + 8), y2: by - uy * (RH + 8) };
  }

  const STATE: Record<Key, (w: number) => string> = {
    solar: (w) => (w > IDLE ? 'Making' : 'Not making power'),
    grid: (w) => (w > IDLE ? 'Buying' : w < -IDLE ? 'Selling' : 'Not used'),
    battery: (w) => (w > IDLE ? 'Supplying' : w < -IDLE ? 'Charging' : 'Resting')
  };
  const NAME: Record<Key, string> = { solar: 'Sun', grid: 'Grid', battery: 'Battery' };
  const ICON: Record<Key, 'sun' | 'zap' | 'battery'> = { solar: 'sun', grid: 'zap', battery: 'battery' };

  const soc = $derived(flow.hasBattery && flow.batterySocPct !== null ? flow.batterySocPct : null);
  const sentence = $derived.by(() => {
    const get = (k: Key) => spokes.find((x) => x.key === k)?.w ?? 0;
    const from: string[] = [];
    if (get('solar') > IDLE) from.push('the sun');
    if (get('battery') > IDLE) from.push('the battery');
    if (get('grid') > IDLE) from.push('the grid');
    const rest: string[] = [];
    if (get('battery') < -IDLE) rest.push(`${kw(get('battery'))} charges the battery`);
    if (get('grid') < -IDLE) rest.push(`${kw(get('grid'))} goes to the grid`);
    const a = `The home uses ${kw(flow.homeW)}${from.length ? `, from ${from.join(' and ')}` : ''}.`;
    return rest.length ? `${a} The rest: ${rest.join(', ')}.` : a;
  });
  const node = (k: Key) => Math.abs(spokes.find((s) => s.key === k)?.w ?? 0) > IDLE;
</script>

<figure class="ef" aria-label={sentence}>
  <div class="ef-stage" aria-hidden="true">
    <div class="ef-box">
      <svg viewBox="0 0 {W} {H}">
        {#each spokes as s (s.key)}
          {@const l = line(s.key)}
          {@const active = Math.abs(s.w) > IDLE}
          {@const into = s.w > 0}
          {@const width = active ? 2 + (Math.abs(s.w) / maxW) * 3 : 1.5}
          <line class="ef-track" x1={l.x1} y1={l.y1} x2={l.x2} y2={l.y2} stroke-width={width} />
          {#if active}
            <line
              class="ef-flow is-{s.key}"
              x1={into ? l.x1 : l.x2}
              y1={into ? l.y1 : l.y2}
              x2={into ? l.x2 : l.x1}
              y2={into ? l.y2 : l.y1}
              stroke-width={width + 2}
              style:animation-duration="{Math.max(0.5, 2 - (Math.abs(s.w) / maxW) * 1.4)}s"
            />
          {/if}
        {/each}
      </svg>

      {#each spokes as s (s.key)}
        <div class="ef-node is-{s.key}" class:is-idle={!node(s.key)} style:left="{(P[s.key][0] / W) * 100}%" style:top="{(P[s.key][1] / H) * 100}%">
          <span class="ef-disc">
            {#if s.key === 'battery' && soc !== null}<span class="ef-soc" style:transform="scaleY({soc / 100})"></span>{/if}
            <Icon name={ICON[s.key]} size={22} />
          </span>
          <span class="ef-text">
            <strong>{node(s.key) ? kw(s.w) : '–'}</strong>
            <span>{NAME[s.key]} · {STATE[s.key](s.w)}{s.key === 'battery' && soc !== null ? ` · ${soc} %` : ''}</span>
          </span>
        </div>
      {/each}
      <div class="ef-node is-home" style:left="50%" style:top="{(P.home[1] / H) * 100}%">
        <span class="ef-disc"><Icon name="home" size={26} /></span>
        <span class="ef-text"><strong>{kw(flow.homeW)}</strong><span>Home uses</span></span>
      </div>
    </div>
  </div>
  <p class="ef-say">{sentence}</p>

  <ul class="ef-list">
    <li class="is-home"><Icon name="home" size={16} /><span>Home uses</span><strong>{kw(flow.homeW)}</strong></li>
    {#each spokes as s (s.key)}
      <li class="is-{s.key}"><Icon name={ICON[s.key]} size={16} /><span>{NAME[s.key]} · {STATE[s.key](s.w)}</span><strong>{node(s.key) ? kw(s.w) : '–'}</strong></li>
    {/each}
  </ul>
</figure>

<style>
  .ef { container-type: size; display: flex; flex-direction: column; gap: 8px; flex: 1; width: 100%; height: 100%; min-height: 0; margin: 0; overflow: hidden; }
  .is-solar { --c: var(--amber); }
  .is-battery { --c: var(--emerald); }
  .is-grid { --c: var(--sky); }
  .is-home { --c: var(--ink); }

  .ef-stage { flex: 1; min-height: 0; display: grid; place-items: end center; container-type: size; }
  /* Largest 400:240 box that fits the stage (room left for the labels under the nodes). */
  .ef-box { position: relative; container-type: inline-size; width: min(100cqw, 100cqh * 400 / 240, 720px); aspect-ratio: 400 / 240; }
  .ef-box svg { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; }

  .ef-track { stroke: var(--line-strong); stroke-linecap: round; }
  .ef-flow { stroke: var(--c); stroke-linecap: round; stroke-dasharray: 0 12; animation: ef-run linear infinite; }
  @keyframes ef-run { to { stroke-dashoffset: -12; } }

  .ef-node { --disc: clamp(44px, 14cqw, 76px); position: absolute; display: flex; flex-direction: column; align-items: center; gap: 6px; transform: translate(-50%, calc(var(--disc) / -2)); }
  .ef-node.is-home { --disc: clamp(52px, 17cqw, 92px); }
  .ef-disc { position: relative; display: grid; place-items: center; width: var(--disc); height: var(--disc); border-radius: 50%; overflow: hidden; background: color-mix(in srgb, var(--c) 14%, var(--bg-100)); color: var(--c); box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--c) 55%, transparent); transition: background-color 300ms ease, color 300ms ease, box-shadow 300ms ease; }
  .ef-disc :global(svg) { position: relative; width: 42%; height: 42%; }
  .is-home .ef-disc { background: var(--bg-200); box-shadow: inset 0 0 0 1.5px var(--line-strong); }
  .ef-node.is-idle .ef-disc { background: var(--bg-100); color: var(--ink-muted); box-shadow: inset 0 0 0 1.5px var(--line-strong); }
  .ef-soc { position: absolute; inset: 0; background: color-mix(in srgb, var(--c) 24%, transparent); transform-origin: bottom; transition: transform 600ms ease; }
  .ef-text { display: flex; flex-direction: column; align-items: center; white-space: nowrap; text-align: center; }
  .ef-text strong { font-size: clamp(14px, 4.4cqw, 20px); line-height: 1.25; font-weight: 600; font-variant-numeric: tabular-nums; color: var(--ink); }
  .ef-text span { font-size: clamp(11px, 3.2cqw, 13px); line-height: 1.3; color: var(--ink-muted); }
  /* The sun's text sits beside it so it never runs into the home below. */
  .ef-node.is-solar { flex-direction: row; gap: 12px; transform: translate(calc(var(--disc) / -2), -50%); }
  .ef-node.is-solar .ef-text { align-items: flex-start; text-align: left; }

  .ef-say { margin: 0; font-size: 13px; line-height: 18px; color: var(--ink-muted); text-align: center; text-wrap: balance; }

  .ef-list { display: none; list-style: none; margin: 0; padding: 0; }
  .ef-list li { display: flex; align-items: center; gap: 10px; min-height: 32px; font-size: 13px; }
  .ef-list li + li { border-top: 1px solid var(--line); }
  .ef-list li :global(svg) { color: var(--c); flex: none; }
  .ef-list span { flex: 1; color: var(--ink-muted); }
  .ef-list strong { font-variant-numeric: tabular-nums; }

  @container (max-width: 340px) or (max-height: 230px) {
    .ef-list { align-self: stretch; }
    .ef-stage, .ef-say { display: none; }
    .ef-list { display: block; }
  }
  @container (max-height: 130px) {
    .ef-list li { min-height: 22px; font-size: 12px; }
    .ef-list li.is-home { display: none; }
  }
  /* Wide and low: the four values side by side. */
  @container (min-width: 520px) and (max-height: 230px) {
    .ef-list { display: grid; grid-template-columns: repeat(auto-fit, minmax(0, 1fr)); grid-auto-flow: column; gap: 12px; height: 100%; align-content: center; }
    .ef-list li, .ef-list li.is-home { display: grid; grid-template-areas: 'i v' 'i l'; grid-template-columns: auto 1fr; column-gap: 10px; align-items: center; border: 0; min-height: 0; }
    .ef-list li + li { border: 0; }
    .ef-list li :global(svg) { grid-area: i; width: 22px; height: 22px; }
    .ef-list strong { grid-area: v; font-size: 18px; }
    .ef-list span { grid-area: l; font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  }
  @media (prefers-reduced-motion: reduce) { .ef-flow { animation: none; stroke-dasharray: none; opacity: 0.8; } }
</style>
