<script lang="ts">
  /** The last 24 hours of one reading, or of the same reading in several rooms. */
  import { AreaChart, TrendChart } from '@aelytud/kronos-ui';
  import { stateText } from '$lib/entity.js';
  import { histories } from '$lib/history.js';
  import { getAreas } from '$lib/state/home.svelte.js';
  import type { EntityItem } from '$lib/types/homemanager.js';
  import CardFrame from './CardFrame.svelte';

  interface Props {
    title: string;
    entities: EntityItem[];
  }
  let { title, entities }: Props = $props();

  const COLORS = ['sky', 'amber', 'emerald', 'violet', 'rose'] as const;
  let height = $state(0);
  let width = $state(0);
  let data = $state.raw<{ labels: string[]; lines: Map<string, number[]> }>({ labels: [], lines: new Map() });
  let phase = $state<'loading' | 'ready' | 'error'>('loading');
  // Only a change of the readings loads again, not every new value.
  const ids = $derived(entities.map((e) => e.id).join('\n'));
  $effect(() => {
    const list = ids.split('\n').filter(Boolean);
    let stale = false;
    const load = () =>
      histories(list)
        .then((r) => {
          if (stale) return;
          data = r;
          phase = 'ready';
        })
        .catch(() => {
          if (!stale && !data.lines.size) phase = 'error';
        });
    void load();
    const t = setInterval(() => void (document.hidden || load()), 5 * 60_000);
    return () => {
      stale = true;
      clearInterval(t);
    };
  });
  const one = $derived(entities.length === 1 ? entities[0]! : null);
  const unit = $derived(entities[0]?.unit ?? '');
  /** The room says it best while there is one line per room. */
  const nameOf = (e: EntityItem) => (entities.filter((x) => x.areaId === e.areaId).length === 1 ? getAreas().find((a) => a.id === e.areaId)?.name : undefined) ?? e.name;
  // The line ends with what the title says right now.
  /** Rooms differ by a few degrees: a scale from zero would press all lines together. */
  const range = $derived.by(() => {
    const all = [...data.lines.values()].flat();
    const min = Math.min(...all);
    const max = Math.max(...all);
    const pad = Math.max((max - min) * 0.1, 0.5);
    const low = Math.floor(min - pad);
    return { min: min >= 0 ? Math.max(0, low) : low, max: Math.ceil(max + pad) };
  });
  const single = $derived(one ? (data.lines.get(one.id) ?? []) : []);
</script>

<CardFrame {title} aside={one ? stateText(one) : undefined} href={one ? `/devices?device=${encodeURIComponent(one.deviceId)}` : undefined}>
  <div class="gc" bind:clientHeight={height} bind:clientWidth={width}>
    {#if phase === 'error'}
      <p>The history could not be loaded.</p>
    {:else if phase === 'ready' && !data.lines.size}
      <p>No values yet. The line starts with the next one.</p>
    {:else if phase === 'ready' && one}
      <TrendChart label={title} values={single} labels={data.labels} {unit} threshold={unit === 'ppm' ? 1000 : undefined} />
    {:else if phase === 'ready' && height > 0}
      <AreaChart
        label={title}
        series={entities.filter((e) => data.lines.has(e.id)).map((e, i) => ({ name: nameOf(e), color: COLORS[i % COLORS.length], data: data.lines.get(e.id)! }))}
        labels={data.labels}
        {unit}
        height={Math.max(90, height - 32 * Math.ceil((entities.length * (width > 400 ? 150 : 190)) / Math.max(160, width)))}
        legend="list"
        yMin={range.min}
        yMax={range.max}
        points="never"
        syncGroup={false}
      />
    {/if}
  </div>
</CardFrame>

<style>
  .gc { flex: 1; min-height: 0; display: flex; flex-direction: column; justify-content: center; overflow: hidden; }
  .gc > :global(*) { width: 100%; }
  p { margin: 0; font-size: 14px; line-height: 20px; color: var(--ink-muted); }
</style>
