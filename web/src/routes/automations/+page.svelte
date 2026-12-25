<script lang="ts">
  import { Button, ConfirmDialog, Dropdown, EmptyState, PageHeader, PageLayout, Table, Tabs, errorMessage, pushToast, type TabItem, type TableColumn } from '@aelytud/kronos-ui';
  import AutomationCard from '$lib/components/AutomationCard.svelte';
  import AutomationEditor from '$lib/components/AutomationEditor.svelte';
  import SceneEditor from '$lib/components/SceneEditor.svelte';
  import { formatRunDetail, formatRunStatus, plainName } from '$lib/entity.js';
  import { activateScene, getAutomations, getEntities, getRuns, getScenes, removeAutomation, removeScene } from '$lib/state/home.svelte.js';
  import { session } from '$lib/state/session.svelte.js';
  import type { AutomationItem, AutomationRunItem, SceneItem } from '$lib/types/homemanager.js';

  let tab = $state('automations');

  const automations = $derived(getAutomations());
  const scenes = $derived(getScenes());
  const runs = $derived(getRuns());
  const canTrigger = $derived(session.can('automations.trigger'));
  const canWrite = $derived(session.can('automations.write'));

  const tabs = $derived<TabItem[]>([
    { value: 'automations', label: 'Automations', count: automations.length },
    { value: 'scenes', label: 'Scenes', count: scenes.length },
    { value: 'runs', label: 'Run history', count: runs.length }
  ]);

  let autoOpen = $state(false);
  let autoItem = $state.raw<AutomationItem | null>(null);
  let sceneOpen = $state(false);
  let sceneItem = $state.raw<SceneItem | null>(null);
  let deleting = $state.raw<{ kind: 'automation' | 'scene'; id: string; name: string } | null>(null);

  function editAutomation(item: AutomationItem | null): void {
    autoItem = item;
    autoOpen = true;
  }
  function editScene(item: SceneItem | null): void {
    sceneItem = item;
    sceneOpen = true;
  }
  async function remove(): Promise<void> {
    const d = deleting;
    deleting = null;
    if (!d) return;
    try {
      await (d.kind === 'scene' ? removeScene(d.id) : removeAutomation(d.id));
      pushToast({ title: `${d.name} deleted` });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    }
  }

  let starting = $state('');
  async function start(s: SceneItem): Promise<void> {
    starting = s.id;
    try {
      await activateScene(s.id);
    } catch (err) {
      pushToast({ title: `${s.name} did not start: ${errorMessage(err)}`, tone: 'danger' });
    } finally {
      starting = '';
    }
  }
  /** "Living room TV, Living room lamp and 2 more" */
  function members(s: SceneItem): string {
    const names = s.entities.map((t) => {
      const e = getEntities().find((x) => x.id === t.entity_id);
      return e ? plainName(e) : 'a device that is gone';
    });
    return names.length > 4 ? `${names.slice(0, 3).join(', ')} and ${names.length - 3} more` : names.join(', ');
  }

  const runColumns: TableColumn<AutomationRunItem>[] = [
    { key: 'executedAt', label: 'When', width: '160px', text: (r) => new Date(r.executedAt).toLocaleString('en-GB', { dateStyle: 'medium', timeStyle: 'short' }) },
    { key: 'automationName', label: 'Automation', sortable: true, text: (r) => r.automationName },
    { key: 'triggerSource', label: 'Started by', text: (r) => r.triggerSource },
    { key: 'status', label: 'Result', text: (r) => formatRunStatus(r.status) },
    { key: 'detail', label: 'Detail', truncate: true, text: (r) => formatRunDetail(r.detail) }
  ];
</script>

<PageLayout>
  {#snippet header()}
    <PageHeader breadcrumbs={[{ label: 'Automation & devices' }]} title="Automations & scenes">
      {#snippet actions()}
        {#if canWrite && tab === 'automations'}
          <Button variant="primary" icon="plus" onclick={() => editAutomation(null)}>New automation</Button>
        {:else if canWrite && tab === 'scenes'}
          <Button variant="primary" icon="plus" onclick={() => editScene(null)}>New scene</Button>
        {/if}
      {/snippet}
    </PageHeader>
  {/snippet}

  <Tabs items={tabs} bind:value={tab} />

  {#if tab === 'automations'}
    {#if automations.length === 0}
      <EmptyState title="No automations yet" description="For example: turn on the hallway light when somebody walks in at night." />
    {:else}
      <div class="au-list">
        {#each automations as auto (auto.id)}
          <AutomationCard {auto} {canTrigger} {canWrite} onedit={() => editAutomation(auto)} ondelete={() => (deleting = { kind: 'automation', id: auto.id, name: auto.name })} />
        {/each}
      </div>
    {/if}
  {:else if tab === 'scenes'}
    {#if scenes.length === 0}
      <EmptyState title="No scenes yet" description="A scene brings several devices into a state with one press." />
    {:else}
      <ul class="hm-rows">
        {#each scenes as scene (scene.id)}
          <li class="au-scene">
            <div><b>{scene.name}</b><span>{scene.description || members(scene)}</span></div>
            <div class="au-acts">
              <Button size="sm" variant="secondary" icon="play" loading={starting === scene.id} disabled={!canTrigger} onclick={() => void start(scene)}>Start</Button>
              {#if canWrite}
                <Dropdown align="end" items={[{ label: 'Edit', onSelect: () => editScene(scene) }, { separator: true }, { label: 'Delete', danger: true, onSelect: () => (deleting = { kind: 'scene', id: scene.id, name: scene.name }) }]}>
                  {#snippet trigger({ toggle })}<Button size="sm" variant="ghost" icon="more-horizontal" aria-label="More for {scene.name}" onclick={toggle} />{/snippet}
                </Dropdown>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  {:else}
    <Table columns={runColumns} rows={runs}>
      {#snippet empty()}Nothing has run yet.{/snippet}
    </Table>
  {/if}
</PageLayout>

<AutomationEditor bind:open={autoOpen} item={autoItem} />
<SceneEditor bind:open={sceneOpen} item={sceneItem} />

<ConfirmDialog
  open={deleting !== null}
  title={`Delete ${deleting?.name ?? ''}?`}
  description={deleting?.kind === 'scene' ? 'Automations that start this scene stop working.' : 'It does not run any more.'}
  confirmLabel="Delete"
  tone="danger"
  onconfirm={() => void remove()}
  onclose={() => (deleting = null)}
/>

<style>
  .au-list { display: flex; flex-direction: column; gap: var(--space-3); }
  .au-scene { display: flex; align-items: center; justify-content: space-between; gap: var(--space-4); }
  .au-scene b, .au-scene span { display: block; }
  .au-scene span { font-size: 13px; line-height: 18px; color: var(--ink-muted); }
  .au-acts { display: flex; align-items: center; gap: var(--space-2); flex: none; }
</style>
