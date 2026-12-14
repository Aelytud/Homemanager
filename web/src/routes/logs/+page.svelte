<script lang="ts">
  import { LogView, PageHeader } from '@aelytud/kronos-ui';
  import { getLogs } from '$lib/state/home.svelte.js';
  import { toLogLines } from '$lib/types/homemanager.js';

  const logs = $derived(toLogLines(getLogs()));
</script>

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'System' }]}
    title="Event logs"
    description="Live stream from the Rust EventBus, protocol bridges, and YAML automation engine."
  />
  <div class="u-main-body lg-body">
    <LogView lines={logs} height="fill" />
  </div>
</div>

<style>
  /* The log fills the window below the header; it scrolls inside, the page does not. */
  .lg-body { flex: 1; min-height: 0; }
</style>
