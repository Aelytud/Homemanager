<script lang="ts">
  /** A room as one big tile: warm when lights are on, the bulb switches all of them, a tap opens it. */
  import { Icon } from '@aelytud/kronos-ui';
  import { isOn, plainName } from '$lib/entity.js';
  import type { AreaItem } from '$lib/types/homemanager.js';
  import { flipRoomLights, roomFacts } from './actions.js';

  interface Props {
    area: AreaItem;
    onopen: (area: AreaItem) => void;
  }
  let { area, onopen }: Props = $props();
  const f = $derived(roomFacts(area.id));
  const sub = $derived.by(() => {
    const out: string[] = [];
    if (f.temp) out.push(`${f.temp.numericValue?.toFixed(1)}°`);
    if (f.lights.length) out.push(f.lit.length ? `${f.lit.length} ${f.lit.length === 1 ? 'light' : 'lights'} on` : out.length ? 'lights off' : 'Lights off');
    else if (f.switches.length) out.push(f.switches.length === 1 ? `${plainName(f.switches[0]!)} ${isOn(f.switches[0]!) ? 'on' : 'off'}` : `${f.switches.filter(isOn).length} of ${f.switches.length} on`);
    return out.join(', ');
  });
</script>

<div class="rt" class:is-lit={f.lit.length > 0}>
  <button type="button" class="rt-open" onclick={() => onopen(area)} aria-label="Open {area.name}">
    <span class="rt-name">{area.name}</span>
    <span class="rt-sub">{sub}</span>
  </button>
  {#if f.lights.length}
    <button type="button" class="rt-light" aria-label={f.lit.length ? `Turn off lights in ${area.name}` : `Turn on lights in ${area.name}`} aria-pressed={f.lit.length > 0} onclick={() => flipRoomLights(area.id)}>
      <Icon name="lightbulb" size={24} />
    </button>
  {/if}
</div>

<style>
  .rt { container-type: inline-size; position: relative; height: 100%; min-height: 0; border-radius: var(--tile-radius, 20px); background: var(--tile-bg, var(--bg-100)); color: var(--ink); transition: background-color 220ms ease, color 220ms ease; }
  .rt.is-lit { background: var(--lit-bg, var(--tile-bg, var(--bg-100))); color: var(--lit-ink, var(--ink)); }
  .rt-open { display: flex; flex-direction: column; justify-content: flex-end; gap: var(--space-1); width: 100%; height: 100%; padding: var(--space-5) var(--space-5); border: 0; border-radius: inherit; background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; }
  .rt-open:focus-visible, .rt-light:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .rt-name { font-size: var(--tile-title, 20px); font-weight: 650; line-height: 1.2; }
  .rt-sub { font-size: 14px; opacity: 0.7; }
  .rt-light { position: absolute; top: 12px; right: 12px; display: grid; place-items: center; width: 52px; height: 52px; border: 0; border-radius: 50%; background: var(--tile-well, var(--bg-200)); color: var(--ink-muted); cursor: pointer; }
  .rt.is-lit .rt-light { background: var(--lit-well, color-mix(in srgb, var(--warning) 24%, var(--bg-100))); color: var(--lit-icon, var(--warning)); }
  @container (max-width: 170px) {
    .rt-open { padding: var(--space-4); }
    .rt-name { font-size: 17px; }
    .rt-sub { font-size: 13px; }
    .rt-light { top: 8px; right: 8px; width: 44px; height: 44px; }
  }
</style>
