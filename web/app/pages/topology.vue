<script setup lang="ts">
const { topology } = useHomemanager()
const selectedNodeId = ref<string | null>(null)

watch(
  () => topology.value.nodes,
  (nodes) => {
    if (!selectedNodeId.value && nodes.length) {
      selectedNodeId.value = nodes[0]?.id ?? null
    }
  },
  { immediate: true }
)

const selectedNode = computed(() =>
  topology.value.nodes.find(n => n.id === selectedNodeId.value) || topology.value.nodes[0] || null
)

const nodeLinks = computed(() => {
  if (!selectedNode.value) return []
  const id = selectedNode.value.id
  return topology.value.links.filter(l => l.from === id || l.to === id)
})
</script>

<template>
  <div style="display: flex; flex: 1; min-width: 0; min-height: 0">
    <div class="u-main-col">
      <KPageHeader
        :breadcrumbs="[{ label: 'Mesh' }]"
        title="Protocol topology"
        :meta="[
          { value: topology.nodes.length, label: 'nodes' },
          { value: topology.links.length, label: 'links' },
          { value: topology.zones.length, label: 'fabrics' }
        ]"
      />
      <div style="padding: 0 24px 24px">
        <KTopology
          :graph="topology"
          :selected-id="selectedNode?.id"
          @select-node="id => (selectedNodeId = id)"
        />
      </div>
    </div>

    <KInspector
      v-if="selectedNode"
      :title="selectedNode.name"
      :subtitle="`${selectedNode.kind_label} · ${selectedNode.addr}`"
    >
      <template v-if="selectedNode.status" #status>
        <KStatus :tone="selectedNode.status.tone">{{ selectedNode.status.label }}</KStatus>
      </template>

      <section class="u-section">
        <div class="u-section-head">
          <h3 class="u-section-title">Node</h3>
        </div>
        <dl class="u-kv">
          <dt>Protocol</dt>
          <dd class="is-mono">{{ selectedNode.protocol }}</dd>
          <dt>Facts</dt>
          <dd>{{ selectedNode.facts }}</dd>
        </dl>
      </section>

      <section class="u-section">
        <div class="u-section-head">
          <h3 class="u-section-title">Links</h3>
        </div>
        <dl class="u-kv">
          <template v-for="(l, i) in nodeLinks" :key="i">
            <dt>{{ l.from === selectedNode.id ? l.to : l.from }}</dt>
            <dd class="is-mono">{{ l.rate }}</dd>
          </template>
        </dl>
      </section>
    </KInspector>
  </div>
</template>
