<script lang="ts">
  /** What uses the most power right now. */
  import { BarList } from '@aelytud/kronos-ui';
  import { meterName, watts } from '$lib/energy.js';
  import { getEnergy } from '$lib/state/home.svelte.js';
  import CardFrame from './CardFrame.svelte';

  let { title }: { title: string } = $props();
  let height = $state(0);
  const ROW = 41;
  const energy = $derived(getEnergy());
  const items = $derived(
    [...(energy?.byDevice ?? [])]
      .filter((d) => d.powerW >= 1)
      .sort((a, b) => b.powerW - a.powerW)
      .slice(0, Math.max(1, Math.floor((height + 12) / ROW)))
      .map((d) => ({ label: meterName(d.name), value: d.powerW, display: watts(d.powerW) }))
  );
</script>

<CardFrame {title} href="/energy">
  <div class="cc" bind:clientHeight={height}>
    <BarList {items} loading={!energy} emptyText="Nothing with a power meter is on." />
  </div>
</CardFrame>

<style>
  .cc { flex: 1; min-height: 0; overflow: hidden; }
</style>
