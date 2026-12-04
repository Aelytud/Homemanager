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

export interface HomemanagerUser {
  id: string;
  username: string;
  display_name: string;
  email?: string | null;
  role: string;
}

export interface ApiTokenItem {
  id: string;
  name: string;
  token_prefix: string;
  last_used_at?: string | null;
  created_at: string;
}

export interface AreaItem {
  id: string;
  name: string;
  floor: string;
  icon?: string | null;
}

export interface DeviceItem {
  id: string;
  name: string;
  area_id?: string | null;
  protocol: Protocol;
  bridge_id: string;
  manufacturer: string;
  model: string;
  sw_version: string;
  ieee_or_node_id: string;
  status: DeviceStatus;
  lqi?: number | null;
  battery_pct?: number | null;
  last_seen: string;
}

export interface EntityItem {
  id: string;
  device_id: string;
  area_id?: string | null;
  bridge_id: string;
  protocol: Protocol;
  name: string;
  domain: string;
  state: string;
  numeric_value?: number | null;
  unit?: string | null;
  attributes: Record<string, unknown>;
  capabilities: string[];
  last_changed: string;
  last_updated: string;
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
  device_count: number;
  entity_count: number;
  detail: string;
  last_updated: string;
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
  automation_id: string;
  automation_name: string;
  trigger_source: string;
  status: string;
  detail: string;
  executed_at: string;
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
    active_lights: number;
    automations: number;
    scenes: number;
    storage: string;
  };
  telemetry: {
    labels: string[];
    current_w: number[];
    yesterday_w: number[];
    hourly_kwh: BarDatum[];
    by_area: BarListItem[];
    current_power_w: number;
    energy_today_kwh: number;
    energy_delta_pct: number;
  };
  key_metrics: MetricItem[];
  uptime: Array<{ id: string; label: string; percent: string; days: UptimeDay[] }>;
  timeline: TimelineEntry[];
}

export interface RawTopoNode {
  id: string;
  name: string;
  x: number;
  y: number;
  kind: string;
  kind_label: string;
  addr: string;
  facts: string;
  status?: { tone?: Tone; label: string } | null;
  meters: Array<{ label: string; value: number }>;
  protocol: Protocol;
  area_id?: string | null;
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
