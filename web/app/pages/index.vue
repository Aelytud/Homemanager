<script setup lang="ts">
const { overview, scenes, refreshOverview, activateScene } = useHomemanager()
const range = ref('24h')
const busyScene = ref<string | null>(null)

watch(range, async (next) => {
  await refreshOverview(next)
})

const meta = computed(() => {
  const s = overview.value?.summary
  if (!s) return []
  return [
    { value: s.devices, label: 'devices' },
    { value: s.entities, label: 'entities' },
    { value: s.active_lights, label: 'lights on' },
    {
      value: s.degraded,
      label: 'degraded',
      tone: s.degraded > 0 ? ('warning' as const) : ('success' as const)
    }
  ]
})

const powerSeries = computed(() => {
  const t = overview.value?.telemetry
  if (!t) return []
  return [
    { name: 'Power draw', data: t.current_w },
    { name: 'Yesterday', data: t.yesterday_w, muted: true }
  ]
})

async function runScene(id: string) {
  busyScene.value = id
  try {
    await activateScene(id)
    await refreshOverview(range.value)
  } finally {
    busyScene.value = null
  }
}
</script>

<template>
  <div class="u-main-col">
    <KPageHeader
      :breadcrumbs="[{ label: 'Home' }]"
      title="Home overview"
      :meta="meta"
    >
      <template #actions>
        <KSegmented
          v-model="range"
          :items="[
            { value: '1h', label: '1h' },
            { value: '24h', label: '24h' },
            { value: '7d', label: '7d' },
            { value: '30d', label: '30d' }
          ]"
        />
        <KButton variant="primary" shortcut="g d" @click="navigateTo('/devices')">
          Devices
        </KButton>
      </template>
    </KPageHeader>

    <div class="u-board" style="grid-template-columns: 2fr 1fr">
      <KPanel title="Total power draw" :aside="`${Math.round(overview?.telemetry.current_power_w || 0)} W`">
        <KAreaChart
          :series="powerSeries"
          :labels="overview?.telemetry.labels || []"
          unit="W"
          :thresholds="[{ value: 450, tone: 'warning', label: '450 W' }]"
        />
      </KPanel>

      <KPanel title="Key metrics">
        <KMetricList :items="overview?.key_metrics || []" />
      </KPanel>

      <KPanel title="Energy by hour">
        <KBarChart
          :data="overview?.telemetry.hourly_kwh || []"
          series="Consumption"
          unit="kWh"
        />
      </KPanel>

      <KPanel title="Power by area">
        <KBarList :items="overview?.telemetry.by_area || []" />
      </KPanel>

      <KPanel title="Bridge availability, 60 days">
        <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 20px 32px">
          <KUptimeBar
            v-for="u in overview?.uptime || []"
            :key="u.id"
            :label="u.label"
            :percent="u.percent"
            :days="u.days"
          />
        </div>
      </KPanel>

      <KPanel title="Quick scenes">
        <div class="h-control-stack">
          <div class="h-scene-strip">
            <KButton
              v-for="sc in scenes"
              :key="sc.id"
              :loading="busyScene === sc.id"
              icon="play"
              @click="runScene(sc.id)"
            >
              {{ sc.name }}
            </KButton>
          </div>
          <p class="u-page-desc">
            Scenes apply across Matter, Zigbee, Z-Wave, and ESPHome entities atomically via the Rust event bus.
          </p>
        </div>
      </KPanel>

      <KPanel title="Recent activity" style="grid-column: 1 / -1">
        <KTimeline :items="overview?.timeline || []" dense />
      </KPanel>
    </div>
  </div>
</template>
