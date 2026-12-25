<script lang="ts">
  import { setContext } from 'svelte';
  import { Button, ConfirmDialog, DashboardGrid, Dialog, Input, PageHeader, PageGround, PageLayout, Skeleton, Tabs, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { alertsOf } from '$lib/alerts.js';
  import { homeApi } from '$lib/api/homemanager.js';
  import CardDrawer from '$lib/components/CardDrawer.svelte';
  import DesignDialog from '$lib/components/DesignDialog.svelte';
  import HomeCard, { type HomeCardItem } from '$lib/components/HomeCard.svelte';
  import SetupGuide from '$lib/components/SetupGuide.svelte';
  import { forPhone, fromDto, newId, toDto } from '$lib/dashboard.js';
  import { watts } from '$lib/energy.js';
  import { hasPowerMeter } from '$lib/entity.js';
  import { roomFacts } from '$lib/tiles/actions.js';
  import { session } from '$lib/state/session.svelte.js';
  import {
    createDashboard,
    deleteDashboard,
    getAreas,
    getDashboard,
    getDevices,
    getDashboards,
    getEnergy,
    getEntities,
    getScenes,
    lastTab,
    refreshDashboards,
    refreshEnergy,
    rememberTab,
    resetDashboard,
    saveDashboard
  } from '$lib/state/home.svelte.js';
  import type { DashboardWidgetDto } from '$lib/types/homemanager.js';

  /*
   * Home: dashboards in tabs. Until somebody changes it, the first tab lays itself out from the
   * devices that are there. "Edit" turns on moving, resizing, adding and changing cards.
   */

  // --- Tabs ---------------------------------------------------------------------------------
  const tabs = $derived(getDashboards() ?? []);
  let tab = $state(page.url.searchParams.get('tab') ?? lastTab());
  $effect(() => {
    if (tabs.length && !tabs.some((t) => t.dashboardId === tab)) tab = 'home';
  });
  function openTab(id: string): void {
    if (editing) return;
    tab = id;
    rememberTab(id);
    void goto(id === 'home' ? '/' : `/?tab=${encodeURIComponent(id)}`, { replaceState: true, noScroll: true, keepFocus: true });
  }
  $effect(() => rememberTab(tab));

  let newTabOpen = $state(false);
  let newTabName = $state('');
  let renameOpen = $state(false);
  let renameValue = $state('');
  let deleteOpen = $state(false);

  async function addTab(): Promise<void> {
    const name = newTabName.trim();
    if (!name) return;
    try {
      const d = await createDashboard(name);
      newTabOpen = false;
      newTabName = '';
      openTab(d.dashboardId);
      queueMicrotask(() => {
        startEdit();
        openAdd();
      });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    }
  }
  async function renameTab(): Promise<void> {
    const name = renameValue.trim();
    if (!name) return;
    try {
      await saveDashboard(tab, cards.map(toDto), { title: name });
      renameOpen = false;
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    }
  }
  async function removeTab(): Promise<void> {
    const id = tab;
    try {
      editing = false;
      await deleteDashboard(id);
      openTab('home');
      pushToast({ title: 'Tab deleted' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      deleteOpen = false;
    }
  }

  const serverDash = $derived(getDashboard(tab));
  const entities = $derived(getEntities());
  const areas = $derived(getAreas());
  const energy = $derived(getEnergy());
  const canEdit = $derived(session.can('home.dashboard.edit'));

  let cards = $state<HomeCardItem[]>([]);
  let editing = $state(false);
  let dirty = $state(false);
  let saving = $state(false);
  let syncedAt: string | null = null;
  let before: HomeCardItem[] = [];
  /** Earlier steps of this edit, the last one on top. */
  let steps = $state.raw<HomeCardItem[][]>([]);
  let last: HomeCardItem[] = [];

  $effect(() => {
    const key = serverDash ? `${serverDash.dashboardId}@${serverDash.updatedAt}` : null;
    if (serverDash && key !== syncedAt && !editing) {
      cards = serverDash.widgets.map(fromDto);
      syncedAt = key;
    }
  });

  // Custom cards save their code straight away, whether or not the layout is being edited.
  setContext('hm-dashboard', {
    save: async () => {
      try {
        const saved = await saveDashboard(tab, cards.map(toDto));
        syncedAt = `${saved.dashboardId}@${saved.updatedAt}`;
        pushToast({ title: 'Card saved', tone: 'success' });
      } catch (err) {
        pushToast({ title: `Could not save: ${errorMessage(err)}`, tone: 'danger' });
      }
    }
  });

  function startEdit(): void {
    before = copy();
    last = before;
    steps = [];
    dirty = false;
    editing = true;
  }
  const copy = (): HomeCardItem[] => structuredClone($state.snapshot(cards)) as HomeCardItem[];
  function changed(): void {
    steps = [...steps.slice(-49), last];
    last = copy();
    dirty = true;
  }
  function undo(): void {
    const back = steps.at(-1);
    if (!editing || !back) return;
    steps = steps.slice(0, -1);
    cards = structuredClone(back);
    last = back;
    dirty = steps.length > 0;
  }
  function keys(e: KeyboardEvent): void {
    if (!editing || e.shiftKey || !(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== 'z') return;
    if (e.target instanceof Element && e.target.closest('input, textarea, [contenteditable], [role="dialog"]')) return;
    e.preventDefault();
    undo();
  }

  async function finishEdit(): Promise<void> {
    if (!dirty) {
      editing = false;
      return;
    }
    saving = true;
    try {
      const saved = await saveDashboard(tab, cards.map(toDto));
      syncedAt = `${saved.dashboardId}@${saved.updatedAt}`;
      editing = false;
      pushToast({ title: 'Dashboard saved', tone: 'success' });
    } catch (err) {
      pushToast({ title: `Could not save: ${errorMessage(err)}`, tone: 'danger' });
    } finally {
      saving = false;
    }
  }

  function cancelEdit(): void {
    cards = before;
    editing = false;
  }

  /** Puts cards on the server and offers the way back to what was there. */
  async function store(next: DashboardWidgetDto[] | null, said: string): Promise<void> {
    const id = tab;
    const old = serverDash;
    try {
      const saved = next ? await saveDashboard(id, next) : await resetDashboard(id);
      editing = false;
      if (tab === id) show(saved);
      pushToast({
        title: said,
        tone: 'success',
        actionLabel: 'Undo',
        onAction: () => {
          void (old?.automatic ? resetDashboard(id) : saveDashboard(id, old?.widgets ?? []))
            .then((r) => tab === id && show(r))
            .catch((err) => pushToast({ title: `Could not undo: ${errorMessage(err)}`, tone: 'danger' }));
        }
      });
    } catch (err) {
      pushToast({ title: `Could not save: ${errorMessage(err)}`, tone: 'danger' });
    }
  }
  function show(d: { dashboardId: string; updatedAt: string; widgets: DashboardWidgetDto[] }): void {
    cards = d.widgets.map(fromDto);
    syncedAt = `${d.dashboardId}@${d.updatedAt}`;
  }

  // An automatic page takes in what changes in the home.
  const inventory = $derived(`${getDevices().length} ${getAreas().length} ${getScenes().length}`);
  let laidOut = '';
  $effect(() => {
    const now = inventory;
    if (!serverDash) return;
    if (laidOut && laidOut !== now && serverDash.automatic && !editing) void refreshDashboards().catch(() => null);
    laidOut = now;
  });

  // ---------- Design for me ----------
  let designOpen = $state(false);
  function useDesign(next: HomeCardItem[], how: 'replace' | 'add'): void {
    const fresh = next.map((c) => ({ ...c, id: newId(c.kind) }));
    const all = how === 'add' ? [...cards, ...fresh] : fresh;
    if (editing) {
      cards = all;
      changed();
    } else {
      void store(all.map(toDto), how === 'add' ? `${fresh.length} ${fresh.length === 1 ? 'card' : 'cards'} added at the end` : 'New layout in use');
    }
    if (how === 'replace') window.scrollTo({ top: 0 });
  }

  // ---------- Devices that are not on the page yet ----------
  const SKIP_KEY = 'homemanager.home.skipped';
  let missing = $state.raw<{ devices: { id: string; name: string }[]; widgets: DashboardWidgetDto[] }>({ devices: [], widgets: [] });
  let skipped = $state<string[]>(typeof localStorage === 'undefined' ? [] : (JSON.parse(localStorage.getItem(SKIP_KEY) ?? '[]') as string[]));
  $effect(() => {
    void inventory;
    void serverDash?.updatedAt;
    const id = tab;
    if (!canEdit || !serverDash || serverDash.automatic || !serverDash.widgets.length || id !== 'home') {
      missing = { devices: [], widgets: [] };
      return;
    }
    void homeApi.missingDevices(id).then((r) => tab === id && (missing = r)).catch(() => null);
  });
  const newcomers = $derived(missing.devices.filter((d) => !skipped.includes(d.id)));
  function skip(): void {
    skipped = [...skipped, ...newcomers.map((d) => d.id)].slice(-500);
    localStorage.setItem(SKIP_KEY, JSON.stringify(skipped));
  }
  function addNewcomers(): void {
    const next = missing.widgets.map((w) => ({ ...w, id: newId(w.kind) }));
    void store([...cards.map(toDto), ...next], `${newcomers.length} ${newcomers.length === 1 ? 'device' : 'devices'} added at the end`);
  }

  // ---------- Add or change a card ----------
  let cardOpen = $state(false);
  let changing = $state.raw<HomeCardItem | null>(null);
  function openAdd(): void {
    changing = null;
    cardOpen = true;
  }
  function saveCard(c: { kind: string; title: string; config: Record<string, unknown>; w: number; h: number }): void {
    if (!editing) startEdit();
    if (changing) {
      const id = changing.id;
      cards = cards.map((x) => (x.id === id ? { ...x, title: c.title, config: c.config } : x));
    } else {
      cards = [...cards, fromDto({ id: newId(c.kind), kind: c.kind, title: c.title, span: c.w, config: { ...c.config, w: c.w, h: c.h } })];
      pushToast({ title: `${c.title} added at the end` });
    }
    changed();
  }

  /** A copy right behind the card, to change into a second one of its kind. */
  function duplicate(c: HomeCardItem): void {
    const at = cards.findIndex((x) => x.id === c.id);
    if (at < 0) return;
    const twin = { ...(structuredClone($state.snapshot(cards[at])) as HomeCardItem), id: newId(c.kind) };
    cards = [...cards.slice(0, at + 1), twin, ...cards.slice(at + 1)];
    changed();
  }

  // ---------- Header ----------
  const hour = new Date().getHours();
  const greeting = hour < 5 ? 'Good night' : hour < 12 ? 'Good morning' : hour < 18 ? 'Good afternoon' : 'Good evening';
  const name = $derived(session.user?.displayName ?? session.user?.username ?? '');

  const metered = $derived(hasPowerMeter(entities));

  // First-run guide: until devices are connected and placed in rooms, or until it is hidden.
  const GUIDE_KEY = 'homemanager.setupGuide.hidden';
  let guideHidden = $state(typeof localStorage !== 'undefined' && localStorage.getItem(GUIDE_KEY) === '1');
  const devices = $derived(getDevices());
  const setupDone = $derived(devices.length > 0 && areas.length > 0 && devices.every((d) => d.areaId));
  const showGuide = $derived(!guideHidden && !setupDone && getDashboards() !== null);
  function hideGuide(): void {
    guideHidden = true;
    localStorage.setItem(GUIDE_KEY, '1');
    pushToast({ title: 'Guide hidden', description: 'Rooms are in Settings, connections in Integrations.' });
  }
  const lightsOn = $derived(entities.filter((e) => e.domain === 'light' && e.state === 'on'));
  const alerts = $derived(alertsOf(entities).filter((a) => a.entity.domain !== 'sensor'));
  /** The middle of all rooms; one sensor in the sun or outside does not tell much. */
  const inside = $derived.by(() => {
    const temps = areas
      .filter((a) => !/garden|outside|balcony|terrace|yard|garten|balkon|terrasse/i.test(`${a.id} ${a.name}`))
      .flatMap((a) => roomFacts(a.id).temp?.numericValue ?? [])
      .sort((a, b) => a - b);
    return temps.length ? temps[Math.floor(temps.length / 2)]! : null;
  });
  let gridW = $state(0);
  const stacked = $derived(gridW > 0 && gridW < 720 && !editing);
  const phone = $derived(forPhone(cards, { rooms: areas.length, scenes: getScenes().length }));

  $effect(() => {
    if (!session.can('energy.read')) return;
    const t = setInterval(() => {
      if (!document.hidden) void refreshEnergy().catch(() => null);
    }, 30_000);
    return () => clearInterval(t);
  });

  const chips = $derived(
    [
      entities.some((e) => e.domain === 'light')
        ? { text: lightsOn.length ? `${lightsOn.length} ${lightsOn.length === 1 ? 'light' : 'lights'} on` : 'All lights off', href: '/devices?domain=light', warn: false }
        : null,
      ...alerts.slice(0, 2).map((a) => ({ text: a.text, href: `/devices?device=${encodeURIComponent(a.entity.deviceId)}`, warn: true })),
      alerts.length > 2 ? { text: `${alerts.length - 2} more`, href: '/devices', warn: true } : null,
      inside !== null ? { text: `${inside.toFixed(1)} °C inside`, href: '/devices?domain=climate', warn: false } : null,
      energy && metered ? { text: `${watts(energy.flow.homeW)} now`, href: '/energy', warn: false } : null,
      energy && metered && energy.flow.solarW > 5 ? { text: `${watts(energy.flow.solarW)} solar`, href: '/energy', warn: false } : null
    ].filter((c) => c !== null)
  );
</script>

<svelte:window onkeydown={keys} />

<PageGround variant="constellation" strength={0.32}>
<PageLayout>
  {#snippet header()}
    <PageHeader
      breadcrumbs={[{ label: 'Home' }]}
      title={`${greeting}${name ? `, ${name}` : ''}`}
    >
      {#snippet actions()}
        {#if canEdit}
          {#if editing}
            {#if tab !== 'home'}
              <Button variant="ghost" onclick={() => { renameValue = serverDash?.title ?? ''; renameOpen = true; }}>Rename tab</Button>
              <Button variant="ghost" onclick={() => (deleteOpen = true)}>Delete tab</Button>
            {/if}
            <Button variant="ghost" onclick={() => void store(null, tab === 'home' ? 'Home arranges itself again' : 'Tab emptied')}>{tab === 'home' ? 'Arrange automatically' : 'Empty tab'}</Button>
            <Button variant="ghost" onclick={cancelEdit}>Cancel</Button>
            <Button variant="ghost" icon="undo" disabled={!steps.length} onclick={undo}>Undo</Button>
            <Button variant="ghost" onclick={() => (designOpen = true)}>Design for me</Button>
            <Button variant="secondary" icon="plus" onclick={openAdd}>Add card</Button>
            <Button variant="primary" loading={saving} onclick={() => void finishEdit()}>Done</Button>
          {:else}
            <Button variant="ghost" icon="monitor" href={`/display?tab=${encodeURIComponent(tab)}`}>Show on display</Button>
            <Button variant="ghost" onclick={() => (designOpen = true)}>Design for me</Button>
            <Button variant="secondary" icon="pencil" onclick={startEdit}>Edit dashboard</Button>
          {/if}
        {/if}
      {/snippet}
    </PageHeader>
  {/snippet}

  <div class="home-tabbar">
    <Tabs
      items={tabs.map((t) => ({ value: t.dashboardId, label: t.title }))}
      value={tab}
      onchange={(v) => openTab(v)}
    />
    {#if canEdit && !editing}
      <Button size="sm" variant="ghost" icon="plus" onclick={() => (newTabOpen = true)}>New tab</Button>
    {/if}
  </div>

  {#if showGuide && !editing}
    <SetupGuide onhide={hideGuide} />
  {/if}

  <nav class="home-chips" aria-label="At a glance">
    {#each chips as c (c.text)}
      <a class="home-chip" class:is-warn={c.warn} href={c.href}>{c.text}</a>
    {/each}
  </nav>

  {#if editing}
    {#if serverDash?.automatic && !dirty}<p class="home-hint">This page arranges itself and takes in new devices. Once you change it, it stays as you leave it.</p>{/if}
    <p class="home-hint">Drag cards to move them, drag the corner to resize. With the keyboard: Tab to a card, arrows move, Shift + arrows resize, D copies, Delete removes.</p>
  {/if}

  {#if newcomers.length && !editing}
    <div class="home-new" role="status">
      <p>{newcomers.length === 1 ? `${newcomers[0]!.name} is new and not on Home yet.` : `${newcomers.length} new devices are not on Home yet: ${newcomers.slice(0, 3).map((d) => d.name).join(', ')}${newcomers.length > 3 ? ' and more' : ''}.`}</p>
      <Button size="sm" variant="secondary" onclick={addNewcomers}>{newcomers.length === 1 ? 'Add it' : 'Add them'}</Button>
      {#if newcomers.length > 6}<Button size="sm" variant="ghost" onclick={() => (designOpen = true)}>Design for me</Button>{/if}
      <Button size="sm" variant="ghost" onclick={skip}>Not now</Button>
    </div>
  {/if}

  <div bind:clientWidth={gridW}>
  {#if !serverDash}
    <div class="home-skel" aria-hidden="true">
      {#each [12, 3, 3, 3, 3, 6, 6] as w, i (i)}<div style:grid-column="span {w}"><Skeleton shape="block" height={w === 12 ? 56 : w === 3 ? 128 : 272} /></div>{/each}
    </div>
  {:else}
  <DashboardGrid
    bind:items={() => (stacked ? phone : cards), (v) => { if (!stacked) cards = v; }}
    {editing}
    columns={12}
    rowHeight={56}
    name={(c) => c.title}
    onchange={changed}
    onduplicate={duplicate}
    onremove={() => undefined}
    onedit={(c) => { changing = c; cardOpen = true; }}
  >
    {#snippet item(card, s)}
      <HomeCard {card} h={s.h} />
    {/snippet}
  </DashboardGrid>
  {/if}
  </div>

  {#if cards.length === 0 && serverDash}
    <div class="home-empty">
      <p><strong>{serverDash.title} is empty.</strong> Put rooms, scenes, a clock or single devices on it.</p>
      {#if canEdit}<Button variant="primary" icon="plus" onclick={() => { if (!editing) startEdit(); openAdd(); }}>Add a card</Button><Button variant="secondary" onclick={() => (designOpen = true)}>Design for me</Button>{/if}
    </div>
  {/if}
</PageLayout>
</PageGround>

<CardDrawer bind:open={cardOpen} card={changing} onsave={saveCard} />
<DesignDialog bind:open={designOpen} {tab} title={serverDash?.title ?? 'Home'} onuse={useDesign} />

<Dialog bind:open={newTabOpen} title="New tab" description="A tab is its own dashboard, for example one per floor or one for the hallway tablet." maxWidth="440px">
  <form id="new-tab" onsubmit={(e) => { e.preventDefault(); void addTab(); }}>
    <Input label="Name" placeholder="Upstairs" bind:value={newTabName} />
  </form>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (newTabOpen = false)}>Cancel</Button>
    <Button variant="primary" type="submit" form="new-tab" disabled={!newTabName.trim()}>Create tab</Button>
  {/snippet}
</Dialog>

<Dialog bind:open={renameOpen} title="Rename tab" maxWidth="440px">
  <form id="rename-tab" onsubmit={(e) => { e.preventDefault(); void renameTab(); }}>
    <Input label="Name" bind:value={renameValue} />
  </form>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (renameOpen = false)}>Cancel</Button>
    <Button variant="primary" type="submit" form="rename-tab" disabled={!renameValue.trim()}>Rename</Button>
  {/snippet}
</Dialog>

<ConfirmDialog
  open={deleteOpen}
  title={`Delete “${serverDash?.title ?? ''}”?`}
  description="The tab and its cards go away. Devices and rooms stay as they are."
  confirmLabel="Delete tab"
  tone="danger"
  onclose={() => (deleteOpen = false)}
  onconfirm={() => void removeTab()}
/>

<style>
  .home-tabbar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-3); }
  /* At a glance: a line of plain links, warnings in colour; no capsules. */
  .home-chips { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-1) 0; font-size: 14px; line-height: 22px; }
  .home-chip { color: var(--ink-muted); text-decoration: none; font-variant-numeric: tabular-nums; }
  .home-chip + .home-chip::before { content: "·"; margin: 0 var(--space-3); color: var(--ink-subtle); }
  .home-chip:hover { color: var(--ink); text-decoration: underline; text-underline-offset: 3px; }
  .home-chip.is-warn { color: var(--warning); }
  .home-chip:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; border-radius: var(--radius-sm); }
  .home-empty { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-4); padding: var(--space-8); border-radius: var(--radius-lg); background: var(--bg-100); }
  .home-empty p { flex: 1 0 100%; margin: 0; color: var(--ink-muted); }
  .home-empty strong { color: var(--ink); }
  .home-hint { margin: 0; color: var(--ink-muted); font-size: 13px; }
  .home-new { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2) var(--space-3); font-size: 14px; line-height: 20px; }
  .home-new p { margin: 0 var(--space-2) 0 0; }
  .home-skel { display: grid; grid-template-columns: repeat(12, minmax(0, 1fr)); gap: var(--space-4); }
  @media (max-width: 760px) { .home-skel { grid-template-columns: minmax(0, 1fr); } .home-skel > div { grid-column: auto !important; } }
</style>
