<script lang="ts">
  /** A line of an automation or scene: its fields and a button that removes it. */
  import type { Snippet } from 'svelte';
  import { Button, reveal } from '@aelytud/kronos-ui';

  interface Props {
    kind?: Snippet;
    children: Snippet;
    remove: string;
    onremove: () => void;
  }
  let { kind, children, remove, onremove }: Props = $props();
</script>

<li class="sr" transition:reveal class:has-kind={!!kind}>
  {#if kind}<div class="sr-kind">{@render kind()}</div>{/if}
  <div class="sr-fields">{@render children()}</div>
  <div class="sr-x"><Button variant="ghost" icon="x" aria-label={remove} title={remove} onclick={onremove} /></div>
</li>

<style>
  .sr { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--space-3); align-items: end; padding: var(--space-4) 0; }
  .sr.has-kind { grid-template-columns: 168px minmax(0, 1fr) auto; }
  .sr + :global(.sr) { border-top: 1px solid var(--line); }
  @media (max-width: 720px) {
    .sr.has-kind { grid-template-columns: minmax(0, 1fr) auto; }
    .sr.has-kind .sr-fields { grid-column: 1 / -1; grid-row: 2; }
    .sr.has-kind .sr-x { grid-column: 2; grid-row: 1; }
  }
</style>
