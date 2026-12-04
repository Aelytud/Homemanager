<script setup lang="ts">
import type { BridgeItem } from '~/composables/useHomemanager'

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

const { bridges, startPairing, refreshAll } = useHomemanager()

const pairOpen = ref(false)
const activeBridge = ref<BridgeItem | null>(null)
const pairCode = ref('')
const pairResult = ref<string | null>(null)
const pairError = ref<string | null>(null)
const pairing = ref(false)

const columns: TableColumn<BridgeItem>[] = [
  { key: 'name', label: 'Bridge', sortable: true },
  { key: 'kind', label: 'Official implementation', mono: true, muted: true },
  { key: 'endpoint', label: 'Endpoint', mono: true, muted: true },
  { key: 'version', label: 'Version', mono: true, muted: true },
  { key: 'status', label: 'State', width: '110px' }
]

function toneFor(b: BridgeItem) {
  if (!b.enabled) return null
  if (b.status === 'online') return 'success'
  if (b.status === 'degraded' || b.status === 'pairing') return 'warning'
  return 'danger'
}

function openPair(b: BridgeItem) {
  activeBridge.value = b
  pairCode.value = ''
  pairResult.value = null
  pairError.value = null
  pairOpen.value = true
}

async function submitPair() {
  if (!activeBridge.value) return
  pairing.value = true
  pairError.value = null
  pairResult.value = null
  try {
    const res = await startPairing(activeBridge.value.id, pairCode.value)
    pairResult.value = res.pairing.message
  } catch (err: any) {
    pairError.value = err?.data?.message || err?.data?.error || 'Could not start pairing.'
  } finally {
    pairing.value = false
  }
}
</script>

<template>
  <div class="u-main-col">
    <KPageHeader
      :breadcrumbs="[{ label: 'Protocols' }]"
      title="Official protocol bridges"
      description="Homemanager connects directly to upstream official protocol servers via WebSocket RPC, MQTT, and ESPHome Native TCP."
      :meta="[
        { value: bridges.filter(b => b.enabled).length, label: 'enabled' },
        { value: bridges.filter(b => b.status === 'online').length, label: 'online', tone: 'success' }
      ]"
    >
      <template #actions>
        <KButton icon="refresh" @click="refreshAll()">Refresh</KButton>
      </template>
    </KPageHeader>

    <div class="u-main-body">
      <KTable :columns="columns" :rows="bridges" @select="openPair">
        <template #cell-name="{ row }">
          <span class="u-name">{{ row.name }}</span>
        </template>
        <template #cell-status="{ row }">
          <KStatus :tone="toneFor(row)">
            {{ row.enabled ? row.status : 'Disabled' }}
          </KStatus>
        </template>
        <template #actions="{ row }">
          <KButton size="sm" variant="ghost" @click="openPair(row)">Pair</KButton>
        </template>
      </KTable>
    </div>

    <KDialog
      :open="pairOpen"
      :title="`Pair via ${activeBridge?.name || 'bridge'}`"
      :description="activeBridge?.detail"
      @close="pairOpen = false"
    >
      <KInput
        v-if="activeBridge?.id === 'matter' || activeBridge?.id === 'esphome'"
        v-model="pairCode"
        :label="activeBridge?.id === 'matter' ? 'Matter setup code or QR payload' : 'ESPHome host IP'"
        :placeholder="activeBridge?.id === 'matter' ? 'MT:Y.K9042C00KA0648G00' : '10.10.20.51'"
        mono
      />
      <p v-else class="u-page-desc" style="margin: 0">
        Opens join/inclusion mode on the official {{ activeBridge?.kind }} server for 120 seconds.
      </p>

      <div v-if="pairError" class="u-callout">
        <span class="u-callout-word"><KStatus tone="danger">Blocked</KStatus></span>
        <span class="u-callout-text">{{ pairError }}</span>
      </div>
      <div v-else-if="pairResult" class="u-callout">
        <span class="u-callout-word"><KStatus tone="success">Ready</KStatus></span>
        <span class="u-callout-text">{{ pairResult }}</span>
      </div>

      <template #footer>
        <KButton variant="ghost" @click="pairOpen = false">Close</KButton>
        <KButton variant="primary" :loading="pairing" @click="submitPair">
          Start pairing
        </KButton>
      </template>
    </KDialog>
  </div>
</template>
