<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { DashboardGrid, Icon } from '@aelytud/kronos-ui';
  import HomeCard from '$lib/components/HomeCard.svelte';
  import { PANEL_FALLBACK, fromDto } from '$lib/dashboard.js';
  import { getDashboard, getDashboards, getEnergy, getEntities, lastTab, refreshEnergy, rememberTab } from '$lib/state/home.svelte.js';

  /*
   * Display mode: a dashboard tab on a wall tablet or a spare screen. It shows the tab that
   * was open in the app (or ?tab=), with the same cards, only dark and larger. The tabs at
   * the top switch between dashboards. After a while without touch it dims to a clock, so
   * the screen can stay on all day.
   */

  const IDLE_MS = 90_000;

  const tabs = $derived(getDashboards() ?? []);
  let tab = $state(page.url.searchParams.get('tab') ?? lastTab());
  const dash = $derived(getDashboard(tab) ?? getDashboard('home'));
  const cards = $derived((dash?.widgets.length ? dash.widgets : PANEL_FALLBACK).map(fromDto));
  const energy = $derived(getEnergy());
  const outside = $derived(getEntities().find((e) => e.id.includes('outside') && e.unit === '°C'));

  function switchTab(id: string): void {
    tab = id;
    rememberTab(id);
    void goto(`/display?tab=${encodeURIComponent(id)}`, { replaceState: true, noScroll: true, keepFocus: true });
  }

  let now = $state(new Date());
  let idle = $state(false);
  let full = $state(false);
  let lastTouch = Date.now();

  $effect(() => {
    const t = setInterval(() => {
      now = new Date();
      if (Date.now() - lastTouch > IDLE_MS && !document.querySelector('[role="dialog"]')) idle = true;
    }, 5_000);
    const eTimer = setInterval(() => {
      if (!document.hidden) void refreshEnergy().catch(() => null);
    }, 30_000);
    const onFs = () => (full = Boolean(document.fullscreenElement));
    document.addEventListener('fullscreenchange', onFs);
    return () => {
      clearInterval(t);
      clearInterval(eTimer);
      document.removeEventListener('fullscreenchange', onFs);
    };
  });

  // Keep the screen awake while the panel is shown (where the browser allows it).
  $effect(() => {
    let lock: { release: () => Promise<void> } | null = null;
    const nav = navigator as Navigator & { wakeLock?: { request: (t: 'screen') => Promise<{ release: () => Promise<void> }> } };
    void nav.wakeLock?.request('screen').then((l) => (lock = l)).catch(() => undefined);
    return () => void lock?.release();
  });

  function touch(): void {
    lastTouch = Date.now();
    idle = false;
  }

  async function toggleFull(): Promise<void> {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await document.documentElement.requestFullscreen().catch(() => undefined);
  }
</script>

<svelte:head><title>{dash?.title ?? 'Home'} · display</title></svelte:head>
<svelte:window onpointerdown={touch} onkeydown={touch} />

<div class="dp" data-theme="dark">
  {#if idle}
    <button type="button" class="dp-idle" aria-label="Wake the display" onclick={touch}>
      <span class="dp-idle-time">{now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</span>
      <span class="dp-idle-sub">{outside ? `${outside.numericValue?.toFixed(0)}° outside` : ''}</span>
    </button>
  {:else}
    <header class="dp-top">
      <nav class="dp-tabs" aria-label="Dashboards">
        {#each tabs as t (t.dashboardId)}
          <button type="button" class="dp-tab" class:is-on={t.dashboardId === dash?.dashboardId} aria-current={t.dashboardId === dash?.dashboardId ? 'page' : undefined} onclick={() => switchTab(t.dashboardId)}>{t.title}</button>
        {/each}
      </nav>
      <div class="dp-right">
        {#if energy}
          <span class="dp-energy"><Icon name="zap" size={18} />{(energy.flow.homeW / 1000).toFixed(1)} kW{energy.flow.solarW > 0 ? ` · ${(energy.flow.solarW / 1000).toFixed(1)} kW solar` : ''}</span>
        {/if}
        <button type="button" class="dp-ghost" aria-label={full ? 'Leave full screen' : 'Full screen'} onclick={() => void toggleFull()}><Icon name={full ? 'minus' : 'window'} size={20} /></button>
        <button type="button" class="dp-ghost" aria-label="Back to Homemanager" onclick={() => void goto(tab === 'home' ? '/' : `/?tab=${encodeURIComponent(tab)}`)}><Icon name="x" size={20} /></button>
      </div>
    </header>

    {#key dash?.dashboardId}
      <DashboardGrid items={cards} editing={false} columns={12} rowHeight={72} gap={14} stackBelow={720} name={(c) => c.title}>
        {#snippet item(card, s)}
          <HomeCard {card} h={s.h} />
        {/snippet}
      </DashboardGrid>
    {/key}
  {/if}
</div>

<style>
  .dp {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    padding: var(--space-6) var(--space-8) var(--space-8);
    overflow: auto;
    background: color-mix(in srgb, var(--bg-000) 70%, black);
    color: var(--ink);
    user-select: none;
    -webkit-tap-highlight-color: transparent;
    /* The same tiles as in the app, sized for across the room. */
    --tile-bg: var(--bg-000);
    --tile-well: var(--bg-100);
    --tile-radius: 24px;
    --tile-name: 19px;
    --tile-title: 23px;
    --clock-size: 96px;
    --lit-bg: color-mix(in srgb, var(--warning) 26%, white);
    --lit-ink: black;
    --sheet-bg: color-mix(in srgb, var(--bg-000) 88%, black);
  }
  .dp :global(.hc-scene) { min-height: 76px; font-size: 19px; }

  .dp-top { display: flex; align-items: center; justify-content: space-between; gap: var(--space-6); }
  .dp-tabs { display: flex; flex-wrap: wrap; gap: var(--space-2); }
  .dp-tab { height: 48px; padding: 0 var(--space-6); border: 0; border-radius: 24px; background: none; color: var(--ink-muted); font: inherit; font-size: 17px; font-weight: 500; cursor: pointer; }
  .dp-tab.is-on { background: var(--bg-000); color: var(--ink); }
  .dp-tab:focus-visible, .dp-ghost:focus-visible { outline: 3px solid var(--ink); outline-offset: 3px; }
  .dp-right { display: flex; align-items: center; gap: var(--space-2); }
  .dp-energy { display: inline-flex; align-items: center; gap: var(--space-2); margin-right: var(--space-3); font-size: 18px; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  .dp-ghost { display: grid; place-items: center; width: 52px; height: 52px; border: 0; border-radius: 26px; background: none; color: var(--ink-muted); cursor: pointer; }
  .dp-ghost:active { background: var(--bg-100); }

  .dp-idle { position: fixed; inset: 0; z-index: 50; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: var(--space-3); border: 0; background: black; color: color-mix(in srgb, var(--ink) 55%, black); font: inherit; cursor: pointer; }
  .dp-idle-time { font-size: 160px; font-weight: 200; letter-spacing: -0.05em; font-variant-numeric: tabular-nums; }
  .dp-idle-sub { font-size: 22px; }
</style>
