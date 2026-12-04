import { apiFetch, authApi } from '../api/homemanager.js';
import type {
  AreaItem,
  AutomationItem,
  AutomationRunItem,
  BridgeItem,
  DeviceItem,
  EntityItem,
  HomemanagerUser,
  LogLineItem,
  OverviewResponse,
  SceneItem,
  TopologyGraph
} from '../types/homemanager.js';

let user = $state<HomemanagerUser | null>(null);
let checked = $state(false);
let areas = $state<AreaItem[]>([]);
let devices = $state<DeviceItem[]>([]);
let entities = $state<EntityItem[]>([]);
let bridges = $state<BridgeItem[]>([]);
let automations = $state<AutomationItem[]>([]);
let runs = $state<AutomationRunItem[]>([]);
let scenes = $state<SceneItem[]>([]);
let logs = $state<LogLineItem[]>([]);
let overview = $state<OverviewResponse | null>(null);
let topology = $state<TopologyGraph>({ zones: [], nodes: [], links: [] });
let wsConnected = $state(false);

let socket: WebSocket | null = null;
let reconnectTimer: ReturnType<typeof setTimeout> | null = null;

export async function fetchMe(): Promise<HomemanagerUser | null> {
  try {
    const res = await authApi.getMe();
    user = res.user;
  } catch {
    user = null;
  } finally {
    checked = true;
  }
  return user;
}

export async function loginUser(username: string, password: string): Promise<HomemanagerUser> {
  const res = await authApi.login(username, password);
  user = res.user;
  checked = true;
  return res.user;
}

export async function logoutUser(): Promise<void> {
  disconnectWs();
  try {
    await authApi.logout();
  } finally {
    user = null;
  }
}

export async function refreshAll(range = '24h'): Promise<void> {
  const [a, d, e, b, au, r, sc, lg, ov, tp] = await Promise.all([
    apiFetch<{ areas: AreaItem[] }>('/api/v1/areas'),
    apiFetch<{ devices: DeviceItem[] }>('/api/v1/devices'),
    apiFetch<{ entities: EntityItem[] }>('/api/v1/entities'),
    apiFetch<{ bridges: BridgeItem[] }>('/api/v1/bridges'),
    apiFetch<{ automations: AutomationItem[] }>('/api/v1/automations'),
    apiFetch<{ runs: AutomationRunItem[] }>('/api/v1/automations/runs'),
    apiFetch<{ scenes: SceneItem[] }>('/api/v1/scenes'),
    apiFetch<{ lines: LogLineItem[] }>('/api/v1/logs'),
    apiFetch<OverviewResponse>(`/api/v1/overview?range=${encodeURIComponent(range)}`),
    apiFetch<{ topology: TopologyGraph }>('/api/v1/topology')
  ]);
  areas = a.areas;
  devices = d.devices;
  entities = e.entities;
  bridges = b.bridges;
  automations = au.automations;
  runs = r.runs;
  scenes = sc.scenes;
  logs = lg.lines;
  overview = ov;
  topology = tp.topology;
}

export async function refreshOverview(range = '24h'): Promise<void> {
  overview = await apiFetch<OverviewResponse>(
    `/api/v1/overview?range=${encodeURIComponent(range)}`
  );
}

export async function sendCommand(
  entityId: string,
  action: string,
  params: Record<string, unknown> = {}
): Promise<EntityItem> {
  const res = await apiFetch<{ entity: EntityItem }>(
    `/api/v1/entities/${encodeURIComponent(entityId)}/command`,
    {
      method: 'POST',
      body: JSON.stringify({ action, params })
    }
  );
  const idx = entities.findIndex((e) => e.id === res.entity.id);
  if (idx >= 0) {
    entities[idx] = res.entity;
  }
  return res.entity;
}

export async function activateScene(sceneId: string): Promise<void> {
  await apiFetch<void>(`/api/v1/scenes/${encodeURIComponent(sceneId)}/activate`, {
    method: 'POST'
  });
  const res = await apiFetch<{ entities: EntityItem[] }>('/api/v1/entities');
  entities = res.entities;
}

export async function toggleAutomation(id: string, enabled: boolean): Promise<void> {
  const res = await apiFetch<{ automation: AutomationItem }>(
    `/api/v1/automations/${encodeURIComponent(id)}/toggle`,
    {
      method: 'POST',
      body: JSON.stringify({ enabled })
    }
  );
  const idx = automations.findIndex((a) => a.id === id);
  if (idx >= 0) {
    automations[idx] = res.automation;
  }
}

export async function triggerAutomation(id: string): Promise<AutomationRunItem> {
  const res = await apiFetch<{ run: AutomationRunItem }>(
    `/api/v1/automations/${encodeURIComponent(id)}/trigger`,
    { method: 'POST' }
  );
  runs = [res.run, ...runs].slice(0, 50);
  return res.run;
}

export async function startPairing(
  bridgeId: string,
  code?: string,
  durationSec?: number
): Promise<{ pairing: { bridge_id: string; started: boolean; message: string } }> {
  return await apiFetch<{ pairing: { bridge_id: string; started: boolean; message: string } }>(
    `/api/v1/bridges/${encodeURIComponent(bridgeId)}/pair`,
    {
      method: 'POST',
      body: JSON.stringify({ code: code || null, duration_sec: durationSec || 120 })
    }
  );
}

export function disconnectWs(): void {
  if (reconnectTimer) {
    clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }
  socket?.close();
  socket = null;
  wsConnected = false;
}

export function connectWs(): void {
  if (typeof window === 'undefined' || socket) return;
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
  const wsUrl = `${proto}//${location.host}/api/v1/ws`;
  const ws = new WebSocket(wsUrl);
  ws.onopen = () => {
    wsConnected = true;
  };
  ws.onclose = () => {
    wsConnected = false;
    socket = null;
    if (!reconnectTimer && user) {
      reconnectTimer = setTimeout(() => {
        reconnectTimer = null;
        connectWs();
      }, 3000);
    }
  };
  ws.onmessage = (ev) => {
    try {
      const msg = JSON.parse(String(ev.data)) as {
        type?: string;
        entity?: EntityItem;
        bridge?: BridgeItem;
        entry?: LogLineItem;
        run?: AutomationRunItem;
      };
      if (msg.type === 'state_changed' && msg.entity) {
        const idx = entities.findIndex((e) => e.id === msg.entity?.id);
        if (idx >= 0) {
          entities[idx] = msg.entity;
        } else {
          entities = [...entities, msg.entity];
        }
        if (msg.entity.id === 'sensor.home_power' && overview && msg.entity.numeric_value != null) {
          overview = {
            ...overview,
            telemetry: {
              ...overview.telemetry,
              current_power_w: msg.entity.numeric_value
            }
          };
        }
      } else if (msg.type === 'bridge_status' && msg.bridge) {
        const idx = bridges.findIndex((b) => b.id === msg.bridge?.id);
        if (idx >= 0) {
          bridges[idx] = msg.bridge;
        } else {
          bridges = [...bridges, msg.bridge];
        }
      } else if (msg.type === 'log_event' && msg.entry) {
        logs = [...logs.slice(-499), msg.entry];
      } else if (msg.type === 'automation_triggered' && msg.run) {
        runs = [msg.run, ...runs].slice(0, 50);
      }
    } catch {
      // ignore malformed frame
    }
  };
  socket = ws;
}

export function getUser(): HomemanagerUser | null {
  return user;
}
export function isAuthChecked(): boolean {
  return checked;
}
export function getAreas(): AreaItem[] {
  return areas;
}
export function getDevices(): DeviceItem[] {
  return devices;
}
export function getEntities(): EntityItem[] {
  return entities;
}
export function getBridges(): BridgeItem[] {
  return bridges;
}
export function getAutomations(): AutomationItem[] {
  return automations;
}
export function getRuns(): AutomationRunItem[] {
  return runs;
}
export function getScenes(): SceneItem[] {
  return scenes;
}
export function getLogs(): LogLineItem[] {
  return logs;
}
export function getOverview(): OverviewResponse | null {
  return overview;
}
export function getTopology(): TopologyGraph {
  return topology;
}
export function isWsConnected(): boolean {
  return wsConnected;
}
