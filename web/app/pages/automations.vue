<script setup lang="ts">
import type { AutomationItem } from '~/composables/useHomemanager'

interface TableColumn<R = any> {
  key: string
  label: string
  width?: string
  mono?: boolean
  muted?: boolean
  num?: boolean
  sortable?: boolean
  sortValue?: (row: R) => string | number
}

const { automations, runs, scenes, toggleAutomation, triggerAutomation, activateScene, refreshAll } = useHomemanager()

const tab = ref('automations')
const selectedAutoId = ref<string | null>(null)
const yamlFile = ref('automations')
const yamlContent = ref('')
const yamlMessage = ref<string | null>(null)
const yamlError = ref<string | null>(null)
const savingYaml = ref(false)

watch(
  automations,
  (list) => {
    if (!selectedAutoId.value && list.length) selectedAutoId.value = list[0]?.id ?? null
  },
  { immediate: true }
)

const selectedAuto = computed<AutomationItem | null>(
  () => automations.value.find(a => a.id === selectedAutoId.value) || automations.value[0] || null
)

async function loadYamlFile(name: string) {
  yamlError.value = null
  yamlMessage.value = null
  try {
    const res = await $fetch<{ name: string; yaml: string }>(`/api/v1/config/${name}`)
    yamlContent.value = res.yaml
  } catch (err: any) {
    yamlError.value = err?.data?.message || err?.data?.error || 'Could not load YAML file.'
  }
}

watch(tab, (next) => {
  if (next === 'yaml' && !yamlContent.value) {
    loadYamlFile(yamlFile.value)
  }
})

watch(yamlFile, (next) => loadYamlFile(next))

async function saveYaml() {
  savingYaml.value = true
  yamlError.value = null
  yamlMessage.value = null
  try {
    await $fetch(`/api/v1/config/${yamlFile.value}`, {
      method: 'PUT',
      body: { yaml: yamlContent.value }
    })
    await refreshAll()
    yamlMessage.value = `Validated and reloaded ${yamlFile.value}.yaml`
  } catch (err: any) {
    yamlError.value = err?.data?.message || err?.data?.error || 'YAML validation failed.'
  } finally {
    savingYaml.value = false
  }
}

const columns: TableColumn<AutomationItem>[] = [
  { key: 'name', label: 'Automation', sortable: true },
  { key: 'id', label: 'ID', mono: true, muted: true },
  { key: 'triggers_count', label: 'Triggers', num: true, muted: true },
  { key: 'actions_count', label: 'Actions', num: true, muted: true },
  { key: 'enabled', label: 'State', width: '110px' }
]

const rows = computed(() =>
  automations.value.map(a => ({
    ...a,
    triggers_count: a.triggers.length,
    actions_count: a.actions.length
  }))
)
</script>

<template>
  <div style="display: flex; flex: 1; min-width: 0; min-height: 0">
    <div class="u-main-col">
      <KPageHeader
        :breadcrumbs="[{ label: 'Automation' }]"
        title="Automations & YAML"
        :meta="[
          { value: automations.length, label: 'automations' },
          { value: scenes.length, label: 'scenes' },
          { value: runs.length, label: 'recent runs' }
        ]"
      >
        <template #actions>
          <KButton
            v-if="tab === 'yaml'"
            variant="primary"
            shortcut="mod+s"
            :loading="savingYaml"
            @click="saveYaml"
          >
            Validate & save
          </KButton>
          <KButton
            v-else
            variant="primary"
            @click="tab = 'yaml'"
          >
            Edit YAML
          </KButton>
        </template>
        <template #tabs>
          <KTabs
            v-model="tab"
            :items="[
              { value: 'automations', label: 'Automations', count: automations.length },
              { value: 'scenes', label: 'Scenes', count: scenes.length },
              { value: 'yaml', label: 'YAML Config' }
            ]"
          />
        </template>
      </KPageHeader>

      <div class="u-main-body">
        <template v-if="tab === 'automations'">
          <KTable
            :columns="columns"
            :rows="rows"
            :selected-id="selectedAuto?.id"
            @select="r => (selectedAutoId = r.id)"
          >
            <template #cell-name="{ row }">
              <span class="u-name">{{ row.name }}</span>
            </template>
            <template #cell-enabled="{ row }">
              <KStatus :tone="row.enabled ? 'success' : null">
                {{ row.enabled ? 'Enabled' : 'Disabled' }}
              </KStatus>
            </template>
            <template #actions="{ row }">
              <KButton size="sm" variant="ghost" icon="play" @click="triggerAutomation(row.id)">
                Run
              </KButton>
            </template>
          </KTable>
        </template>

        <template v-else-if="tab === 'scenes'">
          <div class="h-control-stack">
            <div v-for="sc in scenes" :key="sc.id" class="u-card">
              <div class="u-card-row">
                <div>
                  <div class="u-card-title">{{ sc.name }}</div>
                  <div class="u-card-desc">{{ sc.description }}</div>
                </div>
                <KButton size="sm" variant="primary" icon="play" @click="activateScene(sc.id)">
                  Activate
                </KButton>
              </div>
            </div>
          </div>
        </template>

        <template v-else>
          <div class="u-toolbar">
            <KSegmented
              v-model="yamlFile"
              :items="[
                { value: 'automations', label: 'automations.yaml' },
                { value: 'scenes', label: 'scenes.yaml' },
                { value: 'areas', label: 'areas.yaml' },
                { value: 'homemanager', label: 'homemanager.yaml' }
              ]"
            />
            <span class="u-spacer" />
            <KButton size="sm" variant="ghost" @click="loadYamlFile(yamlFile)">Reload</KButton>
          </div>
          <div v-if="yamlError" class="u-callout">
            <span class="u-callout-word"><KStatus tone="danger">Error</KStatus></span>
            <span class="u-callout-text">{{ yamlError }}</span>
          </div>
          <div v-else-if="yamlMessage" class="u-callout">
            <span class="u-callout-word"><KStatus tone="success">Saved</KStatus></span>
            <span class="u-callout-text">{{ yamlMessage }}</span>
          </div>
          <textarea v-model="yamlContent" class="h-yaml-editor" spellcheck="false" />
        </template>
      </div>
    </div>

    <KInspector
      v-if="selectedAuto && tab === 'automations'"
      :title="selectedAuto.name"
      :subtitle="selectedAuto.id"
    >
      <template #status>
        <KStatus :tone="selectedAuto.enabled ? 'success' : null">
          {{ selectedAuto.enabled ? 'Enabled' : 'Disabled' }}
        </KStatus>
      </template>
      <template #actions>
        <KButton size="sm" icon="play" @click="triggerAutomation(selectedAuto.id)">
          Run now
        </KButton>
      </template>

      <p class="u-page-desc" style="margin: 0">{{ selectedAuto.description }}</p>

      <KSwitch
        :model-value="selectedAuto.enabled"
        label="Automation active"
        description="Persists back to config/automations.yaml"
        @change="on => toggleAutomation(selectedAuto!.id, on)"
      />

      <section class="u-section">
        <div class="u-section-head">
          <h3 class="u-section-title">Recent executions</h3>
        </div>
        <KTimeline
          dense
          :items="runs.filter(r => r.automation_id === selectedAuto?.id).slice(0, 8).map(r => ({
            time: r.executed_at.slice(11, 16),
            title: r.trigger_source,
            detail: r.detail,
            tone: r.status === 'ok' ? 'success' : 'warning'
          }))"
        />
      </section>
    </KInspector>
  </div>
</template>
