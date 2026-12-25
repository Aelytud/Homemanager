<script lang="ts">
  import { Button, Dialog, Icon } from '@aelytud/kronos-ui';
  import { entityIcon, isControllable, isDiagnostic, plainName, stateText, stateTone } from '$lib/entity.js';
  import { getEntities } from '$lib/state/home.svelte.js';
  import type { AreaItem, EntityItem } from '$lib/types/homemanager.js';
  import { flipRoomLights, roomFacts } from './actions.js';
  import DeviceTile from './DeviceTile.svelte';

  interface Props {
    area: AreaItem;
    onclose: () => void;
  }
  let { area, onclose }: Props = $props();

  const all = $derived(getEntities().filter((e) => e.areaId === area.id && !isDiagnostic(e)));
  const wide = (e: EntityItem) => (e.domain === 'light' && e.capabilities.includes('brightness')) || e.domain === 'climate';
  /** What can be switched, the wide tiles first so that the rows fill up. */
  const list = $derived(all.filter((e) => isControllable(e) || e.domain === 'climate').sort((a, b) => Number(wide(b)) - Number(wide(a)) || Number(b.domain === 'light') - Number(a.domain === 'light')));
  /** What only tells something, without what the tiles above already say. */
  const readings = $derived(all.filter((e) => !list.includes(e) && e.unit !== 'kWh' && e.state !== 'unknown' && (e.domain === 'binary_sensor' || e.numericValue != null) && !(e.unit === '°C' && list.some((x) => x.domain === 'climate' && x.deviceId === e.deviceId)) && !(e.unit === '%' && list.some((x) => x.domain === 'cover' && x.deviceId === e.deviceId))));
  const short = (name: string) => (name.startsWith(`${area.name} `) ? name.charAt(area.name.length + 1).toUpperCase() + name.slice(area.name.length + 2) : name);
  const facts = $derived(roomFacts(area.id));
  const first = (t: string) => t.charAt(0).toUpperCase() + t.slice(1);
  const subtitle = $derived(
    first([
      facts.temp ? `${facts.temp.numericValue?.toFixed(1)}°` : null,
      facts.humidity ? `${facts.humidity.numericValue?.toFixed(0)} % humidity` : null,
      facts.lights.length
        ? facts.lit.length
          ? `${facts.lit.length} of ${facts.lights.length} lights on`
          : 'lights off'
        : null
    ]
      .filter(Boolean)
      .join(', '))
  );
</script>

<Dialog open={true} title={area.name} description={subtitle} maxWidth="min(960px, 92vw)" {onclose}>
  <div class="rs-grid">
    {#each list as e (e.id)}
      <div
        class="rs-cell"
        class:is-wide={wide(e)}
      >
        <DeviceTile entity={e} label={short(plainName(e))} fill />
      </div>
    {/each}
  </div>
  {#if !list.length && !readings.length}<p class="rs-empty">No devices in this room yet.</p>{/if}
  {#if readings.length}
    <ul class="rs-list">
      {#each readings as e (e.id)}
        <li><Icon name={entityIcon(e)} size={16} /><span>{short(plainName(e))}</span><b class="is-{stateTone(e) ?? 'plain'}">{stateText(e)}</b></li>
      {/each}
    </ul>
  {/if}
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
  .rs-cell { display: grid; min-width: 0; }
  .rs-cell.is-wide { grid-column: span 2; }
  .rs-list { list-style: none; display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); column-gap: var(--space-8); margin: var(--space-5) 0 0; padding: 0; font-size: 14px; line-height: 20px; }
  .rs-list li { display: flex; align-items: center; gap: var(--space-3); height: 40px; border-bottom: 1px solid var(--line); }
  .rs-list li > :global(svg) { flex: none; color: var(--ink-muted); }
  .rs-list span { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .rs-list b { font-weight: 400; color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .rs-list b.is-warning { color: var(--warning); }
  .rs-list b.is-danger { color: var(--danger); }
  .rs-empty { color: var(--ink-muted); }
  @media (max-width: 640px) { .rs-cell.is-wide { grid-column: auto; } }
</style>
