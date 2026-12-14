<script lang="ts">
  /*
   * Brightness as a wide bar. Drag anywhere to move the level by as much as you move (it does not
   * jump to the finger); a tap without moving sets the level where you tapped. The new level holds
   * until the light reports it, so the bar never snaps back while the command is on its way.
   * Arrow keys step 10 %, Home/End go to off/full.
   */
  import { entityBrightness, isOn } from '$lib/entity.js';
  import type { EntityItem } from '$lib/types/homemanager.js';
  import { run } from './actions.js';

  interface Props {
    entity: EntityItem;
    /** Fixed height; without one the bar fills its parent and turns vertical when taller than wide. */
    height?: number;
  }
  let { entity, height }: Props = $props();

  let box = $state<HTMLElement>();
  let vertical = $state(false);
  $effect(() => {
    if (!box || height !== undefined) return;
    const ro = new ResizeObserver(([e]) => {
      const r = e!.contentRect;
      vertical = r.height > 110 && r.height > r.width * 0.5;
    });
    ro.observe(box.parentElement ?? box);
    return () => ro.disconnect();
  });

  const actual = $derived(isOn(entity) ? entityBrightness(entity) : 0);
  /** Level the user chose that the light has not confirmed yet. */
  let pending = $state<number | null>(null);
  let pendingTimer: ReturnType<typeof setTimeout> | undefined;
  let drag = $state<{ id: number; x: number; y: number; from: number; moved: boolean; width: number; height: number; left: number; bottom: number } | null>(null);
  let live = $state<number | null>(null);
  const level = $derived(live ?? pending ?? actual);

  $effect(() => {
    // The light caught up: let go of our own value.
    if (pending !== null && Math.abs(actual - pending) <= 1) pending = null;
  });

  const clamp = (v: number) => Math.max(0, Math.min(100, Math.round(v)));

  function commit(v: number): void {
    pending = v;
    clearTimeout(pendingTimer);
    // If the light never confirms (unreachable), show its real state again after a while.
    pendingTimer = setTimeout(() => (pending = null), 4000);
    void run(entity, 'set_brightness', { brightness: v });
  }

  function down(ev: PointerEvent): void {
    if (ev.button !== 0) return;
    ev.stopPropagation();
    const el = ev.currentTarget as HTMLElement;
    el.setPointerCapture(ev.pointerId);
    const r = el.getBoundingClientRect();
    drag = { id: ev.pointerId, x: ev.clientX, y: ev.clientY, from: level, moved: false, width: r.width, height: r.height, left: r.left, bottom: r.bottom };
  }
  function move(ev: PointerEvent): void {
    if (!drag || ev.pointerId !== drag.id) return;
    const d = vertical ? drag.y - ev.clientY : ev.clientX - drag.x;
    if (!drag.moved && Math.abs(d) < 4) return;
    drag.moved = true;
    const next = clamp(drag.from + (d / (vertical ? drag.height : drag.width)) * 100);
    if ((next === 0 || next === 100) && live !== next) navigator.vibrate?.(6);
    live = next;
  }
  function up(ev: PointerEvent): void {
    if (!drag || ev.pointerId !== drag.id) return;
    const v = drag.moved ? (live ?? level) : clamp(vertical ? ((drag.bottom - ev.clientY) / drag.height) * 100 : ((ev.clientX - drag.left) / drag.width) * 100);
    drag = null;
    live = null;
    if (v !== actual) commit(v);
  }
  function cancel(): void {
    drag = null;
    live = null;
  }
  function key(ev: KeyboardEvent): void {
    const k = ev.key;
    const next = k === 'ArrowRight' || k === 'ArrowUp' ? level + 10 : k === 'ArrowLeft' || k === 'ArrowDown' ? level - 10 : k === 'Home' ? 0 : k === 'End' ? 100 : null;
    if (next === null) return;
    ev.preventDefault();
    commit(clamp(next));
  }
</script>

<div
  bind:this={box}
  class="db"
  class:is-vert={vertical}
  class:is-flex={height === undefined}
  class:is-drag={drag?.moved}
  class:is-off={level === 0}
  class:is-low={level < 14}
  style:height={height !== undefined ? `${height}px` : undefined}
  role="slider"
  tabindex="0"
  aria-label="{entity.name} brightness"
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={level}
  aria-valuetext="{level} %"
  aria-orientation={vertical ? 'vertical' : 'horizontal'}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={cancel}
  onlostpointercapture={cancel}
  onclick={(e) => e.stopPropagation()}
  onkeydown={key}
>
  <span class="db-fill" style:transform={vertical ? `translateY(${100 - level}%)` : `translateX(${level - 100}%)`}><span class="db-grip"></span></span>
  <span class="db-val" aria-hidden="true">{level} %</span>
</div>

<style>
  .db { position: relative; width: 100%; border-radius: calc(var(--tile-radius, 20px) - 4px); background: var(--tile-well, var(--bg-200)); overflow: hidden; touch-action: none; cursor: ew-resize; user-select: none; -webkit-user-select: none; transition: transform 160ms ease; }
  .db.is-flex { flex: 1; align-self: stretch; height: auto; min-height: 40px; }
  .db.is-flex:not(.is-vert) { flex: none; align-self: flex-end; height: min(100%, 64px); }
  .db:active { transform: scale(1.01); }
  .db.is-vert { cursor: ns-resize; }
  .db.is-vert .db-grip { top: 8px; right: 50%; width: min(40%, 28px); height: 4px; transform: translateX(50%); }
  .db.is-vert .db-val { top: auto; bottom: 12px; left: 50%; transform: translateX(-50%) scale(0.9); }
  .db.is-vert.is-drag .db-val { transform: translateX(-50%); }
  .db:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .db-fill { position: absolute; inset: 0; border-radius: inherit; background: var(--lit-fill, color-mix(in srgb, var(--warning) 65%, white)); transition: transform 260ms cubic-bezier(0.2, 0.8, 0.2, 1); will-change: transform; }
  .db.is-drag .db-fill { transition: none; }
  .db-grip { position: absolute; top: 50%; right: 8px; width: 4px; height: min(40%, 24px); border-radius: 2px; background: rgb(0 0 0 / 0.28); transform: translateY(-50%); transition: opacity 160ms ease; }
  .db.is-off .db-grip { opacity: 0; }
  .db-val { position: absolute; top: 50%; left: 12px; font-size: 13px; font-weight: 600; font-variant-numeric: tabular-nums; color: rgb(0 0 0 / 0.7); opacity: 0; transform: translateY(-50%) scale(0.9); transition: opacity 140ms ease, transform 140ms ease; pointer-events: none; }
  .db.is-drag .db-val { opacity: 1; transform: translateY(-50%); }
  .db.is-low .db-val { color: var(--ink-muted); }
  @media (prefers-reduced-motion: reduce) { .db-fill, .db { transition: none; } }
</style>
