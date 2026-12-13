<script lang="ts" module>
  import type { DashboardItem } from '@aelytud/kronos-ui';

  /** One card on a dashboard tab. `kind` picks the renderer, `config` its target. */
  export interface HomeCardItem extends DashboardItem {
    kind: string;
    title: string;
    config: Record<string, unknown>;
  }

  /** Older layouts saved by v0.2 used these names. */
  export const KIND_ALIASES: Record<string, string> = {
    quick_scenes: 'scenes',
    climate_dial: 'climate',
    recent_activity: 'activity',
    favorite_controls: 'controls',
    active_sensors: 'sensors',
    summary_metrics: 'summary',
    'energy-flow': 'energy_flow',
    'sensor-graph': 'sensor_graph'
  };
</script>

<script lang="ts">
  /*
   * Every card is built from the same tiles the wall display uses: big rounded surfaces,
   * one tap per action, a room opens into a full sheet. The same card renders in the app
   * and on the display; only the surrounding colours and sizes differ.
   */
  import { Icon, Switch, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import EnergyFlow from './EnergyFlow.svelte';
  import TrendChart from './TrendChart.svelte';
  import { api } from '$lib/api/client.js';
  import { entityIcon, isControllable, isOn, stateText, stateTone } from '$lib/entity.js';
  import {
    activateScene,
    getAreas,
    getAutomations,
    getEnergy,
    getEntities,
    getRuns,
    getScenes,
    toggleAutomation,
    triggerAutomation
  } from '$lib/state/home.svelte.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { AreaItem } from '$lib/types/homemanager.js';
  import { flip, flipRoomLights, roomFacts, run } from '$lib/tiles/actions.js';
  import DeviceTile from '$lib/tiles/DeviceTile.svelte';
  import RoomSheet from '$lib/tiles/RoomSheet.svelte';
  import RoomTile from '$lib/tiles/RoomTile.svelte';
  import TempStepper from '$lib/tiles/TempStepper.svelte';

  interface Props {
    card: HomeCardItem;
    h: number;
  }
  let { card, h }: Props = $props();

  const kind = $derived(KIND_ALIASES[card.kind] ?? card.kind);
  const entities = $derived(getEntities());
  const areas = $derived(getAreas());
  // A climate card without a chosen device shows the first thermostat in the home.
  const target = $derived(
    entities.find((e) => e.id === card.config.entityId) ?? (kind === 'climate' && !card.config.entityId ? (entities.find((e) => e.domain === 'climate') ?? null) : null)
  );
  const area = $derived(areas.find((a) => a.id === card.config.areaId) ?? null);
  const facts = $derived(area ? roomFacts(area.id) : null);

  let sheet = $state<AreaItem | null>(null);
  let now = $state(new Date());
  $effect(() => {
    if (kind !== 'clock') return;
    const t = setInterval(() => (now = new Date()), 10_000);
    return () => clearInterval(t);
  });

  // History for sensor graphs.
  let history = $state<{ labels: string[]; values: number[] }>({ labels: [], values: [] });
  $effect(() => {
    if (kind !== 'sensor_graph' || !card.config.entityId) return;
    const id = String(card.config.entityId);
    void api
      .get<{ points: { recordedAt: string; numericValue?: number | null }[] }>(`/api/v1/entities/${encodeURIComponent(id)}/history?range=24h`)
      .then((r) => (history = { labels: r.points.map((p) => p.recordedAt.slice(11, 16)), values: r.points.map((p) => p.numericValue ?? 0) }))
      .catch(() => (history = { labels: [], values: [] }));
  });

  const alerts = $derived(
    entities
      .filter(
        (e) =>
          (e.domain === 'lock' && e.state !== 'locked') ||
          (e.domain === 'binary_sensor' && String(e.attributes.device_class ?? '').includes('door') && e.state === 'on') ||
          (e.unit === 'ppm' && (e.numericValue ?? 0) >= 1000) ||
          (e.unit === '%' && /battery/i.test(e.name) && (e.numericValue ?? 100) < 15)
      )
      .map((e) => ({
        e,
        text: e.domain === 'lock' ? `${e.name} is unlocked` : e.unit === 'ppm' ? `${e.name}: open a window` : e.unit === '%' ? `${e.name} battery low` : `${e.name} is open`
      }))
  );

  async function scene(id: string): Promise<void> {
    try {
      await activateScene(id);
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    }
  }

  const items = $derived(
    kind === 'controls' ? entities.filter(isControllable) : kind === 'sensors' ? entities.filter((e) => !isControllable(e) && e.domain !== 'climate') : []
  );
</script>

{#snippet head(title: string, aside?: string, href?: string)}
  <header class="hc-head">
    {#if href}<a href={href} class="hc-title">{title}<Icon name="chevron-right" size={14} /></a>{:else}<span class="hc-title">{title}</span>{/if}
    {#if aside}<span class="hc-aside">{aside}</span>{/if}
  </header>
{/snippet}

{#if kind === 'entity' && target}
  <DeviceTile entity={target} showArea fill />
{:else if kind === 'area' && area && facts}
  <section class="hc" class:is-lit={facts.lit.length > 0}>
    <header class="hc-head">
      <button type="button" class="hc-title is-btn" onclick={() => (sheet = area)}>{card.title || area.name}<Icon name="chevron-right" size={14} /></button>
      <span class="hc-aside">{[facts.temp ? stateText(facts.temp) : null, facts.humidity ? stateText(facts.humidity) : null].filter(Boolean).join(' · ')}</span>
      {#if facts.lights.length}
        <button type="button" class="hc-round" aria-label={facts.lit.length ? `Turn off lights in ${area.name}` : `Turn on lights in ${area.name}`} aria-pressed={facts.lit.length > 0} onclick={() => flipRoomLights(area.id)}><Icon name="lightbulb" size={18} /></button>
      {/if}
    </header>
    <div class="hc-mini">
      {#each entities.filter((e) => e.areaId === area.id && e !== facts.temp && e !== facts.humidity) as e (e.id)}
        {@const on = isOn(e)}
        {#if isControllable(e)}
          <button type="button" class="hc-chip" class:is-on={on} aria-pressed={on} style:--hue={typeof e.attributes.hue === 'number' ? e.attributes.hue : null} onclick={() => flip(e)}>
            <span class="hc-chip-ic"><Icon name={entityIcon(e)} size={18} /></span>
            <span class="hc-chip-t"><strong>{e.name}</strong><em>{stateText(e)}</em></span>
          </button>
        {:else}
          <div class="hc-chip is-read" class:is-warn={stateTone(e) === 'warning'}>
            <span class="hc-chip-ic"><Icon name={entityIcon(e)} size={18} /></span>
            <span class="hc-chip-t"><strong>{e.name}</strong><em>{stateText(e)}</em></span>
          </div>
        {/if}
      {:else}
        <p class="hc-empty">No devices in this room yet.</p>
      {/each}
    </div>
  </section>
{:else if kind === 'climate' && target}
  <section class="hc">
    {@render head(card.title || target.name, String(target.attributes.action ?? target.state))}
    <div class="hc-climate">
      <p class="hc-now">Now <strong>{target.numericValue?.toFixed(1) ?? '–'}°</strong></p>
      <TempStepper entity={target} size={Math.max(48, Math.min(72, h * 11))} />
    </div>
  </section>
{:else if kind === 'energy_flow'}
  {@const energy = getEnergy()}
  <section class="hc">
    {@render head(card.title, energy ? `${(energy.flow.homeW / 1000).toFixed(2)} kW now` : undefined, '/energy')}
    {#if energy}<div class="hc-grow"><EnergyFlow flow={energy.flow} compact={h < 5} /></div>{:else}<p class="hc-empty">No energy data.</p>{/if}
  </section>
{:else if kind === 'scenes'}
  <section class="hc is-plain">
    <div class="hc-scenes">
      {#each getScenes() as s (s.id)}
        <button type="button" class="hc-scene" disabled={!session.can('scenes.activate') && !session.can('devices.control')} onclick={() => void scene(s.id)}>{s.name}</button>
      {/each}
    </div>
  </section>
{:else if kind === 'rooms'}
  <section class="hc is-plain">
    <div class="hc-rooms">
      {#each areas as a (a.id)}<RoomTile area={a} onopen={(x) => (sheet = x)} />{/each}
    </div>
  </section>
{:else if kind === 'clock'}
  <section class="hc is-plain hc-clock">
    <span class="hc-time">{now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</span>
    <span class="hc-date">{now.toLocaleDateString([], { weekday: 'long', day: 'numeric', month: 'long' })}{(() => { const o = entities.find((e) => e.id.includes('outside') && e.unit === '°C'); return o ? ` · ${o.numericValue?.toFixed(0)}° outside` : ''; })()}</span>
  </section>
{:else if kind === 'alerts'}
  <section class="hc">
    {@render head(card.title || 'Needs attention', alerts.length ? `${alerts.length}` : undefined)}
    {#if alerts.length}
      <ul class="hc-alerts">
        {#each alerts as a (a.e.id)}
          <li>
            <span class="hc-alert-ic"><Icon name={entityIcon(a.e)} size={18} /></span>
            <span>{a.text}</span>
            {#if a.e.domain === 'lock'}<button type="button" class="hc-small" onclick={() => void run(a.e, 'lock')}>Lock</button>{/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p class="hc-calm"><Icon name="check-circle" size={20} />All doors closed and locked. Nothing needs you.</p>
    {/if}
  </section>
{:else if kind === 'sensor_graph' && target}
  <section class="hc">
    {@render head(card.title || target.name, stateText(target))}
    {#if history.values.length}
      <div class="hc-grow"><TrendChart label={card.title} values={history.values} labels={history.labels} unit={target.unit ?? ''} threshold={target.id.includes('co2') ? 1000 : undefined} /></div>
    {:else}
      <p class="hc-empty">Loading history…</p>
    {/if}
  </section>
{:else if kind === 'automations'}
  <section class="hc">
    {@render head(card.title, undefined, '/automations')}
    <ul class="hc-list">
      {#each getAutomations() as a (a.id)}
        <li>
          <span class="hc-list-name">{a.name}</span>
          <button type="button" class="hc-small" disabled={!session.can('automations.trigger')} onclick={() => void triggerAutomation(a.id)}>Run</button>
          <Switch label={a.name} hideLabel checked={a.enabled} disabled={!session.can('automations.manage')} onchange={(on) => void toggleAutomation(a.id, on)} />
        </li>
      {/each}
    </ul>
  </section>
{:else if kind === 'activity'}
  <section class="hc">
    {@render head(card.title, undefined, '/logs')}
    <ul class="hc-list">
      {#each getRuns().slice(0, 8) as r (r.id)}
        <li>
          <span class="hc-list-time">{new Date(r.executedAt).toTimeString().slice(0, 5)}</span>
          <span class="hc-list-name">{r.automationName}<em>{r.detail}</em></span>
          {#if r.status === 'failed'}<span class="hc-bad">failed</span>{/if}
        </li>
      {/each}
    </ul>
  </section>
{:else if kind === 'controls' || kind === 'sensors'}
  <section class="hc">
    {@render head(card.title)}
    <div class="hc-tiles">
      {#each items.slice(0, 12) as e (e.id)}<DeviceTile entity={e} showArea />{/each}
    </div>
  </section>
{:else if kind === 'summary'}
  <section class="hc">
    {@render head(card.title)}
    <p class="hc-big">{entities.filter((e) => e.domain === 'light' && e.state === 'on').length} lights on</p>
  </section>
{:else}
  <section class="hc">
    {@render head(card.title)}
    <p class="hc-empty">{target === null && card.config.entityId ? `The device ${card.config.entityId} is gone. Remove this card or pick another.` : `This card type (“${card.kind}”) is not known.`}</p>
  </section>
{/if}

{#if sheet}<RoomSheet area={sheet} onclose={() => (sheet = null)} />{/if}

<style>
  .hc { display: flex; flex-direction: column; gap: 14px; height: 100%; min-height: 0; padding: 16px 18px 18px; border-radius: var(--tile-radius, 20px); background: var(--tile-bg, var(--bg-100)); color: var(--ink); overflow: hidden; transition: background-color 220ms ease; }
  .hc.is-plain { padding: 0; background: none; overflow: visible; }
  .hc-head { display: flex; align-items: center; gap: 10px; min-height: 32px; }
  .hc-title { display: inline-flex; align-items: center; gap: 4px; padding: 0; border: 0; background: none; color: var(--ink); font: inherit; font-size: var(--tile-name, 16px); font-weight: 600; text-decoration: none; cursor: pointer; }
  span.hc-title { cursor: default; }
  .hc-title :global(svg) { color: var(--ink-subtle); }
  .hc-title:hover :global(svg) { color: var(--ink); }
  .hc-title:focus-visible, .hc-round:focus-visible, .hc-chip:focus-visible, .hc-scene:focus-visible, .hc-small:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .hc-aside { margin-left: auto; font-size: 14px; color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .hc-round { display: grid; place-items: center; flex: none; width: 38px; height: 38px; border: 0; border-radius: 50%; background: var(--tile-well, var(--bg-200)); color: var(--ink-muted); cursor: pointer; }
  .hc-aside + .hc-round { margin-left: 0; }
  .hc-head > .hc-round:nth-child(2) { margin-left: auto; }
  .hc.is-lit .hc-round { background: color-mix(in srgb, var(--warning) 25%, transparent); color: color-mix(in srgb, var(--warning) 80%, var(--ink)); }
  .hc-grow { flex: 1; min-height: 0; display: flex; flex-direction: column; justify-content: center; }
  .hc-grow > :global(*) { width: 100%; }
  .hc-empty { margin: 0; color: var(--ink-muted); font-size: 14px; }

  /* Room card: devices as small pills that switch on tap */
  .hc-mini { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 8px; overflow-y: auto; min-height: 0; }
  .hc-chip { display: flex; align-items: center; gap: 10px; min-height: 56px; padding: 8px 10px; border: 0; border-radius: 14px; background: var(--tile-well, var(--bg-200)); color: var(--ink); font: inherit; text-align: left; cursor: pointer; transition: background-color 160ms ease; }
  .hc-chip.is-read { cursor: default; background: none; box-shadow: inset 0 0 0 1px var(--line); }
  .hc-chip.is-on { background: color-mix(in srgb, hsl(var(--hue, 38) 90% 55%) 18%, var(--tile-bg, var(--bg-100))); }
  .hc-chip-ic { display: grid; place-items: center; flex: none; width: 34px; height: 34px; border-radius: 50%; background: var(--tile-bg, var(--bg-100)); color: var(--ink-muted); }
  .hc-chip.is-on .hc-chip-ic { color: hsl(var(--hue, 38) 85% 45%); }
  .hc-chip.is-warn .hc-chip-t em { color: var(--warning); }
  .hc-chip-t { display: flex; flex-direction: column; min-width: 0; }
  .hc-chip-t strong { font-size: 14px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hc-chip-t em { font-style: normal; font-size: 12px; color: var(--ink-muted); }

  .hc-climate { display: flex; flex-direction: column; justify-content: center; gap: 16px; flex: 1; }
  .hc-now { margin: 0; font-size: 14px; color: var(--ink-muted); }
  .hc-now strong { color: var(--ink); font-weight: 600; }

  .hc-scenes { display: grid; grid-template-columns: repeat(auto-fit, minmax(110px, 1fr)); grid-auto-rows: 1fr; gap: 12px; height: 100%; }
  .hc-scene { min-height: 64px; border: 0; border-radius: var(--tile-radius, 20px); background: var(--tile-bg, var(--bg-100)); color: var(--ink); font: inherit; font-size: var(--tile-name, 16px); font-weight: 500; cursor: pointer; transition: background-color 120ms ease, transform 120ms ease; }
  .hc-scene:hover { background: var(--tile-well, var(--bg-200)); }
  .hc-scene:active { transform: scale(0.98); }
  .hc-scene:disabled { opacity: 0.5; cursor: not-allowed; }

  .hc-rooms { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); grid-auto-rows: minmax(140px, 1fr); gap: 12px; height: 100%; }

  .hc-clock { justify-content: center; gap: 6px; }
  .hc-time { font-size: var(--clock-size, 76px); font-weight: 200; line-height: 1; letter-spacing: -0.045em; font-variant-numeric: tabular-nums; }
  .hc-date { font-size: 17px; color: var(--ink-muted); }

  .hc-alerts { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; overflow-y: auto; }
  .hc-alerts li { display: flex; align-items: center; gap: 12px; padding: 8px 8px 8px 10px; border-radius: 14px; background: color-mix(in srgb, var(--warning) 14%, var(--tile-bg, var(--bg-100))); font-size: 15px; }
  .hc-alerts li > span:nth-child(2) { flex: 1; }
  .hc-alert-ic { display: grid; place-items: center; width: 34px; height: 34px; border-radius: 50%; background: color-mix(in srgb, var(--warning) 22%, transparent); color: var(--warning); }
  .hc-calm { display: flex; align-items: center; gap: 10px; margin: auto 0; color: var(--ink-muted); font-size: 15px; }
  .hc-calm :global(svg) { color: var(--success); }

  .hc-small { height: 34px; padding: 0 14px; border: 0; border-radius: 17px; background: var(--tile-well, var(--bg-200)); color: var(--ink); font: inherit; font-size: 13px; font-weight: 500; cursor: pointer; }
  .hc-alerts .hc-small { background: var(--ink); color: var(--bg-000); }
  .hc-small:disabled { opacity: 0.5; cursor: not-allowed; }

  .hc-list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; overflow-y: auto; min-height: 0; }
  .hc-list li { display: flex; align-items: center; gap: 10px; min-height: 48px; }
  .hc-list li + li { border-top: 1px solid var(--line); }
  .hc-list-name { display: flex; flex-direction: column; flex: 1; min-width: 0; font-size: 14px; font-weight: 500; }
  .hc-list-name em { font-style: normal; font-weight: 400; font-size: 12px; color: var(--ink-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hc-list-time { width: 44px; flex: none; font-size: 13px; color: var(--ink-subtle); font-variant-numeric: tabular-nums; }
  .hc-bad { font-size: 12px; color: var(--danger); }

  .hc-tiles { display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: 10px; overflow-y: auto; min-height: 0; --tile-bg: var(--tile-well, var(--bg-200)); --tile-well: var(--bg-100); }
  .hc-big { margin: 0; font-size: 28px; font-weight: 300; }
</style>
