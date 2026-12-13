<script lang="ts">
  /** Brightness as a wide bar you drag (or arrow-key) to the level you want. */
  import { isOn } from '$lib/entity.js';
  import type { EntityItem } from '$lib/types/homemanager.js';
  import { run } from './actions.js';

  interface Props {
    entity: EntityItem;
    height?: number;
  }
  let { entity, height = 56 }: Props = $props();

  let drag = $state<number | null>(null);
  const level = $derived(drag ?? (isOn(entity) ? Number(entity.attributes.brightness ?? 100) : 0));

  function at(ev: PointerEvent, el: HTMLElement): number {
    const r = el.getBoundingClientRect();
    return Math.round(Math.max(0, Math.min(1, (ev.clientX - r.left) / r.width)) * 100);
  }
  function down(ev: PointerEvent): void {
    const el = ev.currentTarget as HTMLElement;
    el.setPointerCapture(ev.pointerId);
    drag = at(ev, el);
  }
  function move(ev: PointerEvent): void {
    if (drag !== null) drag = at(ev, ev.currentTarget as HTMLElement);
  }
  function up(): void {
    if (drag === null) return;
    const v = drag;
    drag = null;
    void run(entity, 'set_brightness', { brightness: v });
  }
  function key(ev: KeyboardEvent): void {
    const step = ev.key === 'ArrowRight' || ev.key === 'ArrowUp' ? 10 : ev.key === 'ArrowLeft' || ev.key === 'ArrowDown' ? -10 : 0;
    if (!step) return;
    ev.preventDefault();
    void run(entity, 'set_brightness', { brightness: Math.max(0, Math.min(100, level + step)) });
  }
</script>

<div
  class="db"
  style:height="{height}px"
  role="slider"
  tabindex="0"
  aria-label="{entity.name} brightness"
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={level}
  aria-valuetext="{level} %"
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={() => (drag = null)}
  onkeydown={key}
>
  <span class="db-fill" class:is-moving={drag !== null} style:width="{level}%"></span>
</div>

<style>
  .db { position: relative; width: 100%; border-radius: calc(var(--tile-radius, 20px) - 4px); background: var(--tile-well, var(--bg-200)); overflow: hidden; touch-action: none; cursor: ew-resize; }
  .db:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .db-fill { position: absolute; inset: 0 auto 0 0; background: var(--lit-fill, color-mix(in srgb, var(--warning) 65%, white)); transition: width 160ms ease; }
  .db-fill.is-moving { transition: none; }
</style>
