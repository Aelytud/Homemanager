import { errorMessage, pushToast } from '@aelytud/kronos-ui';
import { api } from '../api/client.js';
import { homeApi } from '../api/homemanager.js';
import { discovery } from './discovery.svelte.js';
import { session } from './session.svelte.js';
import type {
  AreaItem,
  AutomationItem,
  AutomationRunItem,
  BridgeItem,
  DashboardLayoutResponse,
  DashboardWidgetDto,
  DeviceItem,
  EnergyDashboard,
  EntityItem,
  LogLineItem,
  OverviewResponse,
  SceneItem
} from '../types/homemanager.js';

let areas = $state<AreaItem[]>([]);
let devices = $state<DeviceItem[]>([]);
let entities = $state<EntityItem[]>([]);
let bridges = $state<BridgeItem[]>([]);
let automations = $state<AutomationItem[]>([]);
let runs = $state<AutomationRunItem[]>([]);
let scenes = $state<SceneItem[]>([]);
let logs = $state<LogLineItem[]>([]);
type EnergyRange = EnergyDashboard['range'];
const historyRange = { day: '24h', week: '7d', month: '30d' } as const;
const overviews = $state<Partial<Record<EnergyRange, OverviewResponse>>>({});
const energy = $state<Partial<Record<EnergyRange, EnergyDashboard>>>({});

// The initial load, live updates and the time picker can request the same range at once.
function perRange<T>(fetch: (range: EnergyRange) => Promise<T>) {
  const pending = new Map<EnergyRange, Promise<T>>();
  return (range: EnergyRange) => {
    const current = pending.get(range);
    if (current) return current;
    const request = fetch(range).finally(() => pending.delete(range));
    pending.set(range, request);
    return request;
  };
}
let dashboards = $state<DashboardLayoutResponse[] | null>(null);
let wsConnected = $state(false);
let socket: WebSocket | null = null;
let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
let wsWanted = false;
let wsOpened = false;
let wsRetries = 0;
let lastEnergyRefreshAt = 0;
let energyRefreshTimer: ReturnType<typeof setTimeout> | null = null;

export async function refreshAll(): Promise<void> {
  const canHome = session.can('home.read');
  const canEnergy = session.can('energy.read');
  const canDevices = session.can('devices.read');
  const canAuto = session.can('automations.read');
  const canBridges = session.can('bridges.read');
  const canLogs = session.can('logs.read');

  let answered = !canDevices;
  let failed: unknown;
  const tasks: Promise<unknown>[] = [];
  if (canHome) {
    tasks.push(
      refreshOverview(),
      homeApi.listDashboards().then((r) => (dashboards = r))
    );
  }
  if (canEnergy) {
    tasks.push(refreshEnergy());
  }
  if (canDevices) {
    tasks.push(
      api.get<{ areas: AreaItem[] }>('/api/v1/areas').then((r) => (areas = r.areas)),
      api.get<{ devices: DeviceItem[] }>('/api/v1/devices').then(
        (r) => {
          devices = r.devices;
          answered = true;
        },
        (err: unknown) => (failed = err)
      ),
      api.get<{ entities: EntityItem[] }>('/api/v1/entities').then((r) => (entities = r.entities))
    );
  }
  if (canBridges) {
    tasks.push(
      api.get<{ bridges: BridgeItem[] }>('/api/v1/bridges').then((r) => (bridges = r.bridges)),
      discovery.refresh()
    );
  }
  if (canAuto) {
    tasks.push(
      api
        .get<{ automations: AutomationItem[] }>('/api/v1/automations')
        .then((r) => (automations = r.automations)),
      api
        .get<{ runs: AutomationRunItem[] }>('/api/v1/automations/runs')
        .then((r) => (runs = r.runs)),
      api.get<{ scenes: SceneItem[] }>('/api/v1/scenes').then((r) => (scenes = r.scenes))
    );
  }
  if (canLogs) {
    tasks.push(api.get<{ lines: LogLineItem[] }>('/api/v1/logs?limit=2000').then((r) => (logs = r.lines)));
  }
  await Promise.allSettled(tasks);
  if (answered) phase = 'ready';
  else if (phase !== 'ready') {
    phase = 'failed';
    problem = errorMessage(failed);
  }
}

/** The first load. Until it is done "no devices" would be a guess, so pages wait for it. */
let phase = $state<'loading' | 'ready' | 'failed'>('loading');
let problem = $state('');
export const getPhase = (): 'loading' | 'ready' | 'failed' => phase;
export const getProblem = (): string => problem;

const loadOverview = perRange(async (range) => {
  overviews[range] = await api.get<OverviewResponse>(`/api/v1/overview?range=${historyRange[range]}`);
});

export async function refreshOverview(range: EnergyRange = 'day'): Promise<void> {
  if (session.can('home.read')) await loadOverview(range);
}

const loadEnergy = perRange(async (range) => {
  const result = await homeApi.getEnergy(range);
  energy[range] = result;
  return result;
});

export async function refreshEnergy(range: EnergyRange = 'day'): Promise<EnergyDashboard | null> {
  return session.can('energy.read') ? loadEnergy(range) : null;
}

function putDashboard(next: DashboardLayoutResponse): DashboardLayoutResponse {
  const list = dashboards ?? [];
  dashboards = (list.some((d) => d.dashboardId === next.dashboardId) ? list.map((d) => (d.dashboardId === next.dashboardId ? next : d)) : [...list, next]).sort(
    (a, b) => a.position - b.position
  );
  return next;
}

export async function saveDashboard(
  id: string,
  widgets: DashboardWidgetDto[],
  meta: { title?: string; icon?: string | null; position?: number } = {}
): Promise<DashboardLayoutResponse> {
  return putDashboard(await homeApi.saveDashboard(id, { widgets, ...meta }));
}

export async function resetDashboard(id: string): Promise<DashboardLayoutResponse> {
  return putDashboard(await homeApi.resetDashboard(id));
}

/** Reads the dashboards again, for example when an automatic page has to take in a new device. */
export async function refreshDashboards(): Promise<void> {
  dashboards = await homeApi.listDashboards();
}

export async function createDashboard(title: string): Promise<DashboardLayoutResponse> {
  return putDashboard(await homeApi.createDashboard(title));
}

export async function deleteDashboard(id: string): Promise<void> {
  await homeApi.deleteDashboard(id);
  dashboards = (dashboards ?? []).filter((d) => d.dashboardId !== id);
}

/** The tab the person last looked at; the display shows the same one. */
const TAB_KEY = 'homemanager:tab';
export function lastTab(): string {
  try {
    return localStorage.getItem(TAB_KEY) ?? 'home';
  } catch {
    return 'home';
  }
}
export function rememberTab(id: string): void {
  try {
    localStorage.setItem(TAB_KEY, id);
  } catch {
    // Private mode: the display falls back to Home.
  }
}

export async function sendCommand(
  entityId: string,
  action: string,
  params: Record<string, unknown> = {}
): Promise<EntityItem> {
  const res = await api.post<{ entity: EntityItem }>(`/api/v1/entities/${entityId}/command`, {
    action,
    params
  });
  entities = entities.map((e) =>
    e.id === res.entity.id && res.entity.lastUpdated > e.lastUpdated ? res.entity : e
  );
  return res.entity;
}

/** The scene started last in this session, so its button can stay marked as on. */
let lastScene = $state<{ id: string; at: number } | null>(null);
export function getLastScene(): { id: string; at: number } | null {
  return lastScene;
}

export async function activateScene(sceneId: string): Promise<void> {
  await api.post(`/api/v1/scenes/${sceneId}/activate`, {});
  lastScene = { id: sceneId, at: Date.now() };
  const sc = scenes.find((x) => x.id === sceneId);
  const n = sc?.entities.length ?? 0;
  pushToast({ title: `${sc?.name ?? 'Scene'} is on`, description: n ? `${n} ${n === 1 ? 'device' : 'devices'} changed.` : undefined, tone: 'success' });
}

export async function toggleAutomation(id: string, enabled: boolean): Promise<void> {
  const res = await api.post<{ automation: AutomationItem }>(`/api/v1/automations/${id}/toggle`, {
    enabled
  });
  automations = automations.map((a) => (a.id === id ? res.automation : a));
}

function upsertRun(run: AutomationRunItem): void {
  runs = [run, ...runs.filter((r) => r.id !== run.id)].slice(0, 50);
}

export async function triggerAutomation(id: string): Promise<AutomationRunItem> {
  const res = await api.post<{ run: AutomationRunItem }>(`/api/v1/automations/${id}/trigger`, {});
  upsertRun(res.run);
  pushToast({ title: `Triggered ${res.run.automationName}`, tone: 'info' });
  return res.run;
}

export async function saveAutomation(auto: AutomationItem, isNew: boolean): Promise<AutomationItem> {
  const res = isNew
    ? await homeApi.createAutomation(auto)
    : await homeApi.updateAutomation(auto.id, auto);
  if (isNew) {
    automations = [...automations, res.automation];
  } else {
    automations = automations.map((a) => (a.id === res.automation.id ? res.automation : a));
  }
  return res.automation;
}

export async function removeAutomation(id: string): Promise<void> {
  await homeApi.deleteAutomation(id);
  automations = automations.filter((a) => a.id !== id);
}

export async function saveScene(scene: SceneItem, isNew: boolean): Promise<SceneItem> {
  const res = isNew ? await homeApi.createScene(scene) : await homeApi.updateScene(scene.id, scene);
  if (isNew) {
    scenes = [...scenes, res.scene];
  } else {
    scenes = scenes.map((s) => (s.id === res.scene.id ? res.scene : s));
  }
  return res.scene;
}

export async function removeScene(id: string): Promise<void> {
  await homeApi.deleteScene(id);
  scenes = scenes.filter((s) => s.id !== id);
}

export async function saveArea(area: AreaItem, isNew: boolean): Promise<AreaItem> {
  const res = isNew ? await homeApi.createArea(area) : await homeApi.updateArea(area.id, area);
  if (isNew) {
    areas = [...areas, res.area];
  } else {
    areas = areas.map((a) => (a.id === res.area.id ? res.area : a));
  }
  return res.area;
}

export async function removeArea(id: string): Promise<void> {
  await homeApi.deleteArea(id);
  areas = areas.filter((a) => a.id !== id);
}

export async function updateDevice(
  id: string,
  body: { name?: string; areaId?: string | null }
): Promise<DeviceItem> {
  const res = await homeApi.updateDevice(id, body);
  devices = devices.map((d) => (d.id === res.device.id ? res.device : d));
  return res.device;
}

export async function removeDevice(id: string): Promise<void> {
  await homeApi.deleteDevice(id);
  devices = devices.filter((d) => d.id !== id);
  entities = entities.filter((e) => e.deviceId !== id);
}

export async function updateEntity(
  id: string,
  body: { name?: string; areaId?: string | null; energyRole?: string | null }
): Promise<EntityItem> {
  const res = await homeApi.updateEntity(id, body);
  entities = entities.map((e) => (e.id === res.entity.id ? res.entity : e));
  if (body.energyRole !== undefined && session.can('energy.read')) {
    void refreshEnergy().catch(() => null);
  }
  return res.entity;
}

export async function removeEntity(id: string): Promise<void> {
  await homeApi.deleteEntity(id);
  entities = entities.filter((e) => e.id !== id);
}

export async function saveBridgeConfig(
  id: string,
  body: { enabled: boolean; endpoint: string; config: Record<string, unknown> }
): Promise<BridgeItem> {
  const res = await homeApi.updateBridgeConfig(id, body);
  bridges = bridges.some((b) => b.id === res.bridge.id)
    ? bridges.map((b) => (b.id === res.bridge.id ? res.bridge : b))
    : [...bridges, res.bridge];
  return res.bridge;
}

/** Tries a connection that does not stand right away instead of at the next planned time. */
export async function retryBridge(id: string): Promise<void> {
  const res = await api.post<{ bridge: BridgeItem }>(`/api/v1/bridges/${encodeURIComponent(id)}/retry`, {});
  bridges = bridges.map((b) => (b.id === res.bridge.id ? res.bridge : b));
}

export async function resetBridgeConfig(id: string): Promise<BridgeItem> {
  const res = await homeApi.deleteBridgeConfig(id);
  bridges = bridges.some((b) => b.id === res.bridge.id)
    ? bridges.map((b) => (b.id === res.bridge.id ? res.bridge : b))
    : [...bridges, res.bridge];
  return res.bridge;
}

export interface PairingResult {
  bridgeId: string;
  started: boolean;
  message: string;
}

export async function startPairing(
  bridgeId: string,
  opts: { code?: string; durationSec?: number; params?: Record<string, unknown> } = {}
): Promise<PairingResult> {
  const body: Record<string, unknown> = {
    durationSec: opts.durationSec ?? 120,
    params: opts.params ?? {}
  };
  if (opts.code && opts.code.trim()) {
    body.code = opts.code.trim();
  }
  const res = await api.post<{ pairing: PairingResult }>(`/api/v1/bridges/${bridgeId}/pair`, body);
  return res.pairing;
}

function scheduleEnergyRefresh(): void {
  if (!session.can('energy.read')) return;
  const now = Date.now();
  if (now - lastEnergyRefreshAt >= 10_000) {
    lastEnergyRefreshAt = now;
    void refreshEnergy().catch(() => null);
    return;
  }
  if (energyRefreshTimer) return;
  energyRefreshTimer = setTimeout(() => {
    energyRefreshTimer = null;
    lastEnergyRefreshAt = Date.now();
    void refreshEnergy().catch(() => null);
  }, 10_000 - (now - lastEnergyRefreshAt));
}

export function disconnectWs(): void {
  wsWanted = false;
  wsOpened = false;
  wsRetries = 0;
  if (reconnectTimer) {
    clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }
  if (energyRefreshTimer) {
    clearTimeout(energyRefreshTimer);
    energyRefreshTimer = null;
  }
  if (socket) {
    socket.onclose = null;
    socket.close();
    socket = null;
  }
  wsConnected = false;
}

let wsDropped = false;

function openWs(): void {
  if (typeof window === 'undefined' || !wsWanted || !session.user || !session.can('home.read')) return;
  if (socket) return;

  wsOpened = false;
  const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  const ws = new WebSocket(`${proto}//${window.location.host}/api/v1/ws`);
  socket = ws;

  ws.onopen = () => {
    // Whatever changed while the connection was down is not repeated: read it all again.
    if (wsDropped) void refreshAll();
    wsDropped = false;
    wsOpened = true;
    wsConnected = true;
    wsRetries = 0;
  };

  ws.onclose = () => {
    wsConnected = false;
    wsDropped = true;
    socket = null;
    if (!wsWanted || !session.user || !session.can('home.read')) return;

    if (!wsOpened) {
      wsRetries += 1;
      if (wsRetries === 2) {
        // Signed out meanwhile? A server that does not answer is no reason to stop trying.
        void session.load().then((p) => {
          if (!p || !session.can('home.read')) {
            disconnectWs();
          }
        }).catch(() => undefined);
      }
    } else {
      wsOpened = false;
      wsRetries = 0;
    }

    const delay = Math.min(30_000, 3000 * 2 ** Math.min(wsRetries, 4));
    reconnectTimer = setTimeout(() => {
      reconnectTimer = null;
      openWs();
    }, delay);
  };

  ws.onmessage = (ev) => {
    try {
      const msg = JSON.parse(ev.data) as {
        type: string;
        entity?: EntityItem;
        device?: DeviceItem;
        bridge?: BridgeItem;
        run?: AutomationRunItem;
        entry?: LogLineItem;
        sceneId?: string;
      };
      if (msg.type === 'state_changed' && msg.entity) {
        const next = msg.entity;
        entities = entities.some((e) => e.id === next.id)
          ? entities.map((e) => (e.id === next.id ? next : e))
          : [...entities, next];
        if (
          next.domain === 'power' ||
          next.unit === 'W' ||
          next.unit === 'kW' ||
          next.attributes.energy_role != null
        ) {
          scheduleEnergyRefresh();
        }
      } else if (msg.type === 'device_updated' && msg.device) {
        const next = msg.device;
        devices = devices.some((d) => d.id === next.id)
          ? devices.map((d) => (d.id === next.id ? next : d))
          : [...devices, next];
      } else if (msg.type === 'bridge_status' && msg.bridge) {
        const next = msg.bridge;
        bridges = bridges.some((b) => b.id === next.id)
          ? bridges.map((b) => (b.id === next.id ? next : b))
          : [...bridges, next];
      } else if (msg.type === 'automation_triggered' && msg.run) {
        upsertRun(msg.run);
      } else if (msg.type === 'scene_activated' && msg.sceneId) {
        lastScene = { id: msg.sceneId, at: Date.now() };
      } else if (msg.type === 'log_event' && msg.entry) {
        logs = [...logs.slice(-1999), msg.entry];
      } else if (msg.type === 'discovery_changed') {
        void discovery.refresh().catch(() => null);
      } else if (msg.type === 'config_reloaded' || msg.type === 'lagged') {
        void refreshAll();
      }
    } catch {
      // Ignore malformed frames
    }
  };
}

export function connectWs(): void {
  if (typeof window === 'undefined' || !session.user || !session.can('home.read')) return;
  wsWanted = true;
  if (reconnectTimer) {
    clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }
  openWs();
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
export function getOverview(range: EnergyRange = 'day'): OverviewResponse | null {
  return overviews[range] ?? null;
}
export function getEnergy(range: EnergyRange = 'day'): EnergyDashboard | null {
  return energy[range] ?? null;
}
export function getDashboards(): DashboardLayoutResponse[] | null {
  return dashboards;
}

export function getDashboard(id = 'home'): DashboardLayoutResponse | null {
  return dashboards?.find((d) => d.dashboardId === id) ?? null;
}
export function isWsConnected(): boolean {
  return wsConnected;
}
