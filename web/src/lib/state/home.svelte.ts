import { api } from '../api/client.js';
import { session } from './session.svelte.js';
import type {
  AreaItem,
  AutomationItem,
  AutomationRunItem,
  BridgeItem,
  DeviceItem,
  EntityItem,
  LogLineItem,
  OverviewResponse,
  SceneItem,
  TopologyGraph
} from '../types/homemanager.js';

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

export async function refreshAll(range = '24h'): Promise<void> {
  const [a, d, e, b, au, r, sc, lg, ov, tp] = await Promise.all([
    api.get<{ areas: AreaItem[] }>('/areas'),
    api.get<{ devices: DeviceItem[] }>('/devices'),
    api.get<{ entities: EntityItem[] }>('/entities'),
    api.get<{ bridges: BridgeItem[] }>('/bridges'),
    api.get<{ automations: AutomationItem[] }>('/automations'),
    api.get<{ runs: AutomationRunItem[] }>('/automations/runs'),
    api.get<{ scenes: SceneItem[] }>('/scenes'),
    api.get<{ lines: LogLineItem[] }>('/logs'),
    api.get<OverviewResponse>(`/overview?range=${encodeURIComponent(range)}`),
    api.get<{ topology: TopologyGraph }>('/topology')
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
  overview = await api.get<OverviewResponse>(`/overview?range=${encodeURIComponent(range)}`);
}

export async function sendCommand(
  entityId: string,
  action: string,
  params: Record<string, unknown> = {}
): Promise<EntityItem> {
  const res = await api.post<{ entity: EntityItem }>(
    `/entities/${encodeURIComponent(entityId)}/command`,
    { action, params }
  );
  const idx = entities.findIndex((e) => e.id === res.entity.id);
  if (idx >= 0) {
    entities[idx] = res.entity;
  }
  return res.entity;
}

export async function activateScene(sceneId: string): Promise<void> {
  await api.post(`/scenes/${encodeURIComponent(sceneId)}/activate`);
  const res = await api.get<{ entities: EntityItem[] }>('/entities');
  entities = res.entities;
}

export async function toggleAutomation(id: string, enabled: boolean): Promise<void> {
  const res = await api.post<{ automation: AutomationItem }>(
    `/automations/${encodeURIComponent(id)}/toggle`,
    { enabled }
  );
  const idx = automations.findIndex((a) => a.id === id);
  if (idx >= 0) {
    automations[idx] = res.automation;
  }
}

export async function triggerAutomation(id: string): Promise<AutomationRunItem> {
  const res = await api.post<{ run: AutomationRunItem }>(
    `/automations/${encodeURIComponent(id)}/trigger`
  );
  runs = [res.run, ...runs].slice(0, 50);
  return res.run;
}

export interface PairingResult {
  bridgeId: string;
  started: boolean;
  message: string;
}

export async function startPairing(
  bridgeId: string,
  code?: string,
  durationSec?: number
): Promise<{ pairing: PairingResult }> {
  return await api.post<{ pairing: PairingResult }>(
    `/bridges/${encodeURIComponent(bridgeId)}/pair`,
    { code: code || null, durationSec: durationSec || 120 }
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
  // Same origin: the session cookie authenticates the upgrade.
  const url = new URL(api.url('/ws'), location.href);
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
  const ws = new WebSocket(url);
  ws.onopen = () => {
    wsConnected = true;
  };
  ws.onclose = () => {
    wsConnected = false;
    socket = null;
    if (!reconnectTimer && session.user) {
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
        if (msg.entity.id === 'sensor.home_power' && overview && msg.entity.numericValue != null) {
          overview = {
            ...overview,
            telemetry: {
              ...overview.telemetry,
              currentPowerW: msg.entity.numericValue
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
