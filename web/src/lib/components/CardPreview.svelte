<script lang="ts">
  import HomeCard, { type HomeCardItem } from './HomeCard.svelte';
  import { setContext } from 'svelte';
  // Previews never save anything (and must not show the edit button).
  setContext('hm-dashboard', undefined);

  /**
   * A real card, drawn at the size it gets on the dashboard and scaled down to fit the box.
   * Inert: it shows live data but cannot be clicked.
   */
  interface Props {
    card: HomeCardItem;
    /** Box to fit into; the card keeps its own aspect ratio. */
    maxWidth: number;
    maxHeight: number;
    /** Size of one grid column and row on the dashboard, in px. */
    colWidth?: number;
    rowHeight?: number;
    gap?: number;
  }
  let { card, maxWidth, maxHeight, colWidth = 92, rowHeight = 56, gap = 16 }: Props = $props();

  const w = $derived(card.w ?? 4);
  const h = $derived(card.h ?? 3);
  const naturalW = $derived(w * colWidth + (w - 1) * gap);
  const naturalH = $derived(h * rowHeight + (h - 1) * gap);
  const scale = $derived(Math.min(1, maxWidth / naturalW, maxHeight / naturalH));
</script>

<div class="cp" style:width="{naturalW * scale}px" style:height="{naturalH * scale}px" aria-hidden="true">
  <div class="cp-inner" inert style:width="{naturalW}px" style:height="{naturalH}px" style:transform="scale({scale})">
    <HomeCard {card} {h} />
  </div>
</div>

<style>
  .cp { position: relative; flex: none; }
  .cp-inner { position: absolute; top: 0; left: 0; display: grid; transform-origin: top left; pointer-events: none; }
  .cp-inner > :global(*) { min-height: 0; }
</style>
