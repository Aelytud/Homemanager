<script lang="ts">
  /** A whole dashboard as it will look, scaled to the width it gets. Live data, no commands. */
  import { setContext } from 'svelte';
  import type { HomeCardItem } from './HomeCard.svelte';
  import HomeCard from './HomeCard.svelte';
  setContext('hm-dashboard', undefined);

  interface Props {
    cards: HomeCardItem[];
    /** Cards can be pressed; without it the whole preview is one picture. */
    onpress?: (card: HomeCardItem) => void;
    /** What pressing does, for the name of the button: "Leave out". */
    action?: string;
    /** Ids of the marked cards; the others step back. */
    marked?: string[] | null;
  }
  let { cards, onpress, action = '', marked = null }: Props = $props();

  /** Width of a dashboard on a normal screen. */
  const FULL = 1106;
  let width = $state(0);
  let height = $state(0);
  const scale = $derived(width ? Math.min(1, width / FULL) : 0);
</script>

<div class="lp" bind:clientWidth={width} style:height="{height * scale}px">
  <div class="lp-in" bind:clientHeight={height} style:transform="scale({scale})">
    {#each cards as c (c.id)}
      <div class="lp-cell" class:is-dim={marked && !marked.includes(c.id)} style:grid-column="span {c.w}" style:grid-row="span {c.h}">
        <div class="lp-card" inert><HomeCard card={c} h={c.h ?? 3} /></div>
        {#if onpress}
          <button type="button" class="lp-hit" class:is-on={marked?.includes(c.id)} aria-label="{action} {c.title}" aria-pressed={marked ? marked.includes(c.id) : undefined} onclick={() => onpress(c)}><span>{marked?.includes(c.id) ? 'Take back' : action}</span></button>
        {/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .lp { position: relative; width: 100%; overflow: hidden; }
  .lp-in { position: absolute; top: 0; left: 0; display: grid; grid-template-columns: repeat(12, minmax(0, 1fr)); grid-auto-rows: 56px; grid-auto-flow: row dense; gap: var(--space-4); width: 1106px; transform-origin: top left; }
  .lp-cell { position: relative; min-width: 0; min-height: 0; }
  .lp-card { height: 100%; pointer-events: none; transition: opacity 160ms ease; }
  .lp-cell.is-dim .lp-card { opacity: 0.35; }
  .lp-hit { position: absolute; inset: 0; display: grid; place-items: center; padding: 0; border: 0; border-radius: var(--tile-radius, 20px); background: none; color: var(--ink); font: inherit; cursor: pointer; }
  .lp-hit span { padding: var(--space-2) var(--space-5); border-radius: 12px; background: var(--ink); color: var(--bg-000); font-size: 22px; line-height: 30px; font-weight: 500; opacity: 0; }
  .lp-hit.is-on { box-shadow: inset 0 0 0 3px var(--ink); }
  .lp-hit:hover span, .lp-hit:focus-visible span { opacity: 1; }
  .lp-hit:focus-visible { outline: 4px solid var(--focus); outline-offset: 2px; }
  @media (prefers-reduced-motion: reduce) { .lp-card { transition: none; } }
</style>
