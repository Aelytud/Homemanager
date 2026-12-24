<script lang="ts">
  import { CUSTOM_TEMPLATE } from '$lib/components/CustomCard.svelte';
  import { setContext } from 'svelte';
  import {
    Button,
    Callout,
    Checkbox,
    ChoiceGrid,
    Textarea,
    CodeEditor,
    Combobox,
    ConfirmDialog,
    DashboardGrid,
    Dialog,
    Drawer,
    Icon,
    Steps,
    Input,
    PageHeader,
    PageLayout,
    Select,
    Tabs,
    errorMessage,
    pushToast,
    type IconName,
    type RailIconName
  } from '@aelytud/kronos-ui';
  import { homeApi } from '$lib/api/homemanager.js';
  import { api } from '$lib/api/client.js';
  import CardPreview from '$lib/components/CardPreview.svelte';
  import SetupGuide from '$lib/components/SetupGuide.svelte';
  import HomeCard, { type HomeCardItem } from '$lib/components/HomeCard.svelte';
  import { fromDto, toDto } from '$lib/dashboard.js';
  import { hasPowerMeter, stateText } from '$lib/entity.js';
  import { session } from '$lib/state/session.svelte.js';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    createDashboard,
    deleteDashboard,
    getAreas,
    getDashboard,
    getDevices,
    getDashboards,
    getEnergy,
    getEntities,
    lastTab,
    refreshEnergy,
    rememberTab,
    resetDashboard,
    saveDashboard
  } from '$lib/state/home.svelte.js';
  import type { InstanceInfo } from '$lib/types/homemanager.js';

  /*
   * Home: dashboards in tabs, each one arranged by the user, like Home Assistant. The display
   * mode shows the tab that is open here. Cards for rooms, single
   * devices, climate, the energy flow, scenes, sensor history and automations. "Edit
   * dashboard" turns on moving, resizing, adding and removing; "Done" saves the layout.
   */

  interface CatalogEntry {
    kind: string;
    label: string;
    description: string;
    icon: IconName | RailIconName;
    w: number;
    h: number;
    needs?: 'area' | 'entity' | 'climate' | 'sensor';
  }

  const CATALOG: CatalogEntry[] = [
    { kind: 'rooms', label: 'All rooms', description: 'Every room as a big tile; tap one to open it', icon: 'home', w: 12, h: 5 },
    { kind: 'clock', label: 'Clock', description: 'Time, date and the temperature outside', icon: 'clock', w: 4, h: 3 },
    { kind: 'alerts', label: 'Needs attention', description: 'Open doors, unlocked locks, bad air, low batteries', icon: 'alert-triangle', w: 6, h: 3 },
    { kind: 'area', label: 'Room', description: 'One room as a tile: its lights on and off, tap to open it', icon: 'sofa', w: 3, h: 3, needs: 'area' },
    { kind: 'entity', label: 'Device', description: 'One light, switch, lock or sensor as a large tile', icon: 'lightbulb', w: 3, h: 2, needs: 'entity' },
    { kind: 'climate', label: 'Thermostat', description: 'Set the target temperature on a dial', icon: 'flame', w: 3, h: 5, needs: 'climate' },
    { kind: 'sensor_graph', label: 'Sensor history', description: 'The last 24 hours of a sensor as a chart', icon: 'chart-line', w: 4, h: 3, needs: 'sensor' },
    { kind: 'energy_flow', label: 'Energy flow', description: 'Solar, grid, battery and house power right now', icon: 'sun', w: 5, h: 5 },
    { kind: 'scenes', label: 'Scenes', description: 'One button per scene', icon: 'zap', w: 4, h: 2 },
    { kind: 'automations', label: 'Automations', description: 'Switch automations on and off, run them now', icon: 'sliders', w: 4, h: 4 },
    { kind: 'activity', label: 'Recent activity', description: 'The last automation runs', icon: 'clock', w: 4, h: 4 },
    { kind: 'custom', label: 'Custom code', description: 'Your own HTML, CSS and JavaScript in one block: fetch a page, draw anything', icon: 'terminal', w: 4, h: 4 }
  ];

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
        addOpen = true;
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
    before = structuredClone($state.snapshot(cards)) as HomeCardItem[];
    dirty = false;
    editing = true;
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

  async function reset(): Promise<void> {
    try {
      const r = await resetDashboard(tab);
      cards = r.widgets.map(fromDto);
      syncedAt = `${r.dashboardId}@${r.updatedAt}`;
      editing = false;
      pushToast({ title: tab === 'home' ? 'Default cards restored' : 'Tab emptied', tone: 'info' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    }
  }

  // ---------- Design for me ----------
  type Focus = 'everyday' | 'climate' | 'energy' | 'display';
  const FOCUS = [
    { id: 'everyday', title: 'Everyday', description: 'Rooms, scenes and what needs attention' },
    { id: 'climate', title: 'Climate', description: 'Thermostats, temperature, humidity and air' },
    { id: 'energy', title: 'Energy', description: 'Power use, solar and batteries' },
    { id: 'display', title: 'Wall display', description: 'Few large tiles for a tablet' }
  ];
  let designOpen = $state(false);
  let focus = $state('everyday');
  let wish = $state('');
  let useAi = $state(true);
  let designing = $state(false);
  let designError = $state<string | null>(null);
  let designNote = $state('');
  let ai = $state<InstanceInfo['ai']>('none');
  const hasAi = $derived(ai !== undefined && ai !== 'none');
  function openDesign(): void {
    designError = null;
    designOpen = true;
    void api.get<InstanceInfo>('/api/v1/instance').then((r) => (ai = r.ai)).catch(() => null);
  }
  /** Puts a proposal on the page in edit mode: Done keeps it, Cancel brings the old cards back. */
  async function design(): Promise<void> {
    designing = true;
    designError = null;
    try {
      const r = await homeApi.designDashboard(tab, { focus: focus as Focus, wish, ai: hasAi && useAi });
      if (!editing) startEdit();
      cards = r.widgets.map(fromDto);
      dirty = true;
      designNote = r.note;
      designOpen = false;
      window.scrollTo({ top: 0 });
    } catch (err) {
      designError = errorMessage(err);
    } finally {
      designing = false;
    }
  }
  $effect(() => {
    if (!editing) designNote = '';
  });

  // ---------- Add card ----------
  let addOpen = $state(false);
  let pick = $state<CatalogEntry | null>(null);
  let pickArea = $state('');
  let pickEntity = $state<string | null>(null);
  let pickTitle = $state('');
  let pickCode = $state(CUSTOM_TEMPLATE);

  const entityOptions = $derived(
    entities
      .filter((e) =>
        pick?.needs === 'climate' ? e.domain === 'climate' : pick?.needs === 'sensor' ? e.numericValue != null : true
      )
      .map((e) => ({ value: e.id, label: e.name, hint: `${areas.find((a) => a.id === e.areaId)?.name ?? ''} · ${e.id}`, group: e.domain }))
      .sort((a, b) => a.group.localeCompare(b.group))
  );

  function choose(entry: CatalogEntry): void {
    pick = entry;
    pickArea = areas[0]?.id ?? '';
    pickEntity = null;
    pickTitle = '';
  }

  /** A config that shows something real: the first room, a light, a thermostat, a sensor. */
  function sampleConfig(entry: CatalogEntry): Record<string, unknown> {
    if (entry.needs === 'area') return { areaId: areas[0]?.id };
    if (entry.needs === 'entity') return { entityId: entities.find((e) => e.domain === 'light')?.id };
    if (entry.needs === 'climate') return { entityId: entities.find((e) => e.domain === 'climate')?.id };
    if (entry.needs === 'sensor') return { entityId: entities.find((e) => e.domain === 'sensor' && e.unit === 'ppm')?.id ?? entities.find((e) => e.domain === 'sensor')?.id };
    return {};
  }

  function previewCard(entry: CatalogEntry, config: Record<string, unknown>, title: string): HomeCardItem {
    return { id: `preview-${entry.kind}`, kind: entry.kind, title, w: entry.w, h: entry.h, config };
  }

  const pickConfig = $derived.by(() => {
    if (!pick) return {};
    if (pick.needs === 'area') return { areaId: pickArea };
    if (pick.needs) return { entityId: pickEntity ?? sampleConfig(pick).entityId };
    if (pick.kind === 'custom') return { code: pickCode };
    return {};
  });
  const pickPreviewTitle = $derived(
    pick
      ? pickTitle.trim() ||
          (pick.needs === 'area'
            ? (areas.find((a) => a.id === pickArea)?.name ?? pick.label)
            : pick.needs
              ? (entities.find((e) => e.id === (pickConfig as { entityId?: string }).entityId)?.name ?? pick.label)
              : pick.label)
      : ''
  );

  function addCard(): void {
    if (!pick) return;
    const config: Record<string, unknown> = {};
    let title = pickTitle.trim() || pick.label;
    if (pick.needs === 'area') {
      if (!pickArea) return;
      config.areaId = pickArea;
      title = pickTitle.trim() || (areas.find((a) => a.id === pickArea)?.name ?? title);
    } else if (pick.needs) {
      if (!pickEntity) return;
      config.entityId = pickEntity;
      title = pickTitle.trim() || (entities.find((e) => e.id === pickEntity)?.name ?? title);
    }
    if (pick.kind === 'custom') config.code = pickCode;
    const id = `w-${pick.kind}-${Date.now().toString(36)}`;
    cards = [...cards, fromDto({ id, kind: pick.kind, title, span: pick.w, config: { ...config, w: pick.w, h: pick.h } })];
    dirty = true;
    addOpen = false;
    pick = null;
    if (!editing) startEdit();
    pushToast({ title: `${title} added at the end` });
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
    pushToast({ title: 'Guide hidden', description: 'Settings → Rooms and Integrations hold the same steps.' });
  }
  const lightsOn = $derived(entities.filter((e) => e.domain === 'light' && e.state === 'on'));
  const openings = $derived(entities.filter((e) => e.domain === 'binary_sensor' && String(e.attributes?.device_class ?? '').includes('door') && e.state === 'on'));
  const unlocked = $derived(entities.filter((e) => e.domain === 'lock' && e.state !== 'locked'));
  const insideTemp = $derived(
    entities.find((e) => e.unit === '°C' && e.domain === 'sensor' && !e.id.includes('outside')) ??
      entities.find((e) => e.unit === '°C' && e.domain === 'sensor')
  );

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
        ? { icon: 'lightbulb' as const, text: lightsOn.length ? `${lightsOn.length} ${lightsOn.length === 1 ? 'light' : 'lights'} on` : 'All lights off', href: '/devices?domain=light', warn: false }
        : null,
      openings.length ? { icon: 'door' as const, text: `${openings.map((e) => e.name).join(', ')} open`, href: '/devices?domain=binary_sensor', warn: true } : null,
      unlocked.length ? { icon: 'unlock' as const, text: `${unlocked.length} unlocked`, href: '/devices?domain=lock', warn: true } : null,
      insideTemp ? { icon: 'thermometer' as const, text: `${stateText(insideTemp)} inside`, href: '/devices?domain=sensor', warn: false } : null,
      energy && metered ? { icon: 'zap' as const, text: `${(energy.flow.homeW / 1000).toFixed(2)} kW now`, href: '/energy', warn: false } : null,
      energy && metered && energy.flow.solarW > 5 ? { icon: 'sun' as const, text: `${(energy.flow.solarW / 1000).toFixed(2)} kW solar`, href: '/energy', warn: false } : null
    ].filter((c) => c !== null)
  );
</script>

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
            <Button variant="ghost" onclick={() => void reset()}>{tab === 'home' ? 'Reset to default' : 'Empty tab'}</Button>
            <Button variant="ghost" onclick={cancelEdit}>Cancel</Button>
            <Button variant="ghost" onclick={openDesign}>Design for me</Button>
            <Button variant="secondary" icon="plus" onclick={() => (addOpen = true)}>Add card</Button>
            <Button variant="primary" loading={saving} onclick={() => void finishEdit()}>Done</Button>
          {:else}
            <Button variant="ghost" icon="monitor" href={`/display?tab=${encodeURIComponent(tab)}`}>Show on display</Button>
            <Button variant="ghost" onclick={openDesign}>Design for me</Button>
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

  {#if showGuide}
    <SetupGuide onhide={hideGuide} />
  {/if}

  <nav class="home-chips" aria-label="At a glance">
    {#each chips as c (c.text)}
      <a class="home-chip" class:is-warn={c.warn} href={c.href}>{c.text}</a>
    {/each}
  </nav>

  {#if editing}
    {#if designNote}<p class="home-hint">{designNote}</p>{/if}
    <p class="home-hint">Drag cards to move them, drag the corner to resize. With the keyboard: Tab to a card, arrows move, Shift + arrows resize, Delete removes.</p>
  {/if}

  <DashboardGrid
    bind:items={cards}
    {editing}
    columns={12}
    rowHeight={56}
    name={(c) => c.title}
    onchange={() => (dirty = true)}
    onremove={(c) => pushToast({ title: `${c.title} removed` })}
  >
    {#snippet item(card, s)}
      <HomeCard {card} h={s.h} />
    {/snippet}
  </DashboardGrid>

  {#if cards.length === 0 && serverDash}
    <div class="home-empty">
      <p><strong>{serverDash.title} is empty.</strong> Put rooms, scenes, a clock or single devices on it.</p>
      {#if canEdit}<Button variant="primary" icon="plus" onclick={() => { if (!editing) startEdit(); addOpen = true; }}>Add a card</Button>{/if}
    </div>
  {/if}
</PageLayout>

<Drawer
  bind:open={addOpen}
  size="xl"
  title={pick ? `Add ${pick.label.toLowerCase()}` : 'Add a card'}
  description={pick ? pick.description : 'Each card shows your own data. Pick one to set it up.'}
  onclose={() => (pick = null)}
>
  <div class="add-steps"><Steps numbered items={[{ label: 'Choose a card' }, { label: 'Set it up' }]} current={pick ? 1 : 0} onselect={() => (pick = null)} /></div>
  {#if !pick}
    <ul class="add-grid">
      {#each CATALOG as entry (entry.kind)}
        <li>
          <button type="button" class="add-tile" onclick={() => choose(entry)}>
            <span class="add-stage"><CardPreview card={previewCard(entry, sampleConfig(entry), entry.needs === 'area' ? (areas[0]?.name ?? entry.label) : entry.label)} maxWidth={272} maxHeight={150} /></span>
            <span class="add-name">{entry.label}</span>
            <span class="add-desc">{entry.description}</span>
          </button>
        </li>
      {/each}
    </ul>
  {:else}
    <div class="add-edit">
      <div class="add-form">
        {#if pick.needs === 'area'}
          <Select label="Room" options={areas.map((a) => ({ value: a.id, label: a.name, hint: a.floor }))} bind:value={pickArea} />
        {:else if pick.needs}
          <Combobox label={pick.needs === 'climate' ? 'Thermostat' : pick.needs === 'sensor' ? 'Sensor' : 'Device'} options={entityOptions} bind:value={pickEntity} placeholder="Search by name, room or id" />
          {#if !pickEntity}<p class="add-note">The preview shows an example until you pick one.</p>{/if}
        {/if}
        <Input label="Title" optional placeholder={pick.label} bind:value={pickTitle} />
        {#if pick.kind === 'custom'}<CodeEditor bind:value={pickCode} language="text" label="Code" height="300px" />{/if}
        <p class="add-note">It goes at the end of your dashboard, {pick.w} columns wide. You can move and resize it afterwards.</p>
      </div>
      <div class="add-live" aria-label="Preview">
        <span class="add-live-label">Preview</span>
        <CardPreview card={previewCard(pick, pickConfig, pickPreviewTitle)} maxWidth={420} maxHeight={380} />
      </div>
    </div>
  {/if}
  {#snippet footer()}
    {#if pick}
      <button type="button" class="u-flow-link add-back" onclick={() => (pick = null)}><Icon name="chevron-left" size={14} />Choose another card</button>
      <Button variant="primary" disabled={(pick.needs === 'area' && !pickArea) || (!!pick.needs && pick.needs !== 'area' && !pickEntity)} onclick={addCard}>Add to dashboard</Button>
    {:else}
      <Button variant="ghost" onclick={() => (addOpen = false)}>Close</Button>
    {/if}
  {/snippet}
</Drawer>

<Dialog bind:open={designOpen} title="Design this dashboard" description="Lays out cards from your rooms, devices and scenes. You see the result first; Done keeps it, Cancel brings the old cards back." maxWidth="560px">
  <form id="design" class="ds" onsubmit={(e) => { e.preventDefault(); void design(); }}>
    <ChoiceGrid columns={2} items={FOCUS} bind:value={focus} />
    {#if hasAi}
      <Checkbox bind:checked={useAi} label={ai === 'ollama' ? 'Ask the local AI' : 'Ask Claude'} description={ai === 'ollama' ? 'Runs in your network.' : 'Sends the names of rooms, devices, scenes and automations to Anthropic.'} />
      {#if useAi}<Textarea label="Wish" optional bind:value={wish} rows={3} maxlength={500} placeholder="The office first, big light switches, no automations" />{/if}
    {/if}
    {#if designError}<Callout tone="danger" word="No proposal">{designError}</Callout>{/if}
  </form>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (designOpen = false)}>Cancel</Button>
    <Button variant="primary" type="submit" form="design" loading={designing}>Show proposal</Button>
  {/snippet}
</Dialog>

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
  .home-empty { display: flex; flex-direction: column; align-items: flex-start; gap: var(--space-4); padding: var(--space-8); border-radius: var(--radius-lg); background: var(--bg-100); }
  .home-empty p { margin: 0; color: var(--ink-muted); }
  .home-empty strong { color: var(--ink); }
  .ds { display: flex; flex-direction: column; gap: var(--space-4); }
  .home-hint { margin: 0; color: var(--ink-muted); font-size: 13px; }
  .add-grid { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(290px, 1fr)); gap: var(--space-3); }
  .add-steps { margin-bottom: var(--space-4); }
  .add-back { margin-right: auto; }
  .add-tile { display: flex; flex-direction: column; gap: 2px; width: 100%; padding: var(--space-2) var(--space-2) var(--space-3); border: 0; border-radius: var(--radius-lg); background: none; color: var(--ink); font: inherit; text-align: left; cursor: pointer; transition: background-color 120ms ease; }
  .add-tile:hover { background: var(--bg-200); }
  .add-tile:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
  .add-stage { display: grid; place-items: center; height: 170px; margin-bottom: var(--space-2); border-radius: var(--radius-md); background-color: var(--bg-000); background-image: radial-gradient(circle, var(--line-strong) 1px, transparent 1.2px); background-size: 12px 12px; box-shadow: inset 0 0 0 1px var(--line); overflow: hidden; }
  .add-name { padding: 0 var(--space-1); font-size: 14px; font-weight: 500; }
  .add-desc { padding: 0 var(--space-1); font-size: 13px; color: var(--ink-muted); }
  .add-edit { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: var(--space-6); align-items: start; }
  .add-form { display: flex; flex-direction: column; gap: var(--space-4); }
  .add-note { margin: 0; font-size: 13px; color: var(--ink-muted); }
  .add-live { display: flex; flex-direction: column; align-items: center; gap: var(--space-3); padding: var(--space-4) var(--space-4) var(--space-6); border-radius: var(--radius-md); background-color: var(--bg-000); background-image: radial-gradient(circle, var(--line-strong) 1px, transparent 1.2px); background-size: 12px 12px; box-shadow: inset 0 0 0 1px var(--line); }
  .add-live-label { align-self: flex-start; font-size: 12px; color: var(--ink-muted); }
  @media (max-width: 860px) { .add-edit { grid-template-columns: 1fr; } }
</style>
