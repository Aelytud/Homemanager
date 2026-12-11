<script lang="ts">
  import {
    Badge,
    Button,
    Card,
    ConfirmDialog,
    Dialog,
    EmptyState,
    Input,
    PageHeader,
    Select,
    SubNav,
    Switch,
    Table,
    pushToast,
    type SubNavItem,
    type TableColumn
  } from '@aelytud/kronos-ui';
  import { errorMessage } from '@aelytud/kronos-ui';
  import { session } from '$lib/state/session.svelte.js';
  import {
    activateScene,
    getAutomations,
    getEntities,
    getRuns,
    getScenes,
    removeAutomation,
    removeScene,
    saveAutomation,
    saveScene,
    toggleAutomation,
    triggerAutomation
  } from '$lib/state/home.svelte.js';
  import type {
    ActionDef,
    AutomationItem,
    AutomationRunItem,
    SceneEntityTarget,
    SceneItem,
    TriggerDef
  } from '$lib/types/homemanager.js';

  let tab = $state('automations');

  const automations = $derived(getAutomations());
  const scenes = $derived(getScenes());
  const runs = $derived(getRuns());
  const entities = $derived(getEntities());

  const canTrigger = $derived(session.can('automations.trigger'));
  const canWrite = $derived(session.can('automations.write'));

  const subNavItems = $derived<SubNavItem[]>([
    { id: 'automations', label: 'Automations', icon: 'zap', count: automations.length },
    { id: 'scenes', label: 'Scenes', icon: 'lightbulb', count: scenes.length },
    { id: 'runs', label: 'Run history', icon: 'clock', count: runs.length }
  ]);

  // Structured automation editor state
  let autoDialogOpen = $state(false);
  let autoIsNew = $state(true);
  let draftAuto = $state<AutomationItem>({
    id: '',
    name: '',
    description: '',
    enabled: true,
    triggers: [{ type: 'state', entity_id: 'binary_sensor.living_motion', to: 'on' }],
    conditions: [],
    actions: [{ type: 'log', level: 'info', message: '' }]
  });
  let savingAuto = $state(false);
  let deleteAutoTarget = $state<AutomationItem | null>(null);

  // Structured scene editor state
  let sceneDialogOpen = $state(false);
  let sceneIsNew = $state(true);
  let draftScene = $state<SceneItem>({
    id: '',
    name: '',
    description: '',
    entities: [{ entity_id: 'light.living_ceiling', action: 'turn_on', params: { brightness: 60 } }]
  });
  let savingScene = $state(false);
  let deleteSceneTarget = $state<SceneItem | null>(null);

  const entityOptions = $derived(
    entities.map((e) => ({ value: e.id, label: `${e.name} (${e.id})` }))
  );

  function openNewAutomation(): void {
    autoIsNew = true;
    draftAuto = {
      id: '',
      name: '',
      description: '',
      enabled: true,
      triggers: [
        {
          type: 'state',
          entity_id: entities[0]?.id ?? 'binary_sensor.living_motion',
          to: 'on'
        }
      ],
      conditions: [],
      actions: [{ type: 'log', level: 'info', message: 'Automation executed' }]
    };
    autoDialogOpen = true;
  }

  function openEditAutomation(item: AutomationItem): void {
    autoIsNew = false;
    draftAuto = structuredClone(item);
    autoDialogOpen = true;
  }

  function addTrigger(): void {
    draftAuto.triggers = [
      ...draftAuto.triggers,
      { type: 'state', entity_id: entities[0]?.id ?? '', to: 'on' }
    ];
  }

  function changeTriggerType(index: number, nextType: string): void {
    const entityId = entities[0]?.id ?? 'sensor.home_power';
    let next: TriggerDef;
    if (nextType === 'numeric_state') {
      next = { type: 'numeric_state', entity_id: entityId, above: 100 };
    } else if (nextType === 'time') {
      next = { type: 'time', at: '20:00' };
    } else if (nextType === 'event') {
      next = { type: 'event', event_type: 'scene_activated' };
    } else {
      next = { type: 'state', entity_id: entityId, to: 'on' };
    }
    draftAuto.triggers = draftAuto.triggers.map((t, i) => (i === index ? next : t));
  }

  function addAction(): void {
    draftAuto.actions = [
      ...draftAuto.actions,
      { type: 'call_service', entity_id: entities[0]?.id ?? '', action: 'turn_on', params: {} }
    ];
  }

  function changeActionType(index: number, nextType: string): void {
    let next: ActionDef;
    if (nextType === 'activate_scene') {
      next = { type: 'activate_scene', scene_id: scenes[0]?.id ?? '' };
    } else if (nextType === 'delay') {
      next = { type: 'delay', seconds: 5 };
    } else if (nextType === 'log') {
      next = { type: 'log', level: 'info', message: '' };
    } else {
      next = { type: 'call_service', entity_id: entities[0]?.id ?? '', action: 'turn_on', params: {} };
    }
    draftAuto.actions = draftAuto.actions.map((a, i) => (i === index ? next : a));
  }

  async function submitAutomation(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    savingAuto = true;
    try {
      await saveAutomation(draftAuto, autoIsNew);
      autoDialogOpen = false;
      pushToast({
        title: autoIsNew ? 'Automation created' : 'Automation updated',
        tone: 'success'
      });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingAuto = false;
    }
  }

  function openNewScene(): void {
    sceneIsNew = true;
    draftScene = {
      id: '',
      name: '',
      description: '',
      entities: [
        {
          entity_id: entities.find((e) => e.domain === 'light')?.id ?? entities[0]?.id ?? '',
          action: 'turn_on',
          params: {}
        }
      ]
    };
    sceneDialogOpen = true;
  }

  function openEditScene(item: SceneItem): void {
    sceneIsNew = false;
    draftScene = structuredClone(item);
    sceneDialogOpen = true;
  }

  function addSceneTarget(): void {
    const next: SceneEntityTarget = {
      entity_id: entities[0]?.id ?? '',
      action: 'turn_on',
      params: {}
    };
    draftScene.entities = [...draftScene.entities, next];
  }

  async function submitScene(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    savingScene = true;
    try {
      await saveScene(draftScene, sceneIsNew);
      sceneDialogOpen = false;
      pushToast({
        title: sceneIsNew ? 'Scene created' : 'Scene updated',
        tone: 'success'
      });
    } catch (err) {
      pushToast({ title: errorMessage(err), tone: 'danger' });
    } finally {
      savingScene = false;
    }
  }

  const runColumns: TableColumn<AutomationRunItem>[] = [
    { key: 'executedAt', label: 'When', width: '160px', mono: true, text: (r) => r.executedAt.slice(0, 19).replace('T', ' ') },
    { key: 'automationName', label: 'Automation', sortable: true, text: (r) => r.automationName },
    { key: 'triggerSource', label: 'Trigger', text: (r) => r.triggerSource },
    { key: 'status', label: 'Status', text: (r) => r.status },
    { key: 'detail', label: 'Detail', truncate: true, text: (r) => r.detail }
  ];
</script>

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Home & Control' }]}
    title="Automations & scenes"
    description="Create event-driven automations and multi-device scenes with visual rules."
  >
    {#snippet actions()}
      {#if canWrite && tab === 'automations'}
        <Button size="sm" variant="primary" icon="plus" onclick={openNewAutomation}>New automation</Button>
      {:else if canWrite && tab === 'scenes'}
        <Button size="sm" variant="primary" icon="plus" onclick={openNewScene}>New scene</Button>
      {/if}
    {/snippet}
  </PageHeader>

  <div class="u-main-body" style="padding: 0 var(--space-6) var(--space-8); display: flex; flex-direction: column; gap: var(--space-5)">
    <SubNav items={subNavItems} bind:active={tab} />

    {#if tab === 'automations'}
      {#if automations.length === 0}
        <EmptyState title="No automations yet" description="Create your first trigger-and-action rule." />
      {:else}
        <div class="h-control-stack">
          {#each automations as auto (auto.id)}
            <Card title={auto.name} description={auto.description}>
              {#snippet aside()}
                <div style="display: flex; align-items: center; gap: var(--space-2)">
                  <Switch
                    label="Enabled"
                    hideLabel
                    checked={auto.enabled}
                    disabled={!canTrigger}
                    onchange={(next) => void toggleAutomation(auto.id, next)}
                  />
                  <Button
                    size="sm"
                    variant="success"
                    icon="play"
                    disabled={!canTrigger}
                    onclick={() => void triggerAutomation(auto.id)}
                  >
                    Run
                  </Button>
                  {#if canWrite}
                    <Button size="sm" variant="ghost" icon="pencil" onclick={() => openEditAutomation(auto)}>
                      Edit
                    </Button>
                    <Button size="sm" variant="ghost" icon="trash" onclick={() => (deleteAutoTarget = auto)}>
                      Delete
                    </Button>
                  {/if}
                </div>
              {/snippet}
              <div style="display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: 13px">
                <span style="color: var(--sky); font-weight: 500">When</span>
                <span style="color: var(--ink-muted)">{auto.triggers.length} trigger{auto.triggers.length === 1 ? '' : 's'}</span>
                <span style="color: var(--ink-subtle)" aria-hidden="true">→</span>
                <span style="color: var(--amber); font-weight: 500">If</span>
                <span style="color: var(--ink-muted)">{auto.conditions.length > 0 ? `${auto.conditions.length} condition${auto.conditions.length === 1 ? '' : 's'}` : 'always'}</span>
                <span style="color: var(--ink-subtle)" aria-hidden="true">→</span>
                <span style="color: var(--emerald); font-weight: 500">Then</span>
                <span style="color: var(--ink-muted)">{auto.actions.length} action{auto.actions.length === 1 ? '' : 's'}</span>
              </div>
            </Card>
          {/each}
        </div>
      {/if}
    {:else if tab === 'scenes'}
      {#if scenes.length === 0}
        <EmptyState title="No scenes yet" description="Group entity targets into a reusable scene." />
      {:else}
        <div class="h-room-grid">
          {#each scenes as scene (scene.id)}
            <Card title={scene.name} description={scene.description}>
                <div style="display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2)">
                  <span style="font-size: 12px; color: var(--violet); font-weight: 500">{scene.entities.length} target{scene.entities.length === 1 ? '' : 's'}</span>
                  <div style="display: flex; flex-wrap: wrap; gap: var(--space-2)">
                  <Button
                    size="sm"
                    variant="success"
                    icon="zap"
                    disabled={!canTrigger}
                    onclick={() => void activateScene(scene.id)}
                  >
                    Activate
                  </Button>
                  {#if canWrite}
                    <Button size="sm" variant="ghost" icon="pencil" onclick={() => openEditScene(scene)}>
                      Edit
                    </Button>
                    <Button size="sm" variant="ghost" icon="trash" onclick={() => (deleteSceneTarget = scene)}>
                      Delete
                    </Button>
                  {/if}
                </div>
              </div>
            </Card>
          {/each}
        </div>
      {/if}
    {:else}
      <Table columns={runColumns} rows={runs}>
        {#snippet empty()}
          <EmptyState title="No runs recorded yet" description="Trigger an automation to see execution history." />
        {/snippet}
      </Table>
    {/if}
  </div>
</div>

<Dialog
  bind:open={autoDialogOpen}
  title={autoIsNew ? 'Create automation' : `Edit ${draftAuto.name}`}
  maxWidth="680px"
>
  <form onsubmit={submitAutomation} style="display: flex; flex-direction: column; gap: var(--space-4)">
    <div class="h-form-grid">
      <Input label="Name" bind:value={draftAuto.name} required placeholder="Evening living room" />
      <Input label="Description" bind:value={draftAuto.description} placeholder="Optional summary" />
    </div>
    <Switch label="Automation enabled" bind:checked={draftAuto.enabled} />

    <div style="display: flex; flex-direction: column; gap: var(--space-2)">
      <div style="display: flex; align-items: center; justify-content: space-between">
        <strong style="font-size: 13px">Triggers</strong>
        <Button type="button" size="sm" variant="ghost" icon="plus" onclick={addTrigger}>Add trigger</Button>
      </div>
      {#each draftAuto.triggers as trig, idx (idx)}
        <div class="h-rule-row">
          <Select
            label="Type"
            value={trig.type}
            options={[
              { value: 'state', label: 'Entity state' },
              { value: 'numeric_state', label: 'Numeric threshold' },
              { value: 'time', label: 'Time of day' },
              { value: 'event', label: 'Event' }
            ]}
            onchange={(v) => changeTriggerType(idx, v)}
          />
          {#if trig.type === 'state'}
            <div class="h-form-grid">
              <Select label="Entity" bind:value={trig.entity_id} options={entityOptions} />
              <Input label="Target state" bind:value={trig.to} placeholder="on" />
            </div>
          {:else if trig.type === 'numeric_state'}
            <div class="h-form-grid">
              <Select label="Entity" bind:value={trig.entity_id} options={entityOptions} />
              <Input
                label="Above"
                type="number"
                value={trig.above != null ? String(trig.above) : ''}
                onchange={(e) => {
                  const val = (e.currentTarget as HTMLInputElement).value;
                  trig.above = val ? Number(val) : null;
                }}
              />
            </div>
          {:else if trig.type === 'time'}
            <Input label="Time (HH:MM)" bind:value={trig.at} placeholder="20:00" />
          {:else}
            <Input label="Event type" bind:value={trig.event_type} placeholder="scene_activated" />
          {/if}
          <Button
            type="button"
            size="sm"
            variant="ghost"
            icon="trash"
            disabled={draftAuto.triggers.length <= 1}
            onclick={() => (draftAuto.triggers = draftAuto.triggers.filter((_, i) => i !== idx))}
          />
        </div>
      {/each}
    </div>

    <div style="display: flex; flex-direction: column; gap: var(--space-2)">
      <div style="display: flex; align-items: center; justify-content: space-between">
        <strong style="font-size: 13px">Actions</strong>
        <Button type="button" size="sm" variant="ghost" icon="plus" onclick={addAction}>Add action</Button>
      </div>
      {#each draftAuto.actions as act, idx (idx)}
        <div class="h-rule-row">
          <Select
            label="Action"
            value={act.type}
            options={[
              { value: 'call_service', label: 'Control entity' },
              { value: 'activate_scene', label: 'Activate scene' },
              { value: 'delay', label: 'Delay' },
              { value: 'log', label: 'Log message' }
            ]}
            onchange={(v) => changeActionType(idx, v)}
          />
          {#if act.type === 'call_service'}
            <div class="h-form-grid">
              <Select label="Entity" bind:value={act.entity_id} options={entityOptions} />
              <Select
                label="Command"
                bind:value={act.action}
                options={[
                  { value: 'turn_on', label: 'Turn on' },
                  { value: 'turn_off', label: 'Turn off' },
                  { value: 'toggle', label: 'Toggle' },
                  { value: 'lock', label: 'Lock' },
                  { value: 'unlock', label: 'Unlock' }
                ]}
              />
            </div>
          {:else if act.type === 'activate_scene'}
            <Select
              label="Scene"
              bind:value={act.scene_id}
              options={scenes.map((s) => ({ value: s.id, label: s.name }))}
            />
          {:else if act.type === 'delay'}
            <Input
              label="Seconds"
              type="number"
              value={String(act.seconds)}
              onchange={(e) => (act.seconds = Number((e.currentTarget as HTMLInputElement).value || '1'))}
            />
          {:else}
            <Input label="Log message" bind:value={act.message} placeholder="Executed automation" />
          {/if}
          <Button
            type="button"
            size="sm"
            variant="ghost"
            icon="trash"
            disabled={draftAuto.actions.length <= 1}
            onclick={() => (draftAuto.actions = draftAuto.actions.filter((_, i) => i !== idx))}
          />
        </div>
      {/each}
    </div>

    <div style="display: flex; justify-content: flex-end; gap: var(--space-2)">
      <Button type="button" variant="ghost" onclick={() => (autoDialogOpen = false)}>Cancel</Button>
      <Button type="submit" variant="primary" loading={savingAuto}>Save automation</Button>
    </div>
  </form>
</Dialog>

<Dialog
  bind:open={sceneDialogOpen}
  title={sceneIsNew ? 'Create scene' : `Edit ${draftScene.name}`}
  maxWidth="620px"
>
  <form onsubmit={submitScene} style="display: flex; flex-direction: column; gap: var(--space-4)">
    <div class="h-form-grid">
      <Input label="Name" bind:value={draftScene.name} required placeholder="Movie night" />
      <Input label="Description" bind:value={draftScene.description} placeholder="Optional description" />
    </div>
    <div style="display: flex; flex-direction: column; gap: var(--space-2)">
      <div style="display: flex; align-items: center; justify-content: space-between">
        <strong style="font-size: 13px">Entity targets</strong>
        <Button type="button" size="sm" variant="ghost" icon="plus" onclick={addSceneTarget}>Add target</Button>
      </div>
      {#each draftScene.entities as target, idx (idx)}
        <div class="h-rule-row">
          <Select label="Command" bind:value={target.action} options={[
            { value: 'turn_on', label: 'Turn on' },
            { value: 'turn_off', label: 'Turn off' },
            { value: 'lock', label: 'Lock' },
            { value: 'set_position', label: 'Set position' }
          ]} />
          <Select label="Entity" bind:value={target.entity_id} options={entityOptions} />
          <Button
            type="button"
            size="sm"
            variant="ghost"
            icon="trash"
            disabled={draftScene.entities.length <= 1}
            onclick={() => (draftScene.entities = draftScene.entities.filter((_, i) => i !== idx))}
          />
        </div>
      {/each}
    </div>
    <div style="display: flex; justify-content: flex-end; gap: var(--space-2)">
      <Button type="button" variant="ghost" onclick={() => (sceneDialogOpen = false)}>Cancel</Button>
      <Button type="submit" variant="primary" loading={savingScene}>Save scene</Button>
    </div>
  </form>
</Dialog>

<ConfirmDialog
  open={deleteAutoTarget !== null}
  title="Delete automation"
  description={`Remove "${deleteAutoTarget?.name ?? ''}"?`}
  confirmLabel="Delete"
  tone="danger"
  onconfirm={() => {
    const id = deleteAutoTarget?.id;
    deleteAutoTarget = null;
    if (id) void removeAutomation(id);
  }}
  onclose={() => (deleteAutoTarget = null)}
/>

<ConfirmDialog
  open={deleteSceneTarget !== null}
  title="Delete scene"
  description={`Remove "${deleteSceneTarget?.name ?? ''}"?`}
  confirmLabel="Delete"
  tone="danger"
  onconfirm={() => {
    const id = deleteSceneTarget?.id;
    deleteSceneTarget = null;
    if (id) void removeScene(id);
  }}
  onclose={() => (deleteSceneTarget = null)}
/>
