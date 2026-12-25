<script lang="ts">
  /** Surface and title line that the cards on a dashboard share. */
  import type { Snippet } from 'svelte';
  import { Icon } from '@aelytud/kronos-ui';

  interface Props {
    title: string;
    aside?: string;
    href?: string;
    children?: Snippet;
  }
  let { title, aside, href, children }: Props = $props();
</script>

<section class="cf">
  <header>
    {#if href}<a {href}>{title}<Icon name="chevron-right" size={14} /></a>{:else}<h3>{title}</h3>{/if}
    {#if aside}<span>{aside}</span>{/if}
  </header>
  {@render children?.()}
</section>

<style>
  .cf { display: flex; flex-direction: column; gap: var(--space-3); height: 100%; min-height: 0; padding: var(--space-4) var(--space-5) var(--space-5); border-radius: var(--tile-radius, 20px); background: var(--tile-bg, var(--bg-100)); color: var(--ink); overflow: hidden; }
  header { display: flex; align-items: center; gap: var(--space-3); min-height: 24px; flex: none; }
  h3, a { display: inline-flex; align-items: center; gap: var(--space-1); min-width: 0; margin: 0; color: var(--ink); font-size: var(--tile-name, 16px); line-height: 24px; font-weight: 600; text-decoration: none; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  a :global(svg) { flex: none; color: var(--ink-subtle); }
  a:hover :global(svg) { color: var(--ink); }
  a:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; border-radius: 4px; }
  span { margin-left: auto; flex: none; font-size: 14px; color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; }
</style>
