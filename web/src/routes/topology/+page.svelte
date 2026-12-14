<script lang="ts">
  /*
   * How the home is wired, as a tree that fits the page: Homemanager on the left, its bridges
   * (Zigbee, Matter, ESPHome …) in the middle, every device of a bridge beside it. Lines join
   * what talks to what; a device's line fades with weak signal and turns dashed red when it is
   * gone. Click anything for its details in a small card; Escape closes it. No canvas to pan.
   */
  import { Icon, PageHeader, Status, type Tone } from '@aelytud/kronos-ui';
  import { fly, fade } from 'svelte/transition';
  import { cubicOut } from 'svelte/easing';
  import { getAreas, getBridges, getDevices } from '$lib/state/home.svelte.js';
  import type { BridgeItem, DeviceItem, DeviceStatus } from '$lib/types/homemanager.js';

  const bridges = $derived(getBridges());
  const devices = $derived(getDevices());
  const areas = $derived(getAreas());
  const lanes = $derived(bridges.map((b) => ({ bridge: b, devices: devices.filter((d) => d.bridgeId === b.id).map((d, i) => ({ ...d, uid: `${b.id}-${i}-${d.id}` })) })));
  const uid = (d: DeviceItem) => (d as DeviceItem & { uid?: string }).uid ?? d.id;
  const areaName = (id?: string | null) => areas.find((a) => a.id === id)?.name ?? 'No room';
  /** "Living room Ceiling" under "Living room" reads twice: drop the room from the name. */
  function shortName(d: DeviceItem): string {
    const a = areaName(d.areaId);
    const n = d.name.startsWith(`${a} `) ? d.name.slice(a.length + 1) : d.name;
    return n.charAt(0).toUpperCase() + n.slice(1);
  }

  const TONE: Record<DeviceStatus, Tone> = { online: 'success', degraded: 'warning', offline: 'danger', pairing: 'info' };
  const WORD: Record<DeviceStatus, string> = { online: 'Online', degraded: 'Unstable', offline: 'Offline', pairing: 'Pairing' };
  const bad = $derived(devices.filter((d) => d.status === 'offline' || d.status === 'degraded').length);

  type Sel = { kind: 'hub' } | { kind: 'bridge'; b: BridgeItem } | { kind: 'device'; d: DeviceItem };
  let sel = $state<Sel | null>(null);
  const selId = $derived(sel?.kind === 'bridge' ? `b-${sel.b.id}` : sel?.kind === 'device' ? `d-${uid(sel.d)}` : sel?.kind === 'hub' ? 'hub' : null);

  // Lines are drawn from the real positions of the boxes, so they always meet them.
  let stage = $state<HTMLElement>();
  let paths = $state<Array<{ d: string; cls: string; key: string; on: boolean }>>([]);
  let size = $state({ w: 0, h: 0 });

  function measure(): void {
    if (!stage) return;
    const base = stage.getBoundingClientRect();
    const box = (id: string) => stage!.querySelector<HTMLElement>(`[data-node="${id}"]`)?.getBoundingClientRect();
    const hub = box('hub');
    if (!hub) return;
    const out: typeof paths = [];
    const hx = hub.right - base.left;
    const hy = hub.top + hub.height / 2 - base.top;
    for (const lane of lanes) {
      const b = box(`b-${lane.bridge.id}`);
      if (!b) continue;
      const bx = b.left - base.left;
      const by = b.top + b.height / 2 - base.top;
      const mx = (hx + bx) / 2;
      out.push({ key: `h-${lane.bridge.id}`, d: `M${hx} ${hy} C${mx} ${hy} ${mx} ${by} ${bx} ${by}`, cls: `is-${lane.bridge.status}`, on: selId === 'hub' || selId === `b-${lane.bridge.id}` });
      // Bridge → devices: a trunk down the left of the device column, a short branch to each.
      const ex = b.right - base.left;
      const ds = lane.devices.map((d) => ({ d, r: box(`d-${uid(d)}`) })).filter((x) => x.r);
      if (!ds.length) continue;
      const tx = ds[0]!.r!.left - base.left - 14;
      for (const { d, r } of ds) {
        const dx = r!.left - base.left;
        const dy = r!.top + r!.height / 2 - base.top;
        const weak = d.status === 'online' && typeof d.lqi === 'number' && d.lqi < 80;
        out.push({
          key: `d-${uid(d)}`,
          d: `M${ex} ${by} C${tx} ${by} ${tx - 10} ${dy} ${tx} ${dy} L${dx} ${dy}`,
          cls: `is-${d.status}${weak ? ' is-weak' : ''}`,
          on: selId === `d-${uid(d)}` || selId === `b-${lane.bridge.id}`
        });
      }
    }
    paths = out;
    size = { w: base.width, h: base.height };
  }

  $effect(() => {
    void lanes;
    void selId;
    if (!stage) return;
    const ro = new ResizeObserver(() => measure());
    ro.observe(stage);
    requestAnimationFrame(measure);
    return () => ro.disconnect();
  });

  function key(ev: KeyboardEvent): void {
    if (ev.key === 'Escape' && sel) sel = null;
  }
  const lqiWord = (q?: number | null) => (typeof q !== 'number' ? '–' : q >= 150 ? `Strong (${q})` : q >= 80 ? `Good (${q})` : `Weak (${q})`);
  const ago = (iso: string) => {
    const m = Math.round((Date.now() - new Date(iso).getTime()) / 60000);
    return m < 1 ? 'just now' : m < 60 ? `${m} min ago` : `${Math.round(m / 60)} h ago`;
  };
</script>

<svelte:window onkeydown={key} />

<div class="u-main-col tp">
  <PageHeader title="Topology" description="How Homemanager reaches every device: through which bridge, and how well." />
  <div class="tp-body">
  <p class="tp-sum">
    {bridges.length} bridges · {devices.length} devices{#if bad} · <span class="is-bad">{bad} need a look</span>{/if}
  </p>

  <div class="tp-stage" bind:this={stage}>
    <svg class="tp-lines" width={size.w} height={size.h} aria-hidden="true">
      {#each paths as p (p.key)}
        <path d={p.d} class="tp-line {p.cls}" class:is-on={p.on} />
      {/each}
    </svg>

    <div class="tp-hubcol">
      <button type="button" class="tp-node tp-hub" class:is-sel={selId === 'hub'} data-node="hub" onclick={() => (sel = sel?.kind === 'hub' ? null : { kind: 'hub' })}>
        <span class="tp-ic is-hub"><Icon name="home" size={18} /></span>
        <span class="tp-text"><strong>Homemanager</strong><span>Hub · {bridges.length} bridges</span></span>
      </button>
    </div>

    <div class="tp-lanes">
      {#each lanes as lane, li (lane.bridge.id)}
        <section class="tp-lane" style:--i={li}>
          <button type="button" class="tp-node tp-bridge is-{lane.bridge.status}" class:is-sel={selId === `b-${lane.bridge.id}`} data-node="b-{lane.bridge.id}" onclick={() => (sel = { kind: 'bridge', b: lane.bridge })}>
            <span class="tp-ic"><Icon name="router" size={16} /></span>
            <span class="tp-text"><strong>{lane.bridge.name}</strong><span>{lane.bridge.protocol} · {lane.devices.length} devices</span></span>
            {#if lane.bridge.status !== 'online'}<span class="tp-flag is-{lane.bridge.status}">{WORD[lane.bridge.status]}</span>{/if}
          </button>
          <ul class="tp-devs">
            {#each lane.devices as d, di (uid(d))}
              <li style:--j={di}>
                <button type="button" class="tp-node tp-dev is-{d.status}" class:is-sel={selId === `d-${uid(d)}`} data-node="d-{uid(d)}" onclick={() => (sel = { kind: 'device', d })}>
                  <span class="tp-text"><strong>{shortName(d)}</strong><span>{areaName(d.areaId)}</span></span>
                  {#if d.status !== 'online'}<span class="tp-flag is-{d.status}">{WORD[d.status]}</span>{/if}
                </button>
              </li>
            {/each}
          </ul>
        </section>
      {/each}
    </div>

    {#if sel}
      <aside class="tp-card" aria-label="Details" in:fly={{ y: 8, duration: 180, easing: cubicOut }} out:fade={{ duration: 100 }}>
        <button type="button" class="tp-x" aria-label="Close details" onclick={() => (sel = null)}><Icon name="x" size={14} /></button>
        {#if sel.kind === 'hub'}
          <h2>Homemanager</h2>
          <p class="tp-sub">The hub. It talks to every bridge.</p>
          <dl>
            <dt>Bridges</dt><dd>{bridges.length}</dd>
            <dt>Devices</dt><dd>{devices.length}</dd>
          </dl>
        {:else if sel.kind === 'bridge'}
          {@const b = sel.b}
          <h2>{b.name}</h2>
          <p class="tp-sub">{b.detail}</p>
          <dl>
            <dt>State</dt><dd><Status tone={TONE[b.status]}>{WORD[b.status]}</Status></dd>
            <dt>Protocol</dt><dd>{b.protocol}</dd>
            <dt>Address</dt><dd class="is-mono">{b.endpoint}</dd>
            <dt>Version</dt><dd class="is-mono">{b.version}</dd>
            <dt>Devices</dt><dd>{b.deviceCount}</dd>
          </dl>
          <a class="tp-link" href="/settings">Bridge settings <Icon name="arrow-right" size={14} /></a>
        {:else}
          {@const d = sel.d}
          <h2>{shortName(d)}</h2>
          <p class="tp-sub">{d.manufacturer} {d.model} · {areaName(d.areaId)}</p>
          <dl>
            <dt>State</dt><dd><Status tone={TONE[d.status]}>{WORD[d.status]}</Status></dd>
            <dt>Signal</dt><dd>{lqiWord(d.lqi)}</dd>
            {#if typeof d.batteryPct === 'number'}<dt>Battery</dt><dd>{d.batteryPct} %</dd>{/if}
            <dt>Last seen</dt><dd>{ago(d.lastSeen)}</dd>
            <dt>Address</dt><dd class="is-mono">{d.ieeeOrNodeId}</dd>
          </dl>
          <a class="tp-link" href="/devices">All devices <Icon name="arrow-right" size={14} /></a>
        {/if}
      </aside>
    {/if}
  </div>
  </div>
</div>

<style>
  .tp { gap: 0; }
  /* The map sits in the middle of the page instead of hugging the left edge. */
  .tp-body { width: 100%; max-width: 1180px; margin: 0 auto; padding: 0 var(--space-6) var(--space-8); }
  .tp-sum { margin: 0 0 32px; font-size: 14px; color: var(--ink-muted); text-align: center; }
  .tp-sum .is-bad { color: var(--warning); }

  .tp-stage { position: relative; display: grid; grid-template-columns: 200px minmax(0, 1fr); column-gap: 72px; align-items: center; padding-bottom: 32px; }
  .tp-lines { position: absolute; inset: 0; pointer-events: none; overflow: visible; }
  .tp-line { fill: none; stroke: var(--line-strong); stroke-width: 1.5; transition: stroke 160ms ease, stroke-width 160ms ease, opacity 160ms ease; }
  .tp-line.is-weak { opacity: 0.45; }
  .tp-line.is-degraded { stroke: color-mix(in srgb, var(--warning) 70%, transparent); }
  .tp-line.is-offline { stroke: color-mix(in srgb, var(--danger) 70%, transparent); stroke-dasharray: 3 4; }
  .tp-line.is-on { stroke: var(--ink); stroke-width: 2; opacity: 1; }
  .tp-line.is-on.is-offline { stroke: var(--danger); }

  .tp-hubcol { align-self: stretch; display: grid; align-items: center; }
  .tp-lanes { display: flex; flex-direction: column; gap: 28px; }
  .tp-lane { display: grid; grid-template-columns: 220px minmax(0, 1fr); column-gap: 64px; align-items: center; animation: tp-in 260ms cubic-bezier(0.2, 0.8, 0.2, 1) both; animation-delay: calc(var(--i) * 50ms); }
  .tp-devs { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: 8px 12px; max-width: 640px; }
  .tp-devs li { animation: tp-in 240ms cubic-bezier(0.2, 0.8, 0.2, 1) both; animation-delay: calc(var(--i) * 50ms + min(var(--j), 12) * 18ms); }
  @keyframes tp-in { from { opacity: 0; translate: 0 4px; } to { opacity: 1; translate: none; } }

  .tp-node { position: relative; z-index: 1; display: flex; align-items: center; gap: 10px; width: 100%; min-width: 0; padding: 8px 12px; border: 0; border-radius: 10px; background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line-strong); color: var(--ink); font: inherit; text-align: left; cursor: pointer; transition: box-shadow 140ms ease, background-color 140ms ease, scale 120ms ease; }
  .tp-node:hover { background: var(--bg-200); }
  .tp-node:active { scale: 0.98; }
  .tp-node.is-sel { box-shadow: inset 0 0 0 1.5px var(--ink); }
  .tp-node:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
  .tp-hub { padding: 12px 14px; }
  .tp-dev { height: 46px; padding: 0 12px; }
  .tp-dev.is-offline .tp-text strong { color: var(--ink-muted); }
  .tp-ic { display: grid; place-items: center; flex: none; width: 32px; height: 32px; border-radius: 8px; background: var(--bg-200); color: var(--ink-muted); }
  .tp-ic.is-hub { width: 36px; height: 36px; background: color-mix(in srgb, var(--accent) 18%, var(--bg-200)); color: var(--accent); }
  .tp-text { display: flex; flex-direction: column; flex: 1; min-width: 0; }
  .tp-text strong { font-size: 14px; font-weight: 500; line-height: 18px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .tp-text span { font-size: 12px; line-height: 16px; color: var(--ink-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .tp-flag { flex: none; font-size: 12px; line-height: 16px; white-space: nowrap; }
  .tp-flag.is-degraded { color: var(--warning); }
  .tp-flag.is-offline { color: var(--danger); }
  .tp-flag.is-pairing { color: var(--info); }

  .tp-card { position: absolute; top: 0; right: 0; z-index: 5; width: 300px; padding: 16px; border-radius: 12px; background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line-strong), 0 12px 32px rgb(0 0 0 / 0.35); }
  .tp-card h2 { margin: 0 28px 2px 0; font-size: 16px; font-weight: 600; }
  .tp-sub { margin: 0 0 12px; font-size: 13px; color: var(--ink-muted); }
  .tp-card dl { display: grid; grid-template-columns: auto 1fr; gap: 8px 16px; margin: 0 0 12px; font-size: 13px; }
  .tp-card dt { color: var(--ink-muted); }
  .tp-card dd { margin: 0; text-align: right; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tp-card .is-mono { font-family: var(--font-mono); font-size: 12px; }
  .tp-x { position: absolute; top: 10px; right: 10px; display: grid; place-items: center; width: 28px; height: 28px; border: 0; border-radius: 6px; background: none; color: var(--ink-muted); cursor: pointer; }
  .tp-x:hover { background: var(--bg-200); color: var(--ink); }
  .tp-link { display: inline-flex; align-items: center; gap: 6px; font-size: 13px; color: var(--ink); text-decoration: none; }
  .tp-link:hover :global(svg) { translate: 2px 0; }
  .tp-link :global(svg) { transition: translate 140ms ease; }

  @media (max-width: 1100px) {
    .tp-stage { grid-template-columns: 1fr; row-gap: 24px; }
    .tp-lines { display: none; }
    .tp-lane { grid-template-columns: 1fr; row-gap: 8px; }
  }
  @media (prefers-reduced-motion: reduce) { .tp-lane, .tp-devs li { animation: none; } }
</style>
