<script lang="ts">
  /** A thermostat as two big buttons and the target between them. */
  import { Icon } from '@aelytud/kronos-ui';
  import type { EntityItem } from '$lib/types/homemanager.js';
  import { run } from './actions.js';

  interface Props {
    entity: EntityItem;
    size?: number;
  }
  let { entity, size = 64 }: Props = $props();

  const target = $derived(Number(entity.attributes.target ?? entity.numericValue ?? 20));
  function nudge(d: number): void {
    void run(entity, 'set_temperature', { temperature: Math.round((target + d) * 2) / 2 });
  }
</script>

<div class="ts">
  <button type="button" style:width="{size}px" style:height="{size}px" aria-label="Colder" onclick={() => nudge(-0.5)}><Icon name="minus" size={Math.round(size * 0.38)} /></button>
  <strong style:font-size="min({Math.round(size * 0.72)}px, 11cqi)">{target.toFixed(1)}°</strong>
  <button type="button" style:width="{size}px" style:height="{size}px" aria-label="Warmer" onclick={() => nudge(0.5)}><Icon name="plus" size={Math.round(size * 0.38)} /></button>
</div>

<style>
  .ts { container-type: inline-size; display: flex; align-items: center; justify-content: space-between; gap: 12px; width: 100%; }
  .ts button { display: grid; place-items: center; flex: none; border: 0; border-radius: 50%; background: var(--tile-well, var(--bg-200)); color: var(--ink); cursor: pointer; transition: background-color 120ms ease; }
  .ts button:active { background: var(--line-strong); }
  .ts button:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .ts strong { min-width: 0; text-align: center; font-weight: 300; font-variant-numeric: tabular-nums; line-height: 1; }
</style>
