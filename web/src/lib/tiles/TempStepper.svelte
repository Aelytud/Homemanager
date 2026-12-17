<script lang="ts">
  /*
   * A thermostat: colder, the target, warmer. Taps add up on the spot and go out together once
   * you stop (so five quick taps are one command, not five), holding a button keeps stepping,
   * the number rolls the way it moves and the tile warms or cools a little to show the direction.
   * Under the number a short scale shows where the room is and where it is heading.
   */
  import { Icon } from '@aelytud/kronos-ui';
  import { fly } from 'svelte/transition';
  import { entityCurrentTemp, entityTargetTemp } from '$lib/entity.js';
  import type { EntityItem } from '$lib/types/homemanager.js';
  import { run } from './actions.js';

  interface Props {
    entity: EntityItem;
    size?: number;
  }
  let { entity, size = 64 }: Props = $props();

  const MIN = 5;
  const MAX = 30;
  const actual = $derived(entityTargetTemp(entity) ?? 20);
  const current = $derived(entityCurrentTemp(entity));
  let pending = $state<number | null>(null);
  const target = $derived(pending ?? actual);
  let dir = $state(0);

  let sendTimer: ReturnType<typeof setTimeout> | undefined;
  let holdTimer: ReturnType<typeof setTimeout> | undefined;
  let clearTimer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    if (pending !== null && Math.abs(actual - pending) < 0.01) pending = null;
  });

  function nudge(d: number): void {
    const next = Math.max(MIN, Math.min(MAX, Math.round((target + d) * 2) / 2));
    if (next === target) {
      navigator.vibrate?.([4, 40, 4]);
      return;
    }
    dir = Math.sign(d);
    pending = next;
    navigator.vibrate?.(4);
    clearTimeout(sendTimer);
    sendTimer = setTimeout(() => {
      void run(entity, 'set_temperature', { temperature: next });
      clearTimeout(clearTimer);
      clearTimer = setTimeout(() => {
        pending = null;
        dir = 0;
      }, 4000);
    }, 600);
  }

  function press(d: number, ev: PointerEvent): void {
    if (ev.button !== 0) return;
    ev.preventDefault();
    (ev.currentTarget as HTMLElement).setPointerCapture(ev.pointerId);
    nudge(d);
    let delay = 420;
    const again = () => {
      nudge(d);
      delay = Math.max(90, delay * 0.75);
      holdTimer = setTimeout(again, delay);
    };
    holdTimer = setTimeout(again, delay);
  }
  function release(): void {
    clearTimeout(holdTimer);
  }
  function key(d: number, ev: KeyboardEvent): void {
    if (ev.key === 'Enter' || ev.key === ' ') {
      ev.preventDefault();
      nudge(d);
    }
  }

  const pos = (t: number) => ((t - MIN) / (MAX - MIN)) * 100;
  const heating = $derived(current !== null && target > current + 0.2);
  const cooling = $derived(current !== null && target < current - 0.2);
</script>

<div class="ts" class:is-up={dir > 0} class:is-down={dir < 0} style:--btn="{size}px">
  <button type="button" class="ts-btn" aria-label="Colder" onpointerdown={(e) => press(-0.5, e)} onpointerup={release} onpointercancel={release} onlostpointercapture={release} onkeydown={(e) => key(-0.5, e)}>
    <Icon name="minus" size={Math.round(size * 0.36)} />
  </button>

  <div class="ts-mid">
    <output class="ts-val" aria-live="polite">
      {#key target}
        <span class="ts-num" in:fly={{ y: dir * -14, duration: 220 }} out:fly={{ y: dir * 14, duration: 160 }}>{target.toFixed(1)}</span>
      {/key}<span class="ts-deg">°</span>
    </output>
    {#if current !== null}
      <div class="ts-scale" aria-hidden="true">
        <span class="ts-span" class:is-heat={heating} class:is-cool={cooling} style:left="{Math.min(pos(current), pos(target))}%" style:width="{Math.abs(pos(target) - pos(current))}%"></span>
        <span class="ts-now" style:left="{pos(current)}%"></span>
        <span class="ts-tgt" style:left="{pos(target)}%"></span>
      </div>
      <span class="ts-say">{heating ? `Heating from ${current.toFixed(1)}°` : cooling ? `Cooling from ${current.toFixed(1)}°` : `Holding ${current.toFixed(1)}°`}</span>
    {/if}
  </div>

  <button type="button" class="ts-btn" aria-label="Warmer" onpointerdown={(e) => press(0.5, e)} onpointerup={release} onpointercancel={release} onlostpointercapture={release} onkeydown={(e) => key(0.5, e)}>
    <Icon name="plus" size={Math.round(size * 0.36)} />
  </button>
</div>

<style>
  .ts { container-type: inline-size; position: relative; display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); width: 100%; isolation: isolate; }
  .ts::before { content: ''; position: absolute; inset: -40% -10%; z-index: -1; background: radial-gradient(closest-side, var(--glow, transparent), transparent); opacity: 0; transition: opacity 400ms ease; pointer-events: none; }
  .ts.is-up { --glow: color-mix(in srgb, var(--warning) 16%, transparent); }
  .ts.is-down { --glow: color-mix(in srgb, var(--sky) 16%, transparent); }
  .ts.is-up::before, .ts.is-down::before { opacity: 1; }

  .ts-btn { display: grid; place-items: center; flex: none; width: var(--btn-fit, var(--btn)); height: var(--btn-fit, var(--btn)); border: 0; border-radius: 50%; background: var(--tile-well, var(--bg-200)); color: var(--ink); cursor: pointer; touch-action: manipulation; user-select: none; transition: transform 180ms cubic-bezier(0.34, 1.5, 0.64, 1), background-color 120ms ease; }
  .ts-btn:hover { background: color-mix(in srgb, var(--ink) 10%, var(--tile-well, var(--bg-200))); }
  .ts-btn:active { transform: scale(0.9); transition-duration: 80ms; }
  .ts-btn:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }

  .ts-mid { display: flex; flex-direction: column; align-items: center; gap: var(--space-2); flex: 1; min-width: 0; }
  .ts-val { font-size: var(--val-fit, calc(var(--btn) * 0.7)); display: inline-grid; grid-template-columns: auto auto; align-items: start; font-weight: 300; font-variant-numeric: tabular-nums; line-height: 1; }
  .ts-num { grid-area: 1 / 1; }
  .ts-deg { grid-area: 1 / 2; }
  .ts.is-up .ts-val { color: color-mix(in srgb, var(--warning) 35%, var(--ink)); }
  .ts.is-down .ts-val { color: color-mix(in srgb, var(--sky) 35%, var(--ink)); }
  .ts-val { transition: color 300ms ease; }

  .ts-scale { position: relative; width: min(140px, 80%); height: 4px; border-radius: 2px; background: var(--tile-well, var(--bg-200)); }
  .ts-span { position: absolute; top: 0; bottom: 0; border-radius: 2px; transition: left 300ms ease, width 300ms ease; }
  .ts-span.is-heat { background: var(--warning); }
  .ts-span.is-cool { background: var(--sky); }
  .ts-now, .ts-tgt { position: absolute; top: 50%; border-radius: 50%; transform: translate(-50%, -50%); transition: left 300ms cubic-bezier(0.34, 1.3, 0.64, 1); }
  .ts-now { width: 6px; height: 6px; background: var(--ink-muted); }
  .ts-tgt { width: 10px; height: 10px; background: var(--ink); box-shadow: 0 0 0 2px var(--tile-bg, var(--bg-100)); }
  .ts-say { font-size: 12px; color: var(--ink-muted); white-space: nowrap; }

  /* Inside a sized card the stepper grows with it. */
  :global(.hc-climate) .ts { --btn-fit: clamp(40px, min(15cqi, 26cqh), 84px); --val-fit: clamp(26px, min(13cqi, 30cqh), 88px); }
  .ts-btn :global(svg) { width: 38%; height: 38%; }
  @container (max-width: 200px) { .ts-scale, .ts-say { display: none; } }
  @media (prefers-reduced-motion: reduce) { .ts-btn, .ts-span, .ts-now, .ts-tgt { transition: none; } }
</style>
