import type {
  BarDatum,
  BarListItem,
  LogLine,
  MetricItem,
  TimelineItem,
  Tone,
  TopoLink,
  TopoNodeKind,
  TopoZone,
  UptimeDay
} from '@aelytud/kronos-ui';

export type Protocol = 'matter' | 'zigbee' | 'zwave' | 'esphome' | 'mqtt' | 'virtual';
export type DeviceStatus = 'online' | 'degraded' | 'offline' | 'pairing';

/** `GET /api/v1/instance` */
export interface InstanceInfo {
  name: string;
  subtitle: string;
  storage: string;
}

export interface ApiTokenItem {
  id: string;
  username: string;
  name: string;
  tokenPrefix: string;
  lastUsedAt?: string | null;
  createdAt: string;
}

// Areas, automations and scenes are returned in the format of their YAML files (snake_case
// keys such as `entity_id`); everything else is camelCase API JSON.
export interface AreaItem {
  id: string;
  name: string;
  floor: string;
  icon?: string | null;
}

export interface DeviceItem {
  id: string;
  name: string;
  areaId?: string | null;
  protocol: Protocol;
  bridgeId: string;
  manufacturer: string;
  model: string;
  swVersion: string;
  ieeeOrNodeId: string;
  status: DeviceStatus;
  lqi?: number | null;
  batteryPct?: number | null;
  lastSeen: string;
}

export interface EntityItem {
  id: string;
  deviceId: string;
  areaId?: string | null;
  bridgeId: string;
  protocol: Protocol;
  name: string;
  domain: string;
  state: string;
  numericValue?: number | null;
  unit?: string | null;
  attributes: Record<string, unknown>;
  capabilities: string[];
  lastChanged: string;
  lastUpdated: string;
}

export interface BridgeItem {
  id: string;
  name: string;
  protocol: Protocol;
  kind: string;
  endpoint: string;
  enabled: boolean;
  status: DeviceStatus;
  version: string;
  deviceCount: number;
  entityCount: number;
  detail: string;
  lastUpdated: string;
}

export interface AutomationItem {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  triggers: unknown[];
  conditions: unknown[];
  actions: unknown[];
}

export interface AutomationRunItem {
  id: string;
  automationId: string;
  automationName: string;
  triggerSource: string;
  status: string;
  detail: string;
  executedAt: string;
}

export interface SceneItem {
  id: string;
  name: string;
  description: string;
  entities: Array<{ entity_id: string; action: string; params: Record<string, unknown> }>;
}

export interface LogLineItem {
  id: number;
  time: string;
  level: 'debug' | 'info' | 'warn' | 'error';
  source: string;
  msg: string;
}

export interface TimelineEntry {
  time: string;
  title: string;
  actor?: string | null;
  detail?: string | null;
  meta?: string | null;
  tone?: Tone | null;
  live?: boolean;
}

export interface OverviewResponse {
  summary: {
    devices: number;
    entities: number;
    degraded: number;
    activeLights: number;
    automations: number;
    scenes: number;
    storage: string;
  };
  telemetry: {
    labels: string[];
    currentW: number[];
    yesterdayW: number[];
    hourlyKwh: BarDatum[];
    byArea: BarListItem[];
    currentPowerW: number;
    energyTodayKwh: number;
    energyDeltaPct: number;
  };
  keyMetrics: MetricItem[];
  uptime: Array<{ id: string; label: string; percent: string; days: UptimeDay[] }>;
  timeline: TimelineEntry[];
}

export interface RawTopoNode {
  id: string;
  name: string;
  x: number;
  y: number;
  kind: string;
  kindLabel: string;
  addr: string;
  facts: string;
  status?: { tone?: Tone; label: string } | null;
  meters: Array<{ label: string; value: number }>;
  protocol: Protocol;
  areaId?: string | null;
}

export interface RawTopoLink {
  from: string;
  to: string;
  points: [number, number][];
  speed: string;
  state: string;
  label?: string | null;
  ports: [string, string];
  rate: string;
  flow?: number | null;
}

export interface TopologyGraph {
  zones: TopoZone[];
  nodes: RawTopoNode[];
  links: RawTopoLink[];
}

const VALID_TOPO_KINDS = new Set<TopoNodeKind>([
  'cloud',
  'firewall',
  'switch',
  'server',
  'nas',
  'cluster',
  'gpu'
]);

export function toTopoNodeKind(kind: string): TopoNodeKind {
  return VALID_TOPO_KINDS.has(kind as TopoNodeKind) ? (kind as TopoNodeKind) : 'server';
}

export function toTopoLink(link: RawTopoLink): TopoLink {
  const speed =
    link.speed === '10g' || link.speed === '1g' || link.speed === 'virtual'
      ? link.speed
      : '1g';
  const state =
    link.state === 'active' || link.state === 'idle' || link.state === 'degraded'
      ? link.state
      : 'active';
  return {
    from: link.from,
    to: link.to,
    points: link.points,
    speed,
    state,
    label: link.label ?? undefined,
    ports: link.ports,
    rate: link.rate,
    flow: link.flow ?? undefined
  };
}

export function toTimelineItems(entries: TimelineEntry[]): TimelineItem[] {
  return entries.map((e) => ({
    time: e.time,
    title: e.title,
    actor: e.actor ?? undefined,
    detail: e.detail ?? undefined,
    meta: e.meta ?? undefined,
    tone: e.tone ?? undefined,
    live: e.live
  }));
}

export function toLogLines(lines: LogLineItem[]): LogLine[] {
  return lines.map((l) => ({
    id: l.id,
    time: l.time,
    level: l.level,
    source: l.source,
    msg: l.msg
  }));
}
