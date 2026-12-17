<script lang="ts">
  /*
   * One device as a big rounded tile. Lights with a dimmer get the drag bar, thermostats the
   * stepper, anything switchable toggles on tap, sensors just read out. `wide` lays the
   * controls out side by side; the room sheet and the dashboard both use it.
   */
  import { Icon } from '@aelytud/kronos-ui';
  import { entityBrightness, entityCurrentTemp, entityIcon, isControllable, isOn, stateText, stateTone } from '$lib/entity.js';
  import { getAreas } from '$lib/state/home.svelte.js';
  import type { EntityItem } from '$lib/types/homemanager.js';
  import { flip } from './actions.js';
  import DimBar from './DimBar.svelte';
  import TempStepper from './TempStepper.svelte';

  interface Props {
    entity: EntityItem;
    /** Show the room under the name. */
    showArea?: boolean;
    /** Fill the space it is given (dashboard cards) instead of a fixed minimum. */
    fill?: boolean;
    /** Smaller tile for inside a room card: same parts, less padding and smaller controls. */
    compact?: boolean;
  }
  let { entity, showArea = false, fill = false, compact = false }: Props = $props();

  const dimmable = $derived(entity.domain === 'light' && entity.capabilities.includes('brightness'));
  const on = $derived(isOn(entity));
  const area = $derived(showArea ? (getAreas().find((a) => a.id === entity.areaId)?.name ?? '') : '');
  const hue = $derived(typeof entity.attributes.hue === 'number' ? entity.attributes.hue : null);
  const unavailable = $derived(entity.state === 'unavailable');
</script>

{#if dimmable || entity.domain === 'climate'}
  <div class="dt is-wide" class:is-compact={compact} class:is-on={on} class:is-fill={fill} class:is-off-line={unavailable} style:--hue={hue}>
    <div class="dt-head">
      {#if dimmable}
        <button type="button" class="dt-ic" aria-label="{on ? 'Turn off' : 'Turn on'} {entity.name}" aria-pressed={on} onclick={() => flip(entity)}><Icon name={entityIcon(entity)} size={compact ? 18 : 22} /></button>
      {:else}
        <span class="dt-ic is-heat" class:is-on={entity.attributes.action === 'Heating'}><Icon name={entityIcon(entity)} size={compact ? 18 : 22} /></span>
      {/if}
      <span class="dt-name"><strong>{entity.name}</strong>{#if area}<em>{area}</em>{/if}</span>
      <span class="dt-val">{dimmable ? (on ? `${entityBrightness(entity)} %` : 'Off') : `now ${entityCurrentTemp(entity)?.toFixed(1) ?? '?'}°`}</span>
    </div>
    <div class="dt-ctl">{#if dimmable}<DimBar {entity} height={compact ? 36 : fill ? undefined : 56} />{:else}<TempStepper {entity} size={compact ? 40 : 64} />{/if}</div>
  </div>
{:else if isControllable(entity)}
  <button type="button" class="dt" class:is-compact={compact} class:is-on={on} class:is-fill={fill} class:is-off-line={unavailable} style:--hue={hue} aria-pressed={on} onclick={() => flip(entity)}>
    <span class="dt-ic"><Icon name={entityIcon(entity)} size={compact ? 18 : 22} /></span>
    <span class="dt-name"><strong>{entity.name}</strong>{#if area}<em>{area}</em>{/if}</span>
    <span class="dt-state">{stateText(entity)}</span>
  </button>
{:else}
  <div class="dt is-read" class:is-compact={compact} class:is-fill={fill} class:is-warn={stateTone(entity) === 'warning'} class:is-off-line={unavailable}>
    <span class="dt-ic"><Icon name={entityIcon(entity)} size={compact ? 18 : 22} /></span>
    <span class="dt-name"><strong>{entity.name}</strong>{#if area}<em>{area}</em>{/if}</span>
    <span class="dt-reading">{stateText(entity)}</span>
  </div>
{/if}

<style>
  .dt {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-1);
    min-height: 132px;
    padding: var(--space-4);
    border: 0;
    border-radius: var(--tile-radius, 20px);
    background: var(--tile-bg, var(--bg-100));
    color: var(--ink);
    font: inherit;
    text-align: left;
    transition: background-color 200ms ease;
  }
  .dt.is-fill { height: 100%; min-height: 0; }
  button.dt { cursor: pointer; }
  button.dt:active { transform: scale(0.985); }
  .dt:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .dt.is-wide { gap: var(--space-4); justify-content: space-between; }
  .dt.is-off-line { opacity: 0.5; }

  .dt-ic { display: grid; place-items: center; flex: none; width: 46px; height: 46px; border: 0; border-radius: 50%; background: var(--tile-well, var(--bg-200)); color: var(--ink-muted); cursor: inherit; transition: background-color 200ms ease, color 200ms ease; }
  button.dt-ic { cursor: pointer; }
  button.dt-ic:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .dt.is-on .dt-ic, .dt-ic.is-heat.is-on { background: color-mix(in srgb, hsl(var(--hue, 38) 90% 55%) 24%, transparent); color: hsl(var(--hue, 38) 85% 48%); }
  :global([data-theme='dark']) .dt.is-on .dt-ic { color: hsl(var(--hue, 38) 90% 65%); }

  .dt-name { display: flex; flex-direction: column; min-width: 0; margin-top: auto; }
  .dt.is-wide .dt-name { margin-top: 0; flex: 1; }
  .dt-name strong { font-size: var(--tile-name, 16px); font-weight: 600; line-height: 1.25; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dt-name em { font-style: normal; font-size: 13px; color: var(--ink-muted); }
  .dt-state { font-size: 14px; color: var(--ink-muted); }
  .dt.is-on .dt-state { color: var(--ink); }
  .dt-reading { font-size: 22px; font-weight: 300; font-variant-numeric: tabular-nums; }
  .dt.is-warn .dt-reading { color: var(--warning); }

  .dt.is-compact { min-height: 0; padding: var(--space-3); gap: 2px; }
  .dt.is-compact.is-wide { gap: var(--space-3); }
  .dt.is-compact .dt-ic { width: 36px; height: 36px; }
  .dt.is-compact .dt-name { margin-top: var(--space-2); }
  .dt.is-compact.is-wide .dt-name { margin-top: 0; }
  .dt.is-compact .dt-state, .dt.is-compact .dt-val { font-size: 13px; }
  .dt.is-compact .dt-reading { font-size: 18px; }
  .dt-ctl { display: flex; flex: 1; align-items: center; width: 100%; min-height: 0; }
  .dt.is-fill .dt-ctl { align-items: stretch; }
  .dt-head { display: flex; align-items: center; gap: var(--space-3); width: 100%; }
  .dt-val { font-size: 15px; color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; }
</style>
