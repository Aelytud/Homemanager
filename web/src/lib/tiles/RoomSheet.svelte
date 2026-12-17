<script lang="ts">
  import { Button, Dialog } from '@aelytud/kronos-ui';
  import { getEntities } from '$lib/state/home.svelte.js';
  import type { AreaItem } from '$lib/types/homemanager.js';
  import { flipRoomLights, roomFacts } from './actions.js';
  import DeviceTile from './DeviceTile.svelte';

  interface Props {
    area: AreaItem;
    onclose: () => void;
  }
  let { area, onclose }: Props = $props();

  const list = $derived(getEntities().filter((e) => e.areaId === area.id));
  const facts = $derived(roomFacts(area.id));
  const subtitle = $derived(
    [
      facts.temp ? `${facts.temp.numericValue?.toFixed(1)}°` : null,
      facts.humidity ? `${facts.humidity.numericValue?.toFixed(0)} % humidity` : null,
      facts.lights.length
        ? facts.lit.length
          ? `${facts.lit.length} of ${facts.lights.length} lights on`
          : 'lights off'
        : null
    ]
      .filter(Boolean)
      .join(' · ')
  );
</script>

<Dialog open={true} title={area.name} description={subtitle} maxWidth="min(960px, 92vw)" {onclose}>
  <div class="rs-grid">
    {#each list as e (e.id)}
      <div
        class="rs-cell"
        class:is-wide={(e.domain === 'light' && e.capabilities.includes('brightness')) ||
          e.domain === 'climate'}
      >
        <DeviceTile entity={e} fill />
      </div>
    {:else}
      <p class="rs-empty">No devices in this room yet.</p>
    {/each}
  </div>
  {#snippet footer()}
    {#if facts.lights.length}
      <Button variant="secondary" icon="lightbulb" onclick={() => flipRoomLights(area.id)}>
        {facts.lit.length ? 'All off' : 'All on'}
      </Button>
    {/if}
    <Button variant="primary" onclick={onclose}>Close</Button>
  {/snippet}
</Dialog>

<style>
  .rs-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    grid-auto-rows: minmax(140px, auto);
    gap: var(--space-3);
  }
  .rs-cell.is-wide { grid-column: span 2; }
  .rs-empty { color: var(--ink-muted); }
  @media (max-width: 640px) { .rs-cell.is-wide { grid-column: auto; } }
</style>
