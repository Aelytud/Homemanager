<script lang="ts">
  /** How a battery went lately: the load behind a backup, the charge of a storage. */
  import { api } from '$lib/api/client.js';
  import type { EnergyBattery } from '$lib/types/homemanager.js';
  import { TrendChart } from '@aelytud/kronos-ui';

  interface Props {
    battery: EnergyBattery;
    range: 'day' | 'week' | 'month';
  }
  let { battery, range }: Props = $props();
  const backup = $derived(battery.kind === 'backup');

  let trend = $state<{ labels: string[]; values: number[] }>({ labels: [], values: [] });
  const RANGE = { day: '24h', week: '7d', month: '30d' } as const;
  $effect(() => {
    const id = battery.trendEntityId;
    const span = RANGE[range];
    if (!id) return;
    let stale = false;
    void api
      .get<{ points: { recordedAt: string; numericValue?: number | null }[] }>(`/api/v1/entities/${encodeURIComponent(id)}/history?range=${span}`)
      .then((r) => {
        if (stale) return;
        const points = r.points.filter((p) => typeof p.numericValue === 'number');
        trend = {
          labels: points.map((p) =>
            new Date(p.recordedAt).toLocaleString(undefined, span === '24h' ? { timeStyle: 'short' } : { dateStyle: 'short', timeStyle: 'short' })
          ),
          values: points.map((p) => p.numericValue as number)
        };
      })
      .catch(() => undefined);
    return () => {
      stale = true;
    };
  });
</script>

{#if trend.values.length > 2}
  <div class="bt"><TrendChart values={trend.values} labels={trend.labels} unit={backup ? 'W' : '%'} label={`${battery.name} ${backup ? 'load' : 'charge'}`} /></div>
{/if}

<style>
  .bt { height: 56px; }
  .bt :global(.tc) { height: 56px; min-height: 56px; }
</style>
