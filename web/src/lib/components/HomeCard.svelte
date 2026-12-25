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
  import { Button, CodeEditor, Dialog, EnergyFlow, Icon, Switch, TempStepper } from '@aelytud/kronos-ui';
  import { getContext } from 'svelte';
  import CustomCard from './CustomCard.svelte';
  import EnergyChart from './EnergyChart.svelte';
  import BatteryCard from './cards/BatteryCard.svelte';
  import ConsumersCard from './cards/ConsumersCard.svelte';
  import GraphCard from './cards/GraphCard.svelte';
  import ListCard from './cards/ListCard.svelte';
  import { alertsOf } from '$lib/alerts.js';
  import { fullRows } from '$lib/dashboard.js';
  import { energyParts, watts } from '$lib/energy.js';
  import { entityCurrentTemp, entityTargetTemp, formatRunDetail, formatRunStatus, isControllable, isRunError } from '$lib/entity.js';
  import {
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
  import { roomFacts, run } from '$lib/tiles/actions.js';
  import DeviceTile from '$lib/tiles/DeviceTile.svelte';
  import RoomSheet from '$lib/tiles/RoomSheet.svelte';
  import RoomTile from '$lib/tiles/RoomTile.svelte';
  import SceneButton from '$lib/tiles/SceneButton.svelte';

  interface Props {
    card: HomeCardItem;
    h: number;
  }
  let { card, h }: Props = $props();

  let flowH = $state(0);
  const kind = $derived(KIND_ALIASES[card.kind] ?? card.kind);
  const entities = $derived(getEntities());
  const areas = $derived(getAreas());
  // A climate card without a chosen device shows the first thermostat in the home.
  const target = $derived(
    entities.find((e) => e.id === card.config.entityId) ?? (kind === 'climate' && !card.config.entityId ? (entities.find((e) => e.domain === 'climate') ?? null) : null)
  );
  const area = $derived(areas.find((a) => a.id === card.config.areaId) ?? null);

  let sheet = $state<AreaItem | null>(null);
  let now = $state(new Date());
  $effect(() => {
    if (kind !== 'clock') return;
    const t = setInterval(() => (now = new Date()), 10_000);
    return () => clearInterval(t);
  });

  const alerts = $derived(kind === 'alerts' ? alertsOf(entities) : []);
  const ALERT = 40;
  let alertH = $state(0);
  let alertW = $state(0);
  // Wide cards put them side by side; the last place says how many are left.
  const alertCols = $derived(Math.max(1, Math.floor(alertW / 300)));
  const alertPlaces = $derived(alertCols * Math.max(1, Math.floor((alertH + 1) / ALERT)));
  const alertShown = $derived(alerts.slice(0, alerts.length <= alertPlaces ? alertPlaces : Math.max(1, alertPlaces - 1)));

  /** The devices of a card that shows several; ones that are gone are left out. */
  const many = $derived.by(() => {
    const ids = Array.isArray(card.config.entityIds) ? card.config.entityIds : card.config.entityId ? [card.config.entityId] : [];
    return ids.flatMap((id) => entities.find((e) => e.id === id) ?? []);
  });
  /** Rooms in the chosen order; a room added later goes to the end. */
  const rooms = $derived.by(() => {
    const ids = Array.isArray(card.config.areaIds) ? (card.config.areaIds as string[]) : [];
    if (!ids.length) return areas;
    const chosen = ids.flatMap((id) => areas.find((a) => a.id === id) ?? []);
    return chosen.length ? chosen : areas;
  });
  const facts = $derived(area ? roomFacts(area.id) : null);
  const outside = $derived(entities.find((e) => e.unit === '°C' && e.domain === 'sensor' && /outside|outdoor|garden|garten|balkon|balcony|terra|außen|weather/i.test(`${e.id} ${e.name}`)));

  const items = $derived(
    kind === 'controls' ? entities.filter(isControllable) : kind === 'sensors' ? entities.filter((e) => !isControllable(e) && e.domain !== 'climate') : []
  );

  // Cards never scroll: lists show as many whole rows as fit, scenes as many buttons as fit,
  // and a "+ N more" link says what is left.
  let listH = $state(0);
  let sceneW = $state(0);
  let sceneH = $state(0);
  const ROW = 40;
  const fitRows = (n: number) => Math.max(1, Math.min(n, Math.floor((listH + 1) / ROW) || n));
  let roomW = $state(0);
  let roomH = $state(0);
  /** Columns and rows for n tiles in w × h: the split whose tiles come closest to a good shape. */
  function fitGrid(n: number, w: number, h: number, minW: number, minH: number, gap = 12) {
    if (!w || !h || !n) return { cols: Math.max(1, Math.min(n, 4)), rows: 1, shown: n };
    const maxRows = Math.max(1, Math.floor((h + gap) / (minH + gap)));
    const maxCols = Math.max(1, Math.floor((w + gap) / (minW + gap)));
    let best = { cols: maxCols, rows: maxRows, shown: Math.min(n, maxCols * maxRows) };
    let off = Infinity;
    for (let cols = 1; cols <= Math.min(n, maxCols); cols++) {
      const rows = Math.ceil(n / cols);
      if (rows > maxRows) continue;
      const shape = (w - gap * (cols - 1)) / cols / ((h - gap * (rows - 1)) / rows);
      const score = Math.abs(Math.log(shape / 1.6)) + (n % cols ? 0.15 : 0);
      if (score < off) {
        off = score;
        best = { cols, rows, shown: n };
      }
    }
    return best;
  }
  const roomGrid = $derived(fitGrid(rooms.length, roomW, roomH, 130, 96));
  const roomRows = $derived(fullRows(roomGrid.shown, roomGrid.cols));
  const autoAll = $derived(getAutomations());
  const autoShown = $derived(fitRows(autoAll.length) < autoAll.length ? fitRows(autoAll.length) - 1 : autoAll.length);
  const sceneGrid = $derived.by(() => {
    const n = getScenes().length;
    if (!sceneW || !sceneH || !n) return { cols: Math.max(1, n), rows: 1, shown: n };
    const rows = Math.max(1, Math.floor((sceneH + 12) / (52 + 12)));
    const maxCols = Math.max(1, Math.floor((sceneW + 12) / (132 + 12)));
    // Fewest rows that hold everything, else fill what fits.
    const needRows = Math.min(rows, Math.ceil(n / maxCols));
    const cols = Math.min(maxCols, Math.ceil(n / needRows));
    return { cols, rows: needRows, shown: Math.min(n, cols * needRows) };
  });
  const sceneRows = $derived(fullRows(sceneGrid.shown, sceneGrid.cols));

  // Custom cards: edit the code in place; the page saves the dashboard when you press Save.
  const dash = getContext<{ save: () => Promise<void> } | undefined>('hm-dashboard');
  let codeOpen = $state(false);
  let draft = $state('');
  function editCode(): void {
    draft = String(card.config.code ?? '');
    codeOpen = true;
  }
  async function saveCode(): Promise<void> {
    card.config = { ...card.config, code: draft };
    codeOpen = false;
    await dash?.save();
  }
</script>

{#snippet head(title: string, aside?: string, href?: string)}
  <header class="hc-head">
    {#if href}<a href={href} class="hc-title">{title}<Icon name="chevron-right" size={14} /></a>{:else}<span class="hc-title">{title}</span>{/if}
    {#if aside}<span class="hc-aside">{aside}</span>{/if}
  </header>
{/snippet}

{#snippet empty(title: string, text: string, href?: string, action?: string)}
  <div class="hc-blank">
    <strong>{title}</strong>
    <span>{text}</span>
    {#if href && action}<a {href}>{action}<Icon name="chevron-right" size={13} /></a>{/if}
  </div>
{/snippet}

{#if kind === 'custom'}
  <section class="hc">
    <header class="hc-head">
      <span class="hc-title">{card.title}</span>
      {#if dash}<button type="button" class="hc-code" aria-label="Edit code of {card.title}" onclick={editCode}><Icon name="pencil" size={14} /></button>{/if}
    </header>
    <div class="hc-grow hc-custom"><CustomCard code={String(card.config.code ?? '')} title={card.title} /></div>
  </section>
  <Dialog bind:open={codeOpen} title="Edit {card.title}" description="One file: HTML with &lt;style&gt; and &lt;script&gt;. It runs in a sandbox; homemanager.on(cb) gives live device states, homemanager.call(id, action) sends commands." maxWidth="1100px">
    <div class="hc-code-edit">
      <CodeEditor bind:value={draft} language="text" label="Code" height="440px" onsave={() => void saveCode()} />
      <div class="hc-code-prev"><span>Preview</span><div class="hc-code-frame"><CustomCard code={draft} title="Preview" /></div></div>
    </div>
    {#snippet footer()}
      <Button variant="ghost" onclick={() => (codeOpen = false)}>Cancel</Button>
      <Button variant="primary" onclick={() => void saveCode()}>Save</Button>
    {/snippet}
  </Dialog>
{:else if kind === 'entity'}
  {#if target}
    <DeviceTile entity={target} compact={h < 3 && target.domain === 'climate'} label={typeof card.config.label === 'string' ? card.config.label : undefined} showArea={!card.config.label} fill />
  {:else}
    <section class="hc">
      {@render head(card.title)}
      <p class="hc-empty">{card.config.entityId ? `The device ${card.config.entityId} is gone. Remove this card or pick another.` : 'Pick a device in Edit dashboard.'}</p>
    </section>
  {/if}
{:else if kind === 'area'}
  {#if area}
    <!-- A room is one tile: its devices are placed as their own cards, never listed inside. -->
    <RoomTile {area} onopen={(x) => (sheet = x)} />
  {:else}
    <section class="hc">
      {@render head(card.title)}
      <p class="hc-empty">Room not found. Remove this card or pick another.</p>
    </section>
  {/if}
{:else if kind === 'heading'}
  <header class="hc-section">
    {#if area}
      <button type="button" onclick={() => (sheet = area)}>{area.name}<Icon name="chevron-right" size={16} /></button>
      <span>{[facts?.temp ? `${facts.temp.numericValue?.toFixed(1)} °C` : '', facts?.humidity ? `${Math.round(facts.humidity.numericValue ?? 0)} %` : '', facts?.lights.length ? (facts.lit.length ? `${facts.lit.length} of ${facts.lights.length} lights on` : 'Lights off') : ''].filter(Boolean).join(', ')}</span>
    {:else}
      <h2>{card.title}</h2>
    {/if}
  </header>
{:else if kind === 'devices' || kind === 'readings' || kind === 'climate_list'}
  <ListCard title={card.title} entities={many} {kind} />
{:else if kind === 'battery'}
  {@const battery = getEnergy()?.flow.batteries.find((b) => b.deviceId === card.config.deviceId)}
  {#if battery}
    <BatteryCard title={card.title} {battery} />
  {:else}
    <section class="hc">
      {@render head(card.title)}
      <p class="hc-empty">{getEnergy() ? 'This battery is gone. Remove the card or pick another.' : ''}</p>
    </section>
  {/if}
{:else if kind === 'consumers'}
  <ConsumersCard title={card.title} />
{:else if kind === 'energy_history'}
  <section class="hc">
    {@render head(card.title, getEnergy()?.totals.homeKwh ? `${getEnergy()!.totals.homeKwh.toFixed(1)} kWh used` : undefined, '/energy')}
    {#if getEnergy()?.buckets.some((b) => b.homeKwh + b.solarKwh + b.gridImportKwh > 0)}
      <div class="hc-energy" bind:clientHeight={flowH} style:--ec-height="{Math.max(80, flowH - 62)}px"><EnergyChart buckets={getEnergy()!.buckets} /></div>
    {:else if getEnergy()}
      {@render empty('No energy measured yet', 'The first hour shows up here once it is over.')}
    {/if}
  </section>
{:else if kind === 'climate'}
  <section class="hc">
    {#if target}
      {@render head(card.title || target.name, String(target.attributes?.action ?? target.state))}
      <div class="hc-climate">
        <TempStepper target={entityTargetTemp(target) ?? 20} current={entityCurrentTemp(target)} size={Math.max(48, Math.min(72, h * 11))} onchange={(t) => target && void run(target, 'set_temperature', { temperature: t })} />
      </div>
    {:else}
      {@render head(card.title || 'Climate')}
      <p class="hc-empty">No thermostat paired yet.</p>
    {/if}
  </section>
{:else if kind === 'energy_flow'}
  {@const energy = getEnergy()}
  {@const metered = Boolean(energy?.flow.metered)}
  <section class="hc">
    {@render head(card.title, energy && metered ? `${watts(energy.flow.homeW)} now` : undefined, '/energy')}
    {#if energy && metered}
      <div class="hc-flow" bind:clientHeight={flowH}>
        <EnergyFlow {...energyParts(energy.flow, energy.byDevice, Math.max(2, Math.floor((flowH - 20) / 64)))} fit={Math.max(160, flowH)} />
      </div>
    {:else}
      {@render empty('No power meter yet', 'Connect a meter, a smart plug or your inverter and the flow shows up here.', '/energy', 'How to connect one')}
    {/if}
  </section>
{:else if kind === 'scenes'}
  {#if getScenes().length}
    <section class="hc is-plain">
      <div class="hc-scenes" bind:clientWidth={sceneW} bind:clientHeight={sceneH} style:grid-template-columns="repeat({sceneRows.tracks}, minmax(0, 1fr))" style:grid-template-rows="repeat({sceneGrid.rows}, minmax(0, 1fr))">
        {#each getScenes().slice(0, sceneGrid.shown) as s, i (s.id)}
          <div class="hc-scene" style:grid-column="span {sceneRows.span(i)}"><SceneButton scene={s} disabled={!session.can('automations.trigger')} /></div>
        {/each}
      </div>
    </section>
  {:else}
    <section class="hc">
      {@render head(card.title || 'Scenes')}
      {@render empty('No scenes yet', 'A scene sets several devices at once, like “Movie night”.', '/automations?tab=scenes', 'Create a scene')}
    </section>
  {/if}
{:else if kind === 'rooms'}
  {#if areas.length}
    <section class="hc is-plain">
      <div class="hc-rooms" bind:clientWidth={roomW} bind:clientHeight={roomH} style:grid-template-columns="repeat({roomRows.tracks}, minmax(0, 1fr))" style:grid-template-rows="repeat({roomGrid.rows}, minmax(0, 1fr))">
        {#each rooms.slice(0, roomGrid.shown) as a, i (a.id)}<div style:grid-column="span {roomRows.span(i)}"><RoomTile area={a} onopen={(x) => (sheet = x)} /></div>{/each}
      </div>
    </section>
  {:else}
    <section class="hc">
      {@render head(card.title || 'Rooms')}
      {@render empty('No rooms yet', 'Add your rooms, then put devices in them. Each room becomes a tile here.', '/settings', 'Add rooms')}
    </section>
  {/if}
{:else if kind === 'clock'}
  <section class="hc is-plain hc-clock">
    <span class="hc-time">{now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</span>
    <span class="hc-date">{now.toLocaleDateString([], { weekday: 'long', day: 'numeric', month: 'long' })}{outside?.numericValue != null ? `, ${outside.numericValue.toFixed(0)}° outside` : ''}</span>
  </section>
{:else if kind === 'alerts'}
  <section class="hc">
    {@render head(card.title || 'Needs attention', alerts.length ? `${alerts.length}` : undefined)}
    {#if alerts.length}
      <ul class="hc-alerts" bind:clientHeight={alertH} bind:clientWidth={alertW} style:grid-template-columns="repeat({alertCols}, minmax(0, 1fr))">
        {#each alertShown as a, i (a.entity.id)}
          <li class:is-urgent={a.urgent} class:is-lined={i >= alertCols}>
            <Icon name={a.icon} size={18} />
            <span>{a.text}</span>
            {#if a.detail}<em>{a.detail}</em>{/if}
            {#if a.entity.domain === 'lock'}<Button size="sm" variant="secondary" disabled={!session.can('devices.control')} onclick={() => void run(a.entity, 'lock')}>Lock</Button>{/if}
          </li>
        {/each}
        {#if alertShown.length < alerts.length && alertPlaces > 1}<li class="hc-more" class:is-lined={alertShown.length >= alertCols}><a href="/devices">{alerts.length - alertShown.length} more</a></li>{/if}
      </ul>
    {:else if entities.length === 0}
      {@render empty('Nothing to watch yet', 'Doors, locks, air quality and batteries show up here once devices are paired.')}
    {:else}
      <p class="hc-calm"><Icon name="check-circle" size={20} />{entities.some((e) => e.domain === 'lock') ? 'Everything is closed and locked.' : 'Nothing needs you right now.'}</p>
    {/if}
  </section>
{:else if kind === 'sensor_graph'}
  {#if many.length}
    <GraphCard title={card.title || many[0]!.name} entities={many} />
  {:else}
    <section class="hc">
      {@render head(card.title)}
      <p class="hc-empty">{card.config.entityId || card.config.entityIds ? 'This sensor is gone. Remove the card or pick another.' : 'Pick a sensor in Edit dashboard.'}</p>
    </section>
  {/if}
{:else if kind === 'automations'}
  <section class="hc">
    {@render head(card.title, undefined, '/automations')}
    {#if autoAll.length === 0}
      {@render empty('No automations yet', 'Let the home react on its own, for example lights on at sunset.', '/automations', 'Create one')}
    {/if}
    <ul class="hc-list" bind:clientHeight={listH} hidden={autoAll.length === 0}>
      {#each autoAll.slice(0, Math.max(1, autoShown)) as a (a.id)}
        <li>
          <span class="hc-list-name">{a.name}</span>
          <button type="button" class="hc-small" disabled={!session.can('automations.trigger')} onclick={() => void triggerAutomation(a.id)}>Run</button>
          <Switch label={a.name} hideLabel checked={a.enabled} disabled={!session.can('automations.trigger')} onchange={(on) => void toggleAutomation(a.id, on)} />
        </li>
      {/each}
      {#if autoShown < autoAll.length}<li class="hc-more"><a href="/automations">{autoAll.length - Math.max(1, autoShown)} more</a></li>{/if}
    </ul>
  </section>
{:else if kind === 'activity'}
  <section class="hc">
    {@render head(card.title, undefined, '/logs')}
    {#if getRuns().length === 0}
      {@render empty('Nothing has run yet', 'Automation runs and their results are listed here.')}
    {/if}
    <ul class="hc-list" bind:clientHeight={listH} hidden={getRuns().length === 0}>
      {#each getRuns().slice(0, fitRows(8)) as r (r.id)}
        <li>
          <span class="hc-list-time">{new Date(r.executedAt).toTimeString().slice(0, 5)}</span>
          <span class="hc-list-name">{r.automationName}<em>{formatRunDetail(r.detail)}</em></span>
          {#if isRunError(r.status)}<span class="hc-bad">{formatRunStatus(r.status)}</span>{/if}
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
  .hc-blank { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: var(--space-1); min-height: 0; padding: var(--space-2) var(--space-3); font-size: 14px; line-height: 20px; color: var(--ink-muted); text-align: center; text-wrap: balance; }
  .hc-blank strong { color: var(--ink); font-size: 15px; font-weight: 600; }
  .hc-blank a { display: inline-flex; align-items: center; gap: 2px; align-self: center; margin-top: var(--space-2); color: var(--ink); font-weight: 500; text-decoration: none; }
  .hc-blank a:hover { text-decoration: underline; text-underline-offset: 3px; }
  .hc-blank a:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; border-radius: 4px; }
  .hc-list[hidden] { display: none; }
  .hc { display: flex; flex-direction: column; gap: var(--space-3); height: 100%; min-height: 0; padding: var(--space-4) var(--space-5) var(--space-5); border-radius: var(--tile-radius, 20px); background: var(--tile-bg, var(--bg-100)); color: var(--ink); overflow: hidden; transition: background-color 220ms ease; }
  .hc.is-plain { padding: 0; background: none; overflow: visible; }
  .hc-head { display: flex; align-items: center; gap: var(--space-3); min-height: 24px; flex: none; }
  .hc-title { display: inline-flex; align-items: center; gap: var(--space-1); padding: 0; border: 0; background: none; color: var(--ink); font: inherit; font-size: var(--tile-name, 16px); font-weight: 600; text-decoration: none; cursor: pointer; }
  span.hc-title { cursor: default; }
  .hc-title :global(svg) { color: var(--ink-subtle); }
  .hc-title:hover :global(svg) { color: var(--ink); }
  .hc-title:focus-visible, .hc-small:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .hc-aside { margin-left: auto; font-size: 14px; color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .hc-custom { justify-content: stretch; }
  .hc-code { margin-left: auto; display: grid; place-items: center; width: 28px; height: 28px; border: 0; border-radius: 8px; background: none; color: var(--ink-muted); cursor: pointer; opacity: 0; transition: opacity 140ms ease, background-color 140ms ease; }
  .hc:hover .hc-code, .hc-code:focus-visible { opacity: 1; }
  .hc-code:hover { background: var(--bg-200); color: var(--ink); }
  .hc-code-edit { display: grid; grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr); gap: var(--space-4); }
  .hc-code-prev { display: flex; flex-direction: column; gap: var(--space-2); font-size: 13px; color: var(--ink-muted); }
  .hc-code-frame { display: flex; flex: 1; min-height: 240px; padding: var(--space-4); border-radius: 16px; background: var(--tile-bg, var(--bg-100)); box-shadow: inset 0 0 0 1px var(--line); }
  .hc-grow { flex: 1; min-height: 0; display: flex; flex-direction: column; justify-content: safe center; }
  .hc-grow > :global(*) { width: 100%; }
  .hc-empty { margin: 0; color: var(--ink-muted); font-size: 14px; }


  .hc-flow { flex: 1; min-height: 0; overflow: hidden; }
  .hc-climate :global(.u-tstep) { --btn-fit: clamp(40px, min(15cqi, 26cqh), 84px); --val-fit: clamp(26px, min(13cqi, 30cqh), 88px); }
  .hc-climate { container-type: size; min-height: 0; display: flex; flex-direction: column; justify-content: center; gap: var(--space-4); flex: 1; }

  .hc-scenes { display: grid; gap: var(--space-3); height: 100%; min-height: 0; overflow: hidden; }
  .hc-scene { container-type: size; min-width: 0; min-height: 0; }

  .hc-rooms { display: grid; gap: var(--space-3); height: 100%; min-height: 0; overflow: hidden; }
  .hc-rooms > :global(*) { min-width: 0; min-height: 0; }

  .hc-clock { container-type: size; justify-content: center; gap: var(--space-2); }
  .hc-time { font-size: clamp(22px, min(19cqi, 48cqh), 132px); font-weight: 300; line-height: 1; letter-spacing: -0.02em; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .hc-date { font-size: clamp(12px, min(4.6cqi, 12cqh), 18px); color: var(--ink-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

  .hc-alerts { display: grid; grid-auto-rows: 40px; align-content: start; column-gap: var(--space-6); list-style: none; flex: 1; margin: 0; padding: 0; overflow: hidden; min-height: 0; font-size: 14px; line-height: 20px; }
  .hc-alerts li { display: flex; align-items: center; gap: var(--space-3); height: 40px; box-sizing: border-box; }
  .hc-alerts li.is-lined { border-top: 1px solid var(--line); }
  .hc-alerts li > :global(svg) { flex: none; color: var(--warning); }
  .hc-alerts li.is-urgent, .hc-alerts li.is-urgent > :global(svg) { color: var(--danger); font-weight: 600; }
  .hc-alerts li > span { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .hc-alerts em { font-style: normal; color: var(--ink-muted); font-variant-numeric: tabular-nums; }

  .hc-section { display: flex; align-items: flex-end; justify-content: space-between; gap: var(--space-4); height: 100%; padding-bottom: var(--space-1); }
  .hc-section h2, .hc-section button { display: inline-flex; align-items: center; gap: var(--space-1); margin: 0; padding: 0; border: 0; background: none; color: var(--ink); font: inherit; font-size: 20px; line-height: 28px; font-weight: 600; }
  .hc-section button { cursor: pointer; }
  .hc-section button :global(svg) { color: var(--ink-subtle); }
  .hc-section button:hover :global(svg) { color: var(--ink); }
  .hc-section button:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; border-radius: 4px; }
  .hc-section span { font-size: 14px; line-height: 24px; color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .hc-energy { flex: 1; min-height: 0; overflow: hidden; }
  .hc-calm { display: flex; align-items: center; gap: var(--space-3); margin: auto 0; color: var(--ink-muted); font-size: 15px; }
  .hc-calm :global(svg) { color: var(--success); }

  .hc-small { height: 34px; padding: 0 var(--space-4); border: 0; border-radius: 17px; background: var(--tile-well, var(--bg-200)); color: var(--ink); font: inherit; font-size: 13px; font-weight: 500; cursor: pointer; }
  .hc-small:disabled { opacity: 0.5; cursor: not-allowed; }

  .hc-list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; flex: 1; overflow: hidden; min-height: 0; }
  .hc-list li { display: flex; align-items: center; gap: var(--space-3); flex: none; height: 40px; }
  .hc-more { font-size: 13px; }
  .hc-more a { color: var(--ink-muted); text-decoration: none; }
  .hc-more a:hover { color: var(--ink); }
  .hc-list li + li { border-top: 1px solid var(--line); }
  .hc-list-name { display: flex; flex-direction: column; flex: 1; min-width: 0; font-size: 14px; font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .hc-list-name em { font-style: normal; font-weight: 400; font-size: 12px; color: var(--ink-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hc-list-time { width: 44px; flex: none; font-size: 13px; color: var(--ink-subtle); font-variant-numeric: tabular-nums; }
  .hc-bad { font-size: 12px; color: var(--danger); }

  .hc-tiles { display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: var(--space-3); overflow: hidden; min-height: 0; grid-auto-rows: minmax(120px, 1fr); --tile-bg: transparent; --tile-well: color-mix(in srgb, var(--ink) 8%, transparent); }
  /* Inside a card a device needs no surface of its own. */
  .hc-tiles :global(.u-tile) { min-height: 0; padding: 0; }
  .hc-big { margin: 0; font-size: 28px; font-weight: 300; }
</style>
