<script setup lang="ts">
import type { DeviceItem, EntityItem } from '~/composables/useHomemanager'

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

const { areas, devices, entities, overview, sendCommand, refreshAll } = useHomemanager()

const filterText = ref('')
const areaFilter = ref('all')
const protocolFilter = ref('all')
const selectedDeviceId = ref<string | null>(null)
const pendingEntity = ref<string | null>(null)

watch(
  devices,
  (list) => {
    if (!selectedDeviceId.value && list.length) {
      selectedDeviceId.value = list[0]?.id ?? null
    }
  },
  { immediate: true }
)

const areaMap = computed(() => {
  const m = new Map<string, string>()
  for (const a of areas.value) m.set(a.id, a.name)
  return m
})

const filteredDevices = computed(() => {
  const q = filterText.value.trim().toLowerCase()
  return devices.value.filter((d) => {
    if (areaFilter.value !== 'all' && d.area_id !== areaFilter.value) return false
    if (protocolFilter.value !== 'all' && d.protocol !== protocolFilter.value) return false
    if (q && !`${d.name} ${d.manufacturer} ${d.model} ${d.protocol} ${d.ieee_or_node_id}`.toLowerCase().includes(q)) {
      return false
    }
    return true
  })
})

const selectedDevice = computed<DeviceItem | null>(
  () => devices.value.find(d => d.id === selectedDeviceId.value) || filteredDevices.value[0] || null
)

const deviceEntities = computed<EntityItem[]>(() => {
  if (!selectedDevice.value) return []
  return entities.value.filter(e => e.device_id === selectedDevice.value?.id)
})

function primaryStateFor(deviceId: string) {
  const ents = entities.value.filter(e => e.device_id === deviceId)
  const first = ents[0]
  if (!first) return '–'
  return first.unit ? `${first.state} ${first.unit}` : first.state
}

const columns: TableColumn<DeviceItem>[] = [
  { key: 'name', label: 'Name', sortable: true },
  { key: 'area_id', label: 'Area', muted: true, sortable: true },
  { key: 'protocol', label: 'Protocol', mono: true, muted: true, sortable: true },
  { key: 'model', label: 'Model', muted: true },
  { key: 'lqi', label: 'LQI', num: true, muted: true, sortable: true },
  { key: 'primary', label: 'State', mono: true },
  { key: 'status', label: 'Status', width: '110px', sortable: true }
]

const tableRows = computed(() =>
  filteredDevices.value.map(d => ({
    ...d,
    area_name: d.area_id ? areaMap.value.get(d.area_id) || d.area_id : 'Unassigned',
    primary: primaryStateFor(d.id)
  }))
)

function toneFor(status: string) {
  if (status === 'online') return 'success'
  if (status === 'degraded' || status === 'pairing') return 'warning'
  return 'danger'
}

useHotkeys([
  {
    combo: 'j',
    label: 'Next device',
    group: 'Navigation',
    handler: () => {
      const list = filteredDevices.value
      if (!list.length) return
      const idx = list.findIndex(d => d.id === selectedDevice.value?.id)
      selectedDeviceId.value = list[(idx + 1) % list.length]?.id ?? null
    }
  },
  {
    combo: 'k',
    label: 'Previous device',
    group: 'Navigation',
    handler: () => {
      const list = filteredDevices.value
      if (!list.length) return
      const idx = list.findIndex(d => d.id === selectedDevice.value?.id)
      selectedDeviceId.value = list[(idx - 1 + list.length) % list.length]?.id ?? null
    }
  }
])

async function toggleEntity(ent: EntityItem, on: boolean) {
  pendingEntity.value = ent.id
  try {
    await sendCommand(ent.id, on ? 'turn_on' : 'turn_off')
  } finally {
    pendingEntity.value = null
  }
}

async function setEntityNumeric(ent: EntityItem, val: number) {
  const action =
    ent.domain === 'climate'
      ? 'set_temperature'
      : ent.domain === 'cover'
        ? 'set_position'
        : 'set_brightness'
  const key =
    ent.domain === 'climate' ? 'temperature' : ent.domain === 'cover' ? 'position' : 'brightness'
  await sendCommand(ent.id, action, { [key]: val })
}

async function toggleLock(ent: EntityItem) {
  const action = ent.state === 'locked' ? 'unlock' : 'lock'
  await sendCommand(ent.id, action)
}
</script>

<template>
  <div style="display: flex; flex: 1; min-width: 0; min-height: 0">
    <div class="u-main-col">
      <KPageHeader
        :breadcrumbs="[{ label: 'Devices' }]"
        title="Devices & entities"
        :meta="[
          { value: devices.length, label: 'devices' },
          { value: entities.length, label: 'entities' },
          { value: overview?.summary.degraded || 0, label: 'degraded', tone: (overview?.summary.degraded || 0) > 0 ? 'warning' : 'success' }
        ]"
      >
        <template #actions>
          <KButton icon="refresh" @click="refreshAll()">Refresh</KButton>
          <KButton variant="primary" shortcut="g b" @click="navigateTo('/bridges')">
            Pair device
          </KButton>
        </template>
      </KPageHeader>

      <div class="u-main-body">
        <div class="u-toolbar">
          <KInput v-model="filterText" icon="search" placeholder="Filter devices" hotkey="/" />
          <KSegmented
            v-model="protocolFilter"
            :items="[
              { value: 'all', label: 'All' },
              { value: 'matter', label: 'Matter' },
              { value: 'zigbee', label: 'Zigbee' },
              { value: 'zwave', label: 'Z-Wave' },
              { value: 'esphome', label: 'ESPHome' }
            ]"
          />
          <span class="u-spacer" />
          <KSegmented
            v-model="areaFilter"
            :items="[
              { value: 'all', label: 'All areas' },
              ...areas.map(a => ({ value: a.id, label: a.name }))
            ]"
          />
        </div>

        <KTable
          :columns="columns"
          :rows="tableRows"
          :selected-id="selectedDevice?.id"
          :default-sort="{ key: 'name', dir: 'asc' }"
          @select="row => (selectedDeviceId = row.id)"
        >
          <template #cell-name="{ row }">
            <span class="u-name">{{ row.name }}</span>
          </template>
          <template #cell-area_id="{ row }">
            {{ row.area_name }}
          </template>
          <template #cell-lqi="{ value }">
            {{ value != null ? value : '–' }}
          </template>
          <template #cell-status="{ value }">
            <KStatus :tone="toneFor(value)">{{ value }}</KStatus>
          </template>
        </KTable>
      </div>
    </div>

    <KInspector
      v-if="selectedDevice"
      :title="selectedDevice.name"
      :subtitle="`${selectedDevice.protocol} · ${selectedDevice.ieee_or_node_id}`"
    >
      <template #status>
        <KStatus :tone="toneFor(selectedDevice.status)">{{ selectedDevice.status }}</KStatus>
      </template>

      <div v-if="selectedDevice.status === 'degraded'" class="u-callout">
        <span class="u-callout-word">
          <KStatus tone="warning">LQI {{ selectedDevice.lqi }}</KStatus>
        </span>
        <span class="u-callout-text">Weak mesh link detected. Check router placement in Topology.</span>
      </div>

      <section class="u-section">
        <div class="u-section-head">
          <h3 class="u-section-title">Controls</h3>
        </div>
        <div class="h-control-stack">
          <div v-for="ent in deviceEntities" :key="ent.id" class="u-card">
            <div class="u-card-row">
              <span class="u-card-title">{{ ent.name }}</span>
              <span class="u-mono">{{ ent.state }}{{ ent.unit ? ` ${ent.unit}` : '' }}</span>
            </div>
            <span class="u-card-desc u-mono">{{ ent.id }}</span>

            <div v-if="ent.capabilities.includes('on_off')" style="margin-top: 8px">
              <KSwitch
                :model-value="ent.state === 'on'"
                :disabled="pendingEntity === ent.id"
                label="Power"
                @change="on => toggleEntity(ent, on)"
              />
            </div>

            <div v-if="ent.capabilities.includes('brightness')" style="margin-top: 8px">
              <KSlider
                :model-value="Number(ent.attributes?.brightness ?? ent.numeric_value ?? 0)"
                label="Brightness"
                unit="%"
                :min="0"
                :max="100"
                @commit="val => setEntityNumeric(ent, val)"
              />
            </div>

            <div v-if="ent.capabilities.includes('position')" style="margin-top: 8px">
              <KSlider
                :model-value="Number(ent.attributes?.position ?? ent.numeric_value ?? 0)"
                label="Position"
                unit="%"
                :min="0"
                :max="100"
                @commit="val => setEntityNumeric(ent, val)"
              />
            </div>

            <div v-if="ent.capabilities.includes('temperature')" style="margin-top: 8px">
              <KSlider
                :model-value="Number(ent.attributes?.target_temp ?? ent.numeric_value ?? 21)"
                label="Target"
                unit="°C"
                :min="15"
                :max="28"
                :step="0.5"
                @commit="val => setEntityNumeric(ent, val)"
              />
            </div>

            <div v-if="ent.capabilities.includes('lock')" style="margin-top: 8px">
              <KButton size="sm" @click="toggleLock(ent)">
                {{ ent.state === 'locked' ? 'Unlock door' : 'Lock door' }}
              </KButton>
            </div>
          </div>
        </div>
      </section>

      <section class="u-section">
        <div class="u-section-head">
          <h3 class="u-section-title">Hardware</h3>
        </div>
        <dl class="u-kv">
          <dt>Manufacturer</dt>
          <dd>{{ selectedDevice.manufacturer }}</dd>
          <dt>Model</dt>
          <dd>{{ selectedDevice.model }}</dd>
          <dt>Firmware</dt>
          <dd class="is-mono">{{ selectedDevice.sw_version }}</dd>
          <dt>Bridge</dt>
          <dd class="is-mono">{{ selectedDevice.bridge_id }}</dd>
          <dt v-if="selectedDevice.battery_pct != null">Battery</dt>
          <dd v-if="selectedDevice.battery_pct != null">{{ selectedDevice.battery_pct }} %</dd>
        </dl>
      </section>
    </KInspector>
  </div>
</template>
