<script lang="ts">
  import {
    Button,
    Callout,
    Inspector,
    PageHeader,
    Segmented,
    Status,
    Switch,
    Table,
    Timeline,
    registerHotkey,
    type TableColumn,
    type TimelineItem
  } from '@aelytud/kronos-ui';
  import { configApi } from '$lib/api/homemanager.js';
  import {
    activateScene,
    getAutomations,
    getRuns,
    getScenes,
    refreshAll,
    toggleAutomation,
    triggerAutomation
  } from '$lib/state/home.svelte.js';
  import type { AutomationItem } from '$lib/types/homemanager.js';

  type AutomationRow = AutomationItem & {
    triggers_count: number;
    actions_count: number;
  } & Record<string, unknown>;

  let tab = $state('automations');
  let selectedAutoId = $state<string | null>(null);
  let yamlFile = $state('automations');
  let yamlContent = $state('');
  let yamlMessage = $state<string | null>(null);
  let yamlError = $state<string | null>(null);
  let savingYaml = $state(false);

  const automations = $derived(getAutomations());
  const runs = $derived(getRuns());
  const scenes = $derived(getScenes());

  $effect(() => {
    if (!selectedAutoId && automations[0]) {
      selectedAutoId = automations[0].id;
    }
  });

  const selectedAuto = $derived<AutomationItem | null>(
    automations.find((a) => a.id === selectedAutoId) || automations[0] || null
  );

  async function loadYamlFile(name: string): Promise<void> {
    yamlError = null;
    yamlMessage = null;
    try {
      const res = await configApi.getYaml(name);
      yamlContent = res.yaml;
    } catch (err) {
      yamlError = err instanceof Error ? err.message : 'Could not load YAML file.';
    }
  }

  $effect(() => {
    if (tab === 'yaml') {
      void loadYamlFile(yamlFile);
    }
  });

  async function saveYaml(): Promise<void> {
    savingYaml = true;
    yamlError = null;
    yamlMessage = null;
    try {
      await configApi.saveYaml(yamlFile, yamlContent);
      await refreshAll();
      yamlMessage = `Validated and reloaded ${yamlFile}.yaml`;
    } catch (err) {
      yamlError = err instanceof Error ? err.message : 'YAML validation failed.';
    } finally {
      savingYaml = false;
    }
  }

  $effect(() => {
    const off = registerHotkey(
      'mod+s',
      () => {
        void saveYaml();
      },
      {
        label: 'Validate & save YAML',
        group: 'Actions',
        inInput: true,
        when: () => tab === 'yaml'
      }
    );
    return off;
  });

  const columns: TableColumn<AutomationRow>[] = [
    { key: 'name', label: 'Automation', sortable: true, render: nameCell },
    { key: 'id', label: 'ID', mono: true, muted: true },
    { key: 'triggers_count', label: 'Triggers', num: true, muted: true },
    { key: 'actions_count', label: 'Actions', num: true, muted: true },
    { key: 'enabled', label: 'State', width: '110px', render: enabledCell }
  ];

  const rows = $derived<AutomationRow[]>(
    automations.map((a) => ({
      ...a,
      triggers_count: a.triggers.length,
      actions_count: a.actions.length
    }))
  );

  const recentRunsTimeline = $derived<TimelineItem[]>(
    runs
      .filter((r) => r.automation_id === selectedAuto?.id)
      .slice(0, 8)
      .map((r) => ({
        time: r.executed_at.slice(11, 16),
        title: r.trigger_source,
        detail: r.detail,
        tone: r.status === 'ok' ? 'success' : 'warning'
      }))
  );
</script>

{#snippet nameCell(row: AutomationRow)}
  <span class="u-name">{row.name}</span>
{/snippet}

{#snippet enabledCell(row: AutomationRow)}
  <Status tone={row.enabled ? 'success' : undefined}>
    {row.enabled ? 'Enabled' : 'Disabled'}
  </Status>
{/snippet}

<div style="display: flex; flex: 1; min-width: 0; min-height: 0">
  <div class="u-main-col">
    <PageHeader
      breadcrumbs={[{ label: 'Automation' }]}
      title="Automations & YAML"
      meta={[
        { value: automations.length, label: 'automations' },
        { value: scenes.length, label: 'scenes' },
        { value: runs.length, label: 'recent runs' }
      ]}
      tabs={[
        { value: 'automations', label: 'Automations', count: automations.length },
        { value: 'scenes', label: 'Scenes', count: scenes.length },
        { value: 'yaml', label: 'YAML Config' }
      ]}
      activeTab={tab}
      ontabchange={(next) => {
        tab = next;
      }}
    >
      {#snippet actions()}
        {#if tab === 'yaml'}
          <Button
            variant="primary"
            shortcut="mod+s"
            loading={savingYaml}
            onclick={saveYaml}
          >
            Validate & save
          </Button>
        {:else}
          <Button variant="primary" onclick={() => (tab = 'yaml')}>Edit YAML</Button>
        {/if}
      {/snippet}
    </PageHeader>

    <div class="u-main-body">
      {#if tab === 'automations'}
        <Table
          {columns}
          {rows}
          selected={selectedAuto?.id ?? null}
          onrowclick={(r) => {
            selectedAutoId = r.id;
          }}
        >
          {#snippet rowActions(row)}
            <Button
              size="sm"
              variant="ghost"
              icon="power"
              onclick={() => void triggerAutomation(row.id)}
            >
              Run
            </Button>
          {/snippet}
        </Table>
      {:else if tab === 'scenes'}
        <div class="h-control-stack">
          {#each scenes as sc (sc.id)}
            <div class="u-card">
              <div class="u-card-row">
                <div>
                  <div class="u-card-title">{sc.name}</div>
                  <div class="u-card-desc">{sc.description}</div>
                </div>
                <Button
                  size="sm"
                  variant="primary"
                  icon="power"
                  onclick={() => void activateScene(sc.id)}
                >
                  Activate
                </Button>
              </div>
            </div>
          {/each}
        </div>
      {:else}
        <div class="u-toolbar">
          <Segmented
            value={yamlFile}
            items={[
              { value: 'automations', label: 'automations.yaml' },
              { value: 'scenes', label: 'scenes.yaml' },
              { value: 'areas', label: 'areas.yaml' },
              { value: 'homemanager', label: 'homemanager.yaml' }
            ]}
            onchange={(next) => {
              yamlFile = next;
            }}
          />
          <span class="u-spacer"></span>
          <Button size="sm" variant="ghost" onclick={() => void loadYamlFile(yamlFile)}>
            Reload
          </Button>
        </div>

        {#if yamlError}
          <Callout tone="danger" word="Error">{yamlError}</Callout>
        {:else if yamlMessage}
          <Callout tone="success" word="Saved">{yamlMessage}</Callout>
        {/if}

        <textarea bind:value={yamlContent} class="h-yaml-editor" spellcheck="false"></textarea>
      {/if}
    </div>
  </div>

  {#if selectedAuto && tab === 'automations'}
    <Inspector title={selectedAuto.name} subtitle={selectedAuto.id}>
      {#snippet status()}
        <Status tone={selectedAuto.enabled ? 'success' : undefined}>
          {selectedAuto.enabled ? 'Enabled' : 'Disabled'}
        </Status>
      {/snippet}

      {#snippet actions()}
        <Button size="sm" icon="power" onclick={() => void triggerAutomation(selectedAuto.id)}>
          Run now
        </Button>
      {/snippet}

      <p class="u-page-desc" style="margin: 0">{selectedAuto.description}</p>

      <Switch
        checked={selectedAuto.enabled}
        label="Automation active"
        description="Persists back to config/automations.yaml"
        onchange={(on) => void toggleAutomation(selectedAuto.id, on)}
      />

      <section class="u-section">
        <div class="u-section-head">
          <h3 class="u-section-title">Recent executions</h3>
        </div>
        <Timeline dense items={recentRunsTimeline} />
      </section>
    </Inspector>
  {/if}
</div>
