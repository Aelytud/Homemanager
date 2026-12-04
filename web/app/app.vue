<script setup lang="ts">
interface CommandGroup {
  title: string
  items: Array<{ label: string; hint?: string; shortcut?: string; run: () => void }>
}

const route = useRoute()
const router = useRouter()
const { initTheme } = useTheme()
const { user, checked, fetchMe, logout } = useAuth()
const { overview, entities, scenes, bridges, wsConnected, refreshAll, activateScene, connectWs } = useHomemanager()

const clock = ref('')
let clockTimer: ReturnType<typeof setInterval> | null = null

function updateClock() {
  const d = new Date()
  clock.value = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}

onMounted(async () => {
  initTheme()
  updateClock()
  clockTimer = setInterval(updateClock, 15000)

  if (route.path !== '/login') {
    const me = await fetchMe()
    if (!me) {
      await router.replace('/login')
      return
    }
    await refreshAll()
    connectWs()
  }
})

onUnmounted(() => {
  if (clockTimer) clearInterval(clockTimer)
})

useHotkeys([
  { combo: 'g o', label: 'Overview', group: 'Navigation', handler: () => router.push('/') },
  { combo: 'g d', label: 'Devices & entities', group: 'Navigation', handler: () => router.push('/devices') },
  { combo: 'g a', label: 'Automations & YAML', group: 'Navigation', handler: () => router.push('/automations') },
  { combo: 'g t', label: 'Mesh topology', group: 'Navigation', handler: () => router.push('/topology') },
  { combo: 'g b', label: 'Protocol bridges', group: 'Navigation', handler: () => router.push('/bridges') },
  { combo: 'g l', label: 'Event logs', group: 'Navigation', handler: () => router.push('/logs') },
  { combo: 'g s', label: 'Settings', group: 'Navigation', handler: () => router.push('/settings') }
])

const railItems = computed(() => [
  { icon: 'home', label: 'Overview', to: '/', active: route.path === '/' },
  {
    icon: 'server',
    label: 'Devices',
    to: '/devices',
    active: route.path === '/devices',
    alert: (overview.value?.summary.degraded || 0) > 0
  },
  { icon: 'activity', label: 'Automations', to: '/automations', active: route.path === '/automations' },
  { icon: 'network', label: 'Topology', to: '/topology', active: route.path === '/topology' },
  { icon: 'box', label: 'Bridges', to: '/bridges', active: route.path === '/bridges' },
  { icon: 'terminal', label: 'Logs', to: '/logs', active: route.path === '/logs' }
])

const statusLeft = computed(() => [
  { text: '1:overview', to: '/', active: route.path === '/' },
  { text: '2:devices', to: '/devices', active: route.path === '/devices' },
  { text: '3:automations', to: '/automations', active: route.path === '/automations' },
  { text: '4:topology', to: '/topology', active: route.path === '/topology' },
  { text: '5:bridges', to: '/bridges', active: route.path === '/bridges' },
  { text: '6:logs', to: '/logs', active: route.path === '/logs' }
])

const statusRight = computed(() => {
  const segs: Array<{ text: string; tone?: 'success' | 'warning' | 'danger' | 'info' }> = []
  const degraded = overview.value?.summary.degraded || 0
  if (degraded > 0) {
    segs.push({ text: `${degraded} degraded`, tone: 'warning' })
  }
  const power = overview.value?.telemetry.current_power_w
  if (power != null) {
    segs.push({ text: `${Math.round(power)} W` })
  }
  segs.push({
    text: wsConnected.value ? 'ws live' : 'ws offline',
    tone: wsConnected.value ? 'success' : 'warning'
  })
  segs.push({ text: clock.value })
  return segs
})

const commandGroups = computed<CommandGroup[]>(() => [
  {
    title: 'Go to',
    items: [
      { label: 'Overview', shortcut: 'g o', run: () => router.push('/') },
      { label: 'Devices & Entities', shortcut: 'g d', run: () => router.push('/devices') },
      { label: 'Automations & YAML', shortcut: 'g a', run: () => router.push('/automations') },
      { label: 'Mesh Topology', shortcut: 'g t', run: () => router.push('/topology') },
      { label: 'Protocol Bridges', shortcut: 'g b', run: () => router.push('/bridges') },
      { label: 'Live Logs', shortcut: 'g l', run: () => router.push('/logs') },
      { label: 'Settings & Appearance', shortcut: 'g s', run: () => router.push('/settings') }
    ]
  },
  {
    title: 'Scenes',
    items: scenes.value.map(s => ({
      label: `Activate ${s.name}`,
      hint: s.description,
      run: () => activateScene(s.id)
    }))
  },
  {
    title: 'System',
    items: [
      { label: 'Refresh telemetry', run: () => refreshAll() },
      {
        label: 'Sign out',
        run: async () => {
          await logout()
          await router.push('/login')
        }
      }
    ]
  }
])

function openCommandMenu() {
  window.dispatchEvent(new Event('kronos:command'))
}

const isLogin = computed(() => route.path === '/login')
const showSidebar = computed(() => route.path === '/devices' || route.path === '/automations')
const activeBridgeAlert = computed(() => bridges.value.some(b => b.enabled && b.status === 'degraded'))
</script>

<template>
  <NuxtPage v-if="isLogin" />
  <div v-else :class="['u-app', !showSidebar && 'no-sidebar']">
    <aside class="u-rail">
      <NuxtLink to="/" class="u-rail-logo" title="Homemanager">
        <svg class="u-logo" viewBox="0 0 22 22" aria-label="Homemanager">
          <rect x="2" y="2" width="18" height="18" rx="4" fill="none" stroke="currentColor" stroke-width="1.5" />
          <rect x="2" y="17" width="7" height="3" rx="1" fill="var(--accent)" />
          <path d="M7 7v8M15 7v8M7 11h8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
        </svg>
      </NuxtLink>
      <nav class="u-rail-items" aria-label="Primary">
        <NuxtLink
          v-for="item in railItems"
          :key="item.to"
          :to="item.to"
          :class="['u-rail-item', item.active && 'is-active']"
          :title="item.label"
          :aria-label="item.label"
        >
          <KIcon :name="item.icon" />
          <span v-if="item.alert || (item.to === '/bridges' && activeBridgeAlert)" class="u-rail-alert" />
        </NuxtLink>
      </nav>
      <div class="u-rail-foot">
        <NuxtLink
          to="/settings"
          :class="['u-rail-item', route.path === '/settings' && 'is-active']"
          title="Settings"
          aria-label="Settings"
        >
          <KIcon name="settings" />
        </NuxtLink>
      </div>
    </aside>

    <aside v-if="showSidebar" class="u-sidebar">
      <div class="u-sidebar-head">
        <button type="button" class="u-switcher" @click="openCommandMenu">
          <span class="u-wordmark">homemanager</span>
          <span class="u-switcher-sub">{{ overview?.summary.storage || 'home' }}</span>
          <KIcon name="chevrons-up-down" />
        </button>
      </div>
      <div class="u-sidebar-body">
        <div class="u-nav-group">
          <button type="button" class="u-nav-item" style="border: 0; background: transparent; cursor: pointer" @click="openCommandMenu">
            <span class="u-nav-label">Command menu</span>
            <span class="u-kbd">⌘K</span>
          </button>
          <NuxtLink to="/devices" :class="['u-nav-item', route.path === '/devices' && 'is-active']">
            <span class="u-nav-label">Devices</span>
            <span class="u-count">{{ overview?.summary.devices ?? 0 }}</span>
          </NuxtLink>
          <NuxtLink to="/automations" :class="['u-nav-item', route.path === '/automations' && 'is-active']">
            <span class="u-nav-label">Automations</span>
            <span class="u-count">{{ overview?.summary.automations ?? 0 }}</span>
          </NuxtLink>
        </div>
        <div class="u-nav-group">
          <div class="u-nav-group-title">Protocols</div>
          <NuxtLink to="/bridges" class="u-nav-item">
            <span class="u-nav-label">Matter · Zigbee · Z-Wave</span>
          </NuxtLink>
          <NuxtLink to="/topology" class="u-nav-item">
            <span class="u-nav-label">Mesh topology</span>
          </NuxtLink>
          <NuxtLink to="/logs" class="u-nav-item">
            <span class="u-nav-label">Event logs</span>
          </NuxtLink>
        </div>
      </div>
      <div class="u-sidebar-foot">
        <NuxtLink to="/settings" class="u-user" style="text-decoration: none">
          <span class="u-user-name">{{ user?.display_name || (checked ? 'Administrator' : 'Loading') }}</span>
          <span class="u-user-sub">{{ user?.email || `${entities.length} entities` }}</span>
        </NuxtLink>
      </div>
    </aside>

    <main class="u-main">
      <NuxtPage />
    </main>

    <KStatusLine session="homemanager" :left="statusLeft" :right="statusRight" />
    <KCommandMenu :groups="commandGroups" />
    <KShortcutHelp />
    <KToast />
  </div>
</template>
