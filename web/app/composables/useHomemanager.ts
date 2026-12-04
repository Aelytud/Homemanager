export type Protocol = 'matter' | 'zigbee' | 'zwave' | 'esphome' | 'mqtt' | 'virtual'
export type DeviceStatus = 'online' | 'degraded' | 'offline' | 'pairing'

export interface AreaItem {
  id: string
  name: string
  floor: string
  icon?: string | null
}

export interface DeviceItem {
  id: string
  name: string
  area_id?: string | null
  protocol: Protocol
  bridge_id: string
  manufacturer: string
  model: string
  sw_version: string
  ieee_or_node_id: string
  status: DeviceStatus
  lqi?: number | null
  battery_pct?: number | null
  last_seen: string
}

export interface EntityItem {
  id: string
  device_id: string
  area_id?: string | null
  bridge_id: string
  protocol: Protocol
  name: string
  domain: string
  state: string
  numeric_value?: number | null
  unit?: string | null
  attributes: Record<string, any>
  capabilities: string[]
  last_changed: string
  last_updated: string
}

export interface BridgeItem {
  id: string
  name: string
  protocol: Protocol
  kind: string
  endpoint: string
  enabled: boolean
  status: DeviceStatus
  version: string
  device_count: number
  entity_count: number
  detail: string
  last_updated: string
}

export interface AutomationItem {
  id: string
  name: string
  description: string
  enabled: boolean
  triggers: any[]
  conditions: any[]
  actions: any[]
}

export interface AutomationRunItem {
  id: string
  automation_id: string
  automation_name: string
  trigger_source: string
  status: string
  detail: string
  executed_at: string
}

export interface SceneItem {
  id: string
  name: string
  description: string
  entities: Array<{ entity_id: string; action: string; params: Record<string, any> }>
}

export interface LogLineItem {
  id: number
  time: string
  level: 'debug' | 'info' | 'warn' | 'error'
  source: string
  msg: string
}

export interface TimelineEntry {
  time: string
  title: string
  actor?: string | null
  detail?: string | null
  meta?: string | null
  tone?: 'success' | 'warning' | 'danger' | 'info' | null
  live?: boolean
}

export interface OverviewResponse {
  summary: {
    devices: number
    entities: number
    degraded: number
    active_lights: number
    automations: number
    scenes: number
    storage: string
  }
  telemetry: {
    labels: string[]
    current_w: number[]
    yesterday_w: number[]
    hourly_kwh: Array<{ label: string; tip: string; value: number }>
    by_area: Array<{ label: string; value: number; display: string }>
    current_power_w: number
    energy_today_kwh: number
    energy_delta_pct: number
  }
  key_metrics: Array<any>
  uptime: Array<{ id: string; label: string; percent: string; days: any[] }>
  timeline: TimelineEntry[]
}

export interface TopologyGraph {
  zones: Array<{ x: number; y: number; w: number; h: number; label: string }>
  nodes: Array<{
    id: string
    name: string
    x: number
    y: number
    kind: string
    kind_label: string
    addr: string
    facts: string
    status?: { tone?: 'success' | 'warning' | 'danger' | 'info'; label: string } | null
    meters: Array<{ label: string; value: number }>
    protocol: Protocol
    area_id?: string | null
  }>
  links: Array<{
    from: string
    to: string
    points: [number, number][]
    speed: string
    state: string
    label?: string | null
    ports: [string, string]
    rate: string
    flow?: number | null
  }>
}

export function useHomemanager() {
  const areas = useState<AreaItem[]>('h-areas', () => [])
  const devices = useState<DeviceItem[]>('h-devices', () => [])
  const entities = useState<EntityItem[]>('h-entities', () => [])
  const bridges = useState<BridgeItem[]>('h-bridges', () => [])
  const automations = useState<AutomationItem[]>('h-automations', () => [])
  const runs = useState<AutomationRunItem[]>('h-runs', () => [])
  const scenes = useState<SceneItem[]>('h-scenes', () => [])
  const logs = useState<LogLineItem[]>('h-logs', () => [])
  const overview = useState<OverviewResponse | null>('h-overview', () => null)
  const topology = useState<TopologyGraph>('h-topology', () => ({ zones: [], nodes: [], links: [] }))
  const wsConnected = useState<boolean>('h-ws-ok', () => false)

  let socket: WebSocket | null = null
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null

  async function refreshAll(range = '24h') {
    const [a, d, e, b, au, r, sc, lg, ov, tp] = await Promise.all([
      $fetch<{ areas: AreaItem[] }>('/api/v1/areas'),
      $fetch<{ devices: DeviceItem[] }>('/api/v1/devices'),
      $fetch<{ entities: EntityItem[] }>('/api/v1/entities'),
      $fetch<{ bridges: BridgeItem[] }>('/api/v1/bridges'),
      $fetch<{ automations: AutomationItem[] }>('/api/v1/automations'),
      $fetch<{ runs: AutomationRunItem[] }>('/api/v1/automations/runs'),
      $fetch<{ scenes: SceneItem[] }>('/api/v1/scenes'),
      $fetch<{ lines: LogLineItem[] }>('/api/v1/logs'),
      $fetch<OverviewResponse>(`/api/v1/overview?range=${range}`),
      $fetch<{ topology: TopologyGraph }>('/api/v1/topology')
    ])
    areas.value = a.areas
    devices.value = d.devices
    entities.value = e.entities
    bridges.value = b.bridges
    automations.value = au.automations
    runs.value = r.runs
    scenes.value = sc.scenes
    logs.value = lg.lines
    overview.value = ov
    topology.value = tp.topology
  }

  async function refreshOverview(range = '24h') {
    overview.value = await $fetch<OverviewResponse>(`/api/v1/overview?range=${range}`)
  }

  async function sendCommand(entityId: string, action: string, params: Record<string, any> = {}) {
    const res = await $fetch<{ entity: EntityItem }>(`/api/v1/entities/${encodeURIComponent(entityId)}/command`, {
      method: 'POST',
      body: { action, params }
    })
    const idx = entities.value.findIndex(e => e.id === res.entity.id)
    if (idx >= 0) entities.value[idx] = res.entity
    return res.entity
  }

  async function activateScene(sceneId: string) {
    await $fetch(`/api/v1/scenes/${encodeURIComponent(sceneId)}/activate`, { method: 'POST' })
    const res = await $fetch<{ entities: EntityItem[] }>('/api/v1/entities')
    entities.value = res.entities
  }

  async function toggleAutomation(id: string, enabled: boolean) {
    const res = await $fetch<{ automation: AutomationItem }>(
      `/api/v1/automations/${encodeURIComponent(id)}/toggle`,
      { method: 'POST', body: { enabled } }
    )
    const idx = automations.value.findIndex(a => a.id === id)
    if (idx >= 0) automations.value[idx] = res.automation
  }

  async function triggerAutomation(id: string) {
    const res = await $fetch<{ run: AutomationRunItem }>(
      `/api/v1/automations/${encodeURIComponent(id)}/trigger`,
      { method: 'POST' }
    )
    runs.value = [res.run, ...runs.value].slice(0, 50)
    return res.run
  }

  async function startPairing(bridgeId: string, code?: string, durationSec?: number) {
    return await $fetch<{ pairing: { bridge_id: string; started: boolean; message: string } }>(
      `/api/v1/bridges/${encodeURIComponent(bridgeId)}/pair`,
      { method: 'POST', body: { code: code || null, duration_sec: durationSec || 120 } }
    )
  }

  function connectWs() {
    if (!import.meta.client || socket) return
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:'
    const wsUrl = `${proto}//${location.host}/api/v1/ws`
    socket = new WebSocket(wsUrl)
    socket.onopen = () => {
      wsConnected.value = true
    }
    socket.onclose = () => {
      wsConnected.value = false
      socket = null
      if (!reconnectTimer) {
        reconnectTimer = setTimeout(() => {
          reconnectTimer = null
          connectWs()
        }, 3000)
      }
    }
    socket.onmessage = (ev) => {
      try {
        const msg = JSON.parse(ev.data)
        if (msg.type === 'state_changed' && msg.entity) {
          const idx = entities.value.findIndex(e => e.id === msg.entity.id)
          if (idx >= 0) {
            entities.value[idx] = msg.entity
          } else {
            entities.value.push(msg.entity)
          }
          if (msg.entity.id === 'sensor.home_power' && overview.value && msg.entity.numeric_value != null) {
            overview.value.telemetry.current_power_w = msg.entity.numeric_value
          }
        } else if (msg.type === 'bridge_status' && msg.bridge) {
          const idx = bridges.value.findIndex(b => b.id === msg.bridge.id)
          if (idx >= 0) bridges.value[idx] = msg.bridge
          else bridges.value.push(msg.bridge)
        } else if (msg.type === 'log_event' && msg.entry) {
          logs.value = [...logs.value.slice(-499), msg.entry]
        } else if (msg.type === 'automation_triggered' && msg.run) {
          runs.value = [msg.run, ...runs.value].slice(0, 50)
        }
      } catch {
        // ignore malformed frame
      }
    }
  }

  return {
    areas,
    devices,
    entities,
    bridges,
    automations,
    runs,
    scenes,
    logs,
    overview,
    topology,
    wsConnected,
    refreshAll,
    refreshOverview,
    sendCommand,
    activateScene,
    toggleAutomation,
    triggerAutomation,
    startPairing,
    connectWs
  }
}
