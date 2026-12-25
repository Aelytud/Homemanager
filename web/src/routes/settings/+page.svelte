<script lang="ts">
  import { FLOOR_OPTIONS, floorName } from '$lib/entity.js';
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import {
    Button,
    Combobox,
    ConfirmDialog,
    Drawer,
    Input,
    PageHeader,
    PageLayout,
    Table,
    errorMessage,
    pushToast,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { session } from '$lib/state/session.svelte.js';
  import {
    getAreas,
    getDevices,
    getOverview,
    removeArea,
    saveArea
  } from '$lib/state/home.svelte.js';
  import type { AreaItem } from '$lib/types/homemanager.js';

  // Old addresses of pages that used to be tabs here.
  const MOVED: Record<string, string> = { access: '/access', tokens: '/tokens', integrations: '/integrations' };
  $effect(() => {
    const to = MOVED[page.url.searchParams.get('tab') ?? ''];
    const configure = page.url.searchParams.get('configure');
    if (to) void goto(to + (configure ? `?configure=${encodeURIComponent(configure)}` : ''), { replaceState: true });
  });

  const areas = $derived(getAreas());
  const devices = $derived(getDevices());
  const persistent = $derived(Boolean(getOverview()?.summary.storage.includes('postgres')));
  const canManageAreas = $derived(session.can('devices.manage'));

  const floors = $derived([
    ...FLOOR_OPTIONS,
    ...[...new Set(areas.map((a) => a.floor))].filter((f) => f && floorName(f) === f).map((f) => ({ value: f, label: f }))
  ]);
  const areaColumns = $derived<TableColumn<AreaItem>[]>([
    { key: 'name', label: 'Name', sortable: true },
    { key: 'floor', label: 'Floor', sortable: true, text: (a) => floorName(a.floor) },
    { key: 'devices', label: 'Devices', num: true, text: (a) => devices.filter((d) => d.areaId === a.id).length }
  ]);

  // Structured Area/Room CRUD
  let areaDrawerOpen = $state(false);
  let areaIsNew = $state(true);
  let draftArea = $state<AreaItem>({ id: '', name: '', floor: 'ground', icon: 'home' });
  let savingArea = $state(false);
  let deleteAreaTarget = $state<AreaItem | null>(null);

  function openNewArea(): void {
    areaIsNew = true;
    draftArea = { id: '', name: '', floor: 'ground', icon: 'home' };
    areaDrawerOpen = true;
  }

  function openEditArea(item: AreaItem): void {
    areaIsNew = false;
    draftArea = { ...item };
    areaDrawerOpen = true;
  }

  async function submitArea(): Promise<void> {
    if (!draftArea.name.trim() || !draftArea.floor.trim()) return;
    savingArea = true;
    try {
      await saveArea(draftArea, areaIsNew);
      areaDrawerOpen = false;
      pushToast({ title: areaIsNew ? 'Room added' : 'Room updated', tone: 'success' });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingArea = false;
    }
  }
</script>

{#snippet areaActions(area: AreaItem)}
  <Button size="sm" variant="ghost" onclick={() => openEditArea(area)}>Edit</Button>
  <Button size="sm" variant="ghost" onclick={() => (deleteAreaTarget = area)}>Delete</Button>
{/snippet}

<PageLayout>
  {#snippet header()}
    <PageHeader breadcrumbs={[{ label: 'System' }]} title="Settings" />
  {/snippet}

    <section class="st">
      <header>
        <h2>Rooms</h2>
        {#if canManageAreas}<Button size="sm" variant="secondary" icon="plus" onclick={openNewArea}>Add room</Button>{/if}
      </header>
      <Table columns={areaColumns} rows={areas} rowKey={(a) => a.id} rowActions={canManageAreas ? areaActions : undefined}>
        {#snippet empty()}No rooms yet. Devices are grouped by the room they are in.{/snippet}
      </Table>
    </section>

    <section class="st">
      <header><h2>Storage</h2></header>
      <ul class="hm-list">
        <li><b>Measurements and history</b><span class:st-warn={!persistent}>{persistent ? 'PostgreSQL with TimescaleDB' : 'In memory, lost on restart'}</span></li>
      </ul>
    </section>
</PageLayout>

<Drawer
  bind:open={areaDrawerOpen}
  size="md"
  title={areaIsNew ? 'Add room' : `Edit ${draftArea.name}`}
  description="Rooms group devices in your home and display tiles."
>
  <div class="h-drawer-form">
    <Input label="Room name" bind:value={draftArea.name} required placeholder="Sunroom" />
    <Combobox label="Floor" allowCustom options={floors} bind:value={() => draftArea.floor, (v) => (draftArea.floor = v ?? '')} placeholder="Pick one or type a name" />
  </div>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (areaDrawerOpen = false)}>Cancel</Button>
    <Button
      variant="primary"
      loading={savingArea}
      disabled={!draftArea.name.trim() || !draftArea.floor.trim()}
      onclick={() => void submitArea()}
    >
      Save
    </Button>
  {/snippet}
</Drawer>

<ConfirmDialog
  open={deleteAreaTarget !== null}
  title="Delete room"
  description={`Remove room "${deleteAreaTarget?.name ?? ''}"?`}
  confirmLabel="Delete"
  tone="danger"
  onconfirm={() => {
    const id = deleteAreaTarget?.id;
    deleteAreaTarget = null;
    if (id) void removeArea(id);
  }}
  onclose={() => (deleteAreaTarget = null)}
/>

<style>
  .st { margin-top: var(--space-6); }
  .st + .st { margin-top: var(--space-10, 40px); }
  .st > header { display: flex; align-items: center; justify-content: space-between; min-height: 32px; margin-bottom: var(--space-3); }
  .st h2 { margin: 0; font-size: 16px; line-height: 24px; font-weight: 600; }
  .st-warn { color: var(--warning); }
  .h-drawer-form { display: flex; flex-direction: column; gap: var(--space-4); }
</style>
