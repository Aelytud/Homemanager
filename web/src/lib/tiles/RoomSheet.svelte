<script lang="ts">
  /**
   * A room opened full size: every device of it as a tile. Closes with the ×, Escape or Q.
   * On the display it covers the screen; in the app it sits over the page.
   */
  import { Icon } from '@aelytud/kronos-ui';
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
  let closeBtn = $state<HTMLButtonElement | null>(null);

  /** Cards sit in a transformed grid; the sheet must live on <body> to cover the screen. */
  function portal(node: HTMLElement): { destroy: () => void } {
    const theme = node.parentElement?.closest('[data-theme]')?.getAttribute('data-theme');
    const host = node.parentElement?.closest<HTMLElement>('.dp');
    if (theme) node.setAttribute('data-theme', theme);
    if (host) for (const v of ['--tile-bg', '--tile-well', '--tile-radius', '--tile-name', '--tile-title', '--lit-bg', '--lit-ink', '--sheet-bg']) node.style.setProperty(v, getComputedStyle(host).getPropertyValue(v));
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }
  $effect(() => {
    closeBtn?.focus();
  });
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape') { e.preventDefault(); onclose(); } }} />

<div class="rs" use:portal role="dialog" aria-modal="true" aria-label={area.name}>
  <header class="rs-top">
    <div>
      <h2>{area.name}</h2>
      <p>{[facts.temp ? `${facts.temp.numericValue?.toFixed(1)}°` : null, facts.humidity ? `${facts.humidity.numericValue?.toFixed(0)} % humidity` : null, facts.lights.length ? (facts.lit.length ? `${facts.lit.length} of ${facts.lights.length} lights on` : 'lights off') : null].filter(Boolean).join(' · ')}</p>
    </div>
    <div class="rs-actions">
      {#if facts.lights.length}
        <button type="button" class="rs-pill" onclick={() => flipRoomLights(area.id)}><Icon name="lightbulb" size={18} />{facts.lit.length ? 'All off' : 'All on'}</button>
      {/if}
      <button type="button" class="rs-close" bind:this={closeBtn} aria-label="Close" onclick={onclose}><Icon name="x" size={22} /></button>
    </div>
  </header>
  <div class="rs-grid">
    {#each list as e (e.id)}
      <div class="rs-cell" class:is-wide={(e.domain === 'light' && e.capabilities.includes('brightness')) || e.domain === 'climate'}><DeviceTile entity={e} fill /></div>
    {:else}
      <p class="rs-empty">No devices in this room yet.</p>
    {/each}
  </div>
</div>

<style>
  .rs { position: fixed; inset: 0; z-index: 45; display: flex; flex-direction: column; gap: 24px; padding: 32px 40px; overflow: auto; background: var(--sheet-bg, var(--bg-000)); color: var(--ink); }
  .rs-top { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; }
  .rs-top h2 { margin: 0; font-size: 40px; font-weight: 650; line-height: 1.1; letter-spacing: -0.03em; }
  .rs-top p { margin: 6px 0 0; font-size: 16px; color: var(--ink-muted); }
  .rs-actions { display: flex; align-items: center; gap: 8px; }
  .rs-pill { display: inline-flex; align-items: center; gap: 8px; height: 48px; padding: 0 20px; border: 0; border-radius: 24px; background: var(--tile-bg, var(--bg-100)); color: var(--ink); font: inherit; font-size: 16px; font-weight: 500; cursor: pointer; }
  .rs-close { display: grid; place-items: center; width: 48px; height: 48px; border: 0; border-radius: 50%; background: var(--tile-bg, var(--bg-100)); color: var(--ink); cursor: pointer; }
  .rs-pill:focus-visible, .rs-close:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .rs-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); grid-auto-rows: minmax(140px, auto); gap: 12px; }
  .rs-cell.is-wide { grid-column: span 2; }
  .rs-empty { color: var(--ink-muted); }
  @media (max-width: 640px) { .rs { padding: 20px; } .rs-cell.is-wide { grid-column: auto; } }
</style>
