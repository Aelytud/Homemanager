import type {
  LogLine,
  MetricItem,
  SemanticColor,
  TimelineItem,
  Tone
} from '@aelytud/kronos-ui';

export type Protocol = 'matter' | 'zigbee' | 'zwave' | 'esphome' | 'mqtt' | 'nut' | 'virtual';
export type DeviceStatus = 'online' | 'degraded' | 'offline' | 'pairing';
export type Domain =
  | 'light'
  | 'switch'
  | 'sensor'
  | 'binary_sensor'
  | 'climate'
  | 'cover'
  | 'lock'
  | 'fan'
  | 'power'
  | 'scene';

export interface InstanceInfo {
  name: string;
  subtitle: string;
  timezone?: string;
  storage: string;
  /** Who can lay out dashboards besides the built-in rules. */
  ai?: 'none' | 'anthropic' | 'ollama';
}

export interface ApiTokenItem {
  id: string;
  subject: string;
  username: string;
  displayName?: string | null;
  groups: string[];
  name: string;
  tokenPrefix: string;
  scopes?: string[] | null;
  expiresAt?: string | null;
  lastUsedAt?: string | null;
  createdAt: string;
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
  metadata: Record<string, unknown>;
}

export interface EntityItem {
  id: string;
  deviceId: string;
  areaId?: string | null;
  bridgeId: string;
  protocol: Protocol;
  name: string;
  domain: Domain;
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
  /** Set while a connection that is switched on does not stand. */
  failingSince?: string | null;
  nextTry?: string | null;
}

export interface BridgeConfigItem {
  id: string;
  protocol: Protocol;
  endpoint: string;
  enabled: boolean;
  config: Record<string, unknown>;
  updatedAt: string;
}

export type TriggerDef =
  | { type: 'state'; entity_id: string; from?: string | null; to: string }
  | { type: 'numeric_state'; entity_id: string; above?: number | null; below?: number | null }
  | { type: 'time'; at: string }
  | { type: 'event'; event_type: string; match?: Record<string, unknown> };

export type ConditionDef =
  | { type: 'state'; entity_id: string; is: string }
  | { type: 'numeric_state'; entity_id: string; above?: number | null; below?: number | null }
  | { type: 'time_range'; after: string; before: string };

export type ActionDef =
  | { type: 'call_service'; entity_id: string; action: string; params?: Record<string, unknown> }
  | { type: 'activate_scene'; scene_id: string }
  | { type: 'delay'; seconds: number }
  | { type: 'log'; level: string; message: string };

export interface AutomationItem {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  triggers: TriggerDef[];
  conditions: ConditionDef[];
  actions: ActionDef[];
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

export interface SceneEntityTarget {
  entity_id: string;
  action: string;
  params?: Record<string, unknown>;
}

export interface SceneItem {
  id: string;
  name: string;
  description: string;
  entities: SceneEntityTarget[];
}

export interface LogLineItem {
  id: number;
  time: string;
  timestamp: string;
  level: string;
  source: string;
  msg: string;
}

export interface TimelineEntry {
  time: string;
  title: string;
  actor?: string | null;
  detail?: string | null;
  meta?: string | null;
  tone?: string | null;
  live: boolean;
}

export interface BridgeUptimeItem {
  id: string;
  label: string;
  status: string;
  percent: string;
  events: Array<{ at: string; state: string; detail: string }>;
  days: Array<string | { state: string; detail: string }>;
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
    hourlyKwh: Array<{ label: string; tip: string; value: number }>;
    byArea: Array<{ label: string; value: number; display: string }>;
    currentPowerW: number;
    energyTodayKwh: number;
    energyDeltaPct: number;
  };
  keyMetrics: Array<Omit<MetricItem, 'value'> & { value: string | number | null }>;
  uptime: BridgeUptimeItem[];
  timeline: TimelineEntry[];
}

export interface EnergyFlow {
  solarW: number;
  homeW: number;
  gridImportW: number;
  gridExportW: number;
  batteryChargeW: number;
  batteryDischargeW: number;
  batterySocPct: number | null;
  hasBattery: boolean;
  metered: boolean;
  hasSolar: boolean;
  hasGridMeter: boolean;
  batteries: EnergyBattery[];
  /** Every solar meter on its own. */
  arrays: EnergyArray[];
}

export interface EnergyArray {
  entityId: string;
  name: string;
  watts: number;
}

export interface EnergyBattery {
  deviceId: string;
  name: string;
  /** storage: solar or house battery; backup: a UPS. */
  kind: 'storage' | 'backup';
  state: 'charging' | 'discharging' | 'standby' | 'low' | 'unknown';
  socPct: number | null;
  chargeW: number;
  dischargeW: number;
  loadW: number | null;
  runtimeMin: number | null;
  /** Entity worth a chart: the charge of a storage, the load of a backup. */
  trendEntityId: string | null;
}

export interface EnergyTotals {
  solarKwh: number;
  homeKwh: number;
  gridImportKwh: number;
  gridExportKwh: number;
  batteryChargedKwh: number;
  batteryDischargedKwh: number;
  selfConsumptionPct: number;
  selfSufficiencyPct: number;
}

export interface EnergyBucket {
  label: string;
  tip: string;
  solarKwh: number;
  gridImportKwh: number;
  gridExportKwh: number;
  batteryChargeKwh: number;
  batteryDischargeKwh: number;
  homeKwh: number;
}

export interface EnergyDeviceBreakdown {
  entityId: string;
  name: string;
  area: string;
  powerW: number;
  energyKwh: number;
  sharePct: number;
}

export interface EnergyDashboard {
  range: 'day' | 'week' | 'month';
  flow: EnergyFlow;
  totals: EnergyTotals;
  buckets: EnergyBucket[];
  byDevice: EnergyDeviceBreakdown[];
  updatedAt: string;
}

export interface DashboardWidgetDto {
  id: string;
  kind: string;
  title: string;
  span: number;
  config: Record<string, unknown>;
}

/** One dashboard tab: `home` always exists, more are the user's own. */
export interface DashboardLayoutResponse {
  dashboardId: string;
  title: string;
  icon?: string | null;
  position: number;
  widgets: DashboardWidgetDto[];
  updatedAt: string;
  /** Nobody has arranged it: the server lays it out from what is in the home. */
  automatic?: boolean;
}

/** What a person changed about the proposals of "Design for me". */
export interface DesignOptions {
  size: 'compact' | 'normal' | 'large';
  show: string[];
  hide: string[];
  skipRooms: string[];
  /** Cards that are not wanted, by kind and what they show. */
  without: string[];
}

export interface DesignProposal {
  id: string;
  title: string;
  description: string;
  widgets: DashboardWidgetDto[];
  groups: { id: string; label: string; on: boolean }[];
}

export interface DesignAnswer {
  proposals: DesignProposal[];
  wish: { style: string | null; understood: string[]; unclear: string[] };
  note: string;
}

export function toTimelineItems(entries: TimelineEntry[]): TimelineItem[] {
  return entries.map((e) => ({
    time: e.time,
    title: e.title,
    actor: e.actor ?? undefined,
    detail: e.detail ?? undefined,
    meta: e.meta ?? undefined,
    tone: (e.tone as Tone) ?? undefined,
    live: e.live
  }));
}

/** The server writes UTC; people read their own clock. */
function localTime(l: LogLineItem): string {
  const d = new Date(l.timestamp);
  const two = (n: number) => String(n).padStart(2, '0');
  return Number.isNaN(d.getTime()) ? l.time : `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}.${String(d.getMilliseconds()).padStart(3, '0')}`;
}

export function toLogLines(lines: LogLineItem[]): LogLine[] {
  return lines.map((l) => ({
    id: l.id,
    time: localTime(l),
    at: Date.parse(l.timestamp) || undefined,
    level: l.level as LogLine['level'],
    source: l.source,
    msg: l.msg
  }));
}

export function entityHue(entity: EntityItem): number {
  switch (entity.domain) {
    case 'light':
      return 38;
    case 'switch':
      return 155;
    case 'climate':
      return 18;
    case 'fan':
      return 185;
    case 'cover':
      return 210;
    case 'lock':
      return 265;
    case 'power':
      return 44;
    default:
      return 200;
  }
}

export function sceneHue(id: string): number {
  const s = id.toLowerCase();
  if (s.includes('night') || s.includes('sleep')) return 255;
  if (s.includes('focus') || s.includes('work') || s.includes('office')) return 205;
  if (s.includes('morning') || s.includes('sun')) return 42;
  if (s.includes('evening') || s.includes('warm') || s.includes('movie')) return 28;
  return 160;
}

export function protocolTone(protocol: string): SemanticColor {
  switch (protocol.toLowerCase()) {
    case 'zigbee':
      return 'amber';
    case 'matter':
      return 'emerald';
    case 'thread':
      return 'teal';
    case 'wifi':
      return 'sky';
    case 'knx':
      return 'violet';
    case 'modbus':
      return 'orange';
    case 'virtual':
      return 'indigo';
    default:
      return 'sky';
  }
}
