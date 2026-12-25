<script lang="ts">
  /*
   * Several devices or readings in one card, a line each. It shows as many whole lines as fit;
   * the last one says how many are left and opens the full list.
   */
  import { Button, Icon, Switch } from '@aelytud/kronos-ui';
  import { entityCurrentTemp, entityIcon, entityTargetTemp, isOn, isOpening, plainName, stateText, stateTone } from '$lib/entity.js';
  import { getAreas } from '$lib/state/home.svelte.js';
  import { canControl, flip, run } from '$lib/tiles/actions.js';
  import type { EntityItem } from '$lib/types/homemanager.js';
  import CardFrame from './CardFrame.svelte';

  interface Props {
    title: string;
    entities: EntityItem[];
    kind: 'devices' | 'readings' | 'climate_list';
  }
  let { title, entities, kind }: Props = $props();

  const LINE = 40;
  let height = $state(0);
  // Open doors first, everything else as it was put in.
  const list = $derived(kind === 'readings' && entities.some(isOpening) ? [...entities].sort((a, b) => Number(isOn(b)) - Number(isOn(a))) : entities);
  /** Lines grow a little instead of leaving the end of the card empty. */
  const line = $derived(height && list.length * LINE <= height ? Math.min(52, Math.floor(height / list.length)) : LINE);
  const fits = $derived(height ? Math.max(1, Math.floor((height + 1) / LINE)) : list.length);
  const shown = $derived(list.length <= fits ? list : list.slice(0, Math.max(1, fits - 1)));
  const roomOf = (e: EntityItem) => getAreas().find((a) => a.id === e.areaId)?.name;
  /** Rooms say enough for one thermostat or temperature per room. */
  const nameOf = (e: EntityItem) => {
    const room = roomOf(e);
    const single = kind === 'climate_list' || e.unit === '°C';
    return single && room && list.filter((x) => x.areaId === e.areaId).length === 1 ? room : plainName(e);
  };
  const open = $derived(list.filter((e) => isOpening(e) && isOn(e)).length);
  const aside = $derived(
    list.some(isOpening) ? (open ? `${open} open` : 'All closed') : kind === 'devices' ? (list.some((e) => e.domain === 'cover') ? `${list.filter(isOn).length} open` : `${list.filter(isOn).length} on`) : undefined
  );
  const href = $derived(
    kind === 'climate_list' ? '/devices?domain=climate' : `/devices?domain=${list[0]?.domain ?? ''}`
  );
  function warm(e: EntityItem, by: number): void {
    const t = Math.max(5, Math.min(30, (entityTargetTemp(e) ?? 20) + by));
    void run(e, 'set_temperature', { temperature: t });
  }
  const now = (e: EntityItem) => {
    const t = entityCurrentTemp(e);
    return t === null ? '' : `${t.toFixed(1)}°`;
  };
</script>

<CardFrame {title} {aside} {href}>
  <ul bind:clientHeight={height} style:--line-h="{line}px">
    {#each shown as e (e.id)}
      <li class:is-off={e.state === 'unavailable'}>
        <span class="lc-ic" class:is-on={kind !== 'readings' && isOn(e)}><Icon name={entityIcon(e)} size={16} /></span>
        <span class="lc-name">{nameOf(e)}</span>
        {#if kind === 'climate_list'}
          <span class="lc-now">{now(e)}</span>
          <span class="lc-set">
            <Button size="sm" variant="ghost" icon="minus" aria-label="Colder in {nameOf(e)}" disabled={!canControl()} onclick={() => warm(e, -0.5)} />
            <b>{(entityTargetTemp(e) ?? 20).toFixed(1)}°</b>
            <Button size="sm" variant="ghost" icon="plus" aria-label="Warmer in {nameOf(e)}" disabled={!canControl()} onclick={() => warm(e, 0.5)} />
          </span>
        {:else if kind === 'devices' && e.domain === 'cover'}
          <span class="lc-value">{stateText(e)}</span>
          <span class="lc-set">
            <Button size="sm" variant="ghost" icon="chevron-up" aria-label="Open {plainName(e)}" disabled={!canControl()} onclick={() => void run(e, 'open')} />
            <Button size="sm" variant="ghost" icon="chevron-down" aria-label="Close {plainName(e)}" disabled={!canControl()} onclick={() => void run(e, 'close')} />
          </span>
        {:else}
          <span class="lc-value is-{stateTone(e) ?? 'plain'}">{kind === 'devices' ? '' : stateText(e)}</span>
          {#if kind === 'devices'}<Switch label={plainName(e)} hideLabel checked={isOn(e)} disabled={!canControl()} onchange={() => flip(e)} />{/if}
        {/if}
      </li>
    {/each}
    {#if shown.length < list.length}<li class="lc-more"><a {href}>{list.length - shown.length} more</a></li>{/if}
  </ul>
</CardFrame>

<style>
  ul { list-style: none; flex: 1; min-height: 0; margin: 0; padding: 0; overflow: hidden; font-size: 14px; line-height: 20px; }
  li { display: flex; align-items: center; gap: var(--space-3); height: var(--line-h); box-sizing: border-box; }
  li + li { border-top: 1px solid var(--line); }
  li.is-off { opacity: 0.5; }
  .lc-ic { display: grid; place-items: center; flex: none; width: 16px; color: var(--ink-muted); }
  .lc-ic.is-on { color: var(--warning); }
  .lc-name { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .lc-value, .lc-now { color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .lc-value.is-warning { color: var(--warning); }
  .lc-value.is-danger { color: var(--danger); }
  .lc-set { display: inline-flex; align-items: center; margin-right: calc(-1 * var(--space-2)); }
  .lc-set b { width: 48px; font-weight: 500; text-align: center; font-variant-numeric: tabular-nums; }
  .lc-more a { color: var(--ink-muted); text-decoration: none; }
  .lc-more a:hover { color: var(--ink); text-decoration: underline; text-underline-offset: 3px; }
</style>
