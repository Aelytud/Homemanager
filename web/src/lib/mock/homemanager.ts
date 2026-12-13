/**
 * TEMPORARY mock backend for local UI work (see DataSourceBanner). A small house with
 * rooms, Zigbee/Matter devices, a PV system with battery, automations and logs. State lives
 * in memory, so switching lights, saving the dashboard or editing automations works until
 * the page reloads.
 */
import { mockError, mockUtil, type MockHandler } from '@aelytud/kronos-ui';
import type {
  ApiTokenItem,
  AreaItem,
  AutomationItem,
  AutomationRunItem,
  BridgeItem,
  DashboardLayoutResponse,
  DashboardWidgetDto,
  DeviceItem,
  Domain,
  EnergyBucket,
  EnergyDashboard,
  EntityItem,
  LogLineItem,
  OverviewResponse,
  Protocol,
  SceneItem,
  TopologyGraph
} from '../types/homemanager.js';

const now = () => new Date().toISOString();

const areas: AreaItem[] = [
  { id: 'living', name: 'Living room', floor: 'Ground floor', icon: 'sofa' },
  { id: 'kitchen', name: 'Kitchen', floor: 'Ground floor', icon: 'cooking-pot' },
  { id: 'hall', name: 'Hallway', floor: 'Ground floor', icon: 'door' },
  { id: 'office', name: 'Office', floor: 'First floor', icon: 'desk' },
  { id: 'bedroom', name: 'Bedroom', floor: 'First floor', icon: 'bed' },
  { id: 'garage', name: 'Garage', floor: 'Outside', icon: 'car' }
];

const bridges: BridgeItem[] = [
  { id: 'z2m', name: 'Zigbee2MQTT', protocol: 'zigbee', kind: 'zigbee2mqtt', endpoint: 'mqtt://10.0.20.5:1883', enabled: true, status: 'online', version: '2.1.3', deviceCount: 0, entityCount: 0, detail: 'Coordinator SLZB-06 · channel 15', lastUpdated: now() },
  { id: 'matter', name: 'Matter server', protocol: 'matter', kind: 'matter-server', endpoint: 'ws://10.0.20.6:5580', enabled: true, status: 'online', version: '6.6.1', deviceCount: 0, entityCount: 0, detail: 'Fabric 1 · Thread border router', lastUpdated: now() },
  { id: 'esphome', name: 'ESPHome', protocol: 'esphome', kind: 'esphome', endpoint: 'api://10.0.20.0/24', enabled: true, status: 'degraded', version: '2026.11.2', deviceCount: 0, entityCount: 0, detail: '1 node unreachable', lastUpdated: now() }
];

interface Seed {
  id: string;
  name: string;
  area: string;
  domain: Domain;
  protocol: Protocol;
  bridge: string;
  model: [string, string];
  state: string;
  value?: number;
  unit?: string;
  attrs?: Record<string, unknown>;
  caps?: string[];
  battery?: number;
  status?: DeviceItem['status'];
}

const seeds: Seed[] = [
  { id: 'light.living_ceiling', name: 'Ceiling', area: 'living', domain: 'light', protocol: 'zigbee', bridge: 'z2m', model: ['IKEA', 'TRÅDFRI LED1923R5'], state: 'on', attrs: { brightness: 80, hue: 38 }, caps: ['on_off', 'brightness', 'color'] },
  { id: 'light.living_floor', name: 'Floor lamp', area: 'living', domain: 'light', protocol: 'zigbee', bridge: 'z2m', model: ['Philips', 'Hue Go'], state: 'on', attrs: { brightness: 45, hue: 28 }, caps: ['on_off', 'brightness', 'color'] },
  { id: 'light.kitchen', name: 'Kitchen spots', area: 'kitchen', domain: 'light', protocol: 'matter', bridge: 'matter', model: ['Nanoleaf', 'Essentials A19'], state: 'off', attrs: { brightness: 100 }, caps: ['on_off', 'brightness'] },
  { id: 'light.hall', name: 'Hallway', area: 'hall', domain: 'light', protocol: 'zigbee', bridge: 'z2m', model: ['Aqara', 'T1 Ceiling'], state: 'off', attrs: { brightness: 60 }, caps: ['on_off', 'brightness'] },
  { id: 'light.office_desk', name: 'Desk lamp', area: 'office', domain: 'light', protocol: 'matter', bridge: 'matter', model: ['Eve', 'Light Strip'], state: 'on', attrs: { brightness: 70, hue: 210 }, caps: ['on_off', 'brightness', 'color'] },
  { id: 'light.bedroom', name: 'Bedside', area: 'bedroom', domain: 'light', protocol: 'zigbee', bridge: 'z2m', model: ['IKEA', 'TRÅDFRI E14'], state: 'off', attrs: { brightness: 30, hue: 30 }, caps: ['on_off', 'brightness'] },
  { id: 'switch.coffee', name: 'Coffee machine', area: 'kitchen', domain: 'switch', protocol: 'zigbee', bridge: 'z2m', model: ['Nous', 'A1Z Plug'], state: 'off', caps: ['on_off', 'power'] },
  { id: 'switch.office_pc', name: 'Workstation', area: 'office', domain: 'switch', protocol: 'matter', bridge: 'matter', model: ['Eve', 'Energy'], state: 'on', caps: ['on_off', 'power'] },
  { id: 'climate.living', name: 'Living room heating', area: 'living', domain: 'climate', protocol: 'zigbee', bridge: 'z2m', model: ['Tado', 'Smart Radiator Thermostat X'], state: 'heat', value: 21.4, unit: '°C', attrs: { target: 21.5, action: 'Heating' }, battery: 64 },
  { id: 'climate.office', name: 'Office heating', area: 'office', domain: 'climate', protocol: 'zigbee', bridge: 'z2m', model: ['Tado', 'Smart Radiator Thermostat X'], state: 'heat', value: 20.1, unit: '°C', attrs: { target: 20.5, action: 'Idle' }, battery: 12 },
  { id: 'sensor.living_temp', name: 'Temperature', area: 'living', domain: 'sensor', protocol: 'zigbee', bridge: 'z2m', model: ['Aqara', 'TH Sensor T1'], state: '21.4', value: 21.4, unit: '°C', battery: 88 },
  { id: 'sensor.living_humidity', name: 'Humidity', area: 'living', domain: 'sensor', protocol: 'zigbee', bridge: 'z2m', model: ['Aqara', 'TH Sensor T1'], state: '46', value: 46, unit: '%', battery: 88 },
  { id: 'sensor.bedroom_temp', name: 'Temperature', area: 'bedroom', domain: 'sensor', protocol: 'zigbee', bridge: 'z2m', model: ['Aqara', 'TH Sensor T1'], state: '18.9', value: 18.9, unit: '°C', battery: 71 },
  { id: 'sensor.bedroom_humidity', name: 'Humidity', area: 'bedroom', domain: 'sensor', protocol: 'zigbee', bridge: 'z2m', model: ['Aqara', 'TH Sensor T1'], state: '63', value: 63, unit: '%', battery: 71 },
  { id: 'sensor.office_co2', name: 'CO₂', area: 'office', domain: 'sensor', protocol: 'esphome', bridge: 'esphome', model: ['ESPHome', 'SCD41 node'], state: '912', value: 912, unit: 'ppm' },
  { id: 'sensor.outside_temp', name: 'Outside temperature', area: 'garage', domain: 'sensor', protocol: 'esphome', bridge: 'esphome', model: ['ESPHome', 'BME280 node'], state: '4.2', value: 4.2, unit: '°C' },
  { id: 'binary_sensor.front_door', name: 'Front door', area: 'hall', domain: 'binary_sensor', protocol: 'zigbee', bridge: 'z2m', model: ['Aqara', 'Door sensor P2'], state: 'off', attrs: { device_class: 'door' }, battery: 93 },
  { id: 'binary_sensor.garage_door', name: 'Garage door', area: 'garage', domain: 'binary_sensor', protocol: 'esphome', bridge: 'esphome', model: ['ESPHome', 'Reed node'], state: 'on', attrs: { device_class: 'garage_door' }, status: 'offline' },
  { id: 'binary_sensor.hall_motion', name: 'Motion', area: 'hall', domain: 'binary_sensor', protocol: 'zigbee', bridge: 'z2m', model: ['Philips', 'Hue Motion'], state: 'off', attrs: { device_class: 'motion' }, battery: 57 },
  { id: 'lock.front_door', name: 'Front door lock', area: 'hall', domain: 'lock', protocol: 'matter', bridge: 'matter', model: ['Nuki', 'Smart Lock Pro'], state: 'locked', caps: ['lock'], battery: 41 },
  { id: 'cover.living_blinds', name: 'Blinds', area: 'living', domain: 'cover', protocol: 'zigbee', bridge: 'z2m', model: ['IKEA', 'FYRTUR'], state: 'open', attrs: { position: 100 }, caps: ['open_close', 'position'], battery: 76 },
  { id: 'fan.bedroom', name: 'Ceiling fan', area: 'bedroom', domain: 'fan', protocol: 'matter', bridge: 'matter', model: ['Dreo', 'Pilot'], state: 'off', caps: ['on_off'] },
  { id: 'power.house', name: 'House consumption', area: 'garage', domain: 'power', protocol: 'mqtt', bridge: 'z2m', model: ['Shelly', 'Pro 3EM'], state: '1240', value: 1240, unit: 'W' },
  { id: 'power.solar', name: 'Solar production', area: 'garage', domain: 'power', protocol: 'mqtt', bridge: 'z2m', model: ['Fronius', 'GEN24 Plus'], state: '2860', value: 2860, unit: 'W' },
  { id: 'sensor.battery_soc', name: 'Home battery', area: 'garage', domain: 'sensor', protocol: 'mqtt', bridge: 'z2m', model: ['BYD', 'HVS 10.2'], state: '78', value: 78, unit: '%' }
];

const devices: DeviceItem[] = seeds.map((s, i) => ({
  id: `dev-${s.id.split('.')[1]}`,
  name: `${areas.find((a) => a.id === s.area)?.name ?? ''} ${s.name}`.trim(),
  areaId: s.area,
  protocol: s.protocol,
  bridgeId: s.bridge,
  manufacturer: s.model[0],
  model: s.model[1],
  swVersion: ['1.0.24', '2.3.1', '0.9.8', '3.12.0'][i % 4]!,
  ieeeOrNodeId: s.protocol === 'zigbee' ? `0x00158d00${(0x45a1c0 + i * 977).toString(16)}` : `node-${12 + i}`,
  status: s.status ?? 'online',
  lqi: s.protocol === 'zigbee' ? 60 + ((i * 37) % 190) : null,
  batteryPct: s.battery ?? null,
  lastSeen: mockUtil.ago((i * 47 + 5) * 1000),
  metadata: {}
}));

const entities: EntityItem[] = seeds.map((s, i) => ({
  id: s.id,
  deviceId: devices[i]!.id,
  areaId: s.area,
  bridgeId: s.bridge,
  protocol: s.protocol,
  name: s.name,
  domain: s.domain,
  state: s.state,
  numericValue: s.value ?? null,
  unit: s.unit ?? null,
  attributes: s.attrs ?? {},
  capabilities: s.caps ?? [],
  lastChanged: mockUtil.ago((i * 311 + 60) * 1000),
  lastUpdated: mockUtil.ago((i * 13 + 2) * 1000)
}));

for (const b of bridges) {
  b.deviceCount = devices.filter((d) => d.bridgeId === b.id).length;
  b.entityCount = entities.filter((e) => e.bridgeId === b.id).length;
}

let automations: AutomationItem[] = [
  { id: 'evening-lights', name: 'Evening lights', description: 'Living room lights on at sunset when someone is home.', enabled: true, triggers: [{ type: 'time', at: '17:45' }], conditions: [{ type: 'state', entity_id: 'lock.front_door', is: 'locked' }], actions: [{ type: 'call_service', entity_id: 'light.living_ceiling', action: 'turn_on', params: { brightness: 70 } }, { type: 'call_service', entity_id: 'light.living_floor', action: 'turn_on' }] },
  { id: 'hall-motion', name: 'Hallway motion light', description: 'Hallway light for 2 minutes on motion after dark.', enabled: true, triggers: [{ type: 'state', entity_id: 'binary_sensor.hall_motion', to: 'on' }], conditions: [{ type: 'time_range', after: '18:00', before: '07:00' }], actions: [{ type: 'call_service', entity_id: 'light.hall', action: 'turn_on' }, { type: 'delay', seconds: 120 }, { type: 'call_service', entity_id: 'light.hall', action: 'turn_off' }] },
  { id: 'co2-alert', name: 'Office CO₂ warning', description: 'Log a warning when CO₂ goes above 1000 ppm.', enabled: true, triggers: [{ type: 'numeric_state', entity_id: 'sensor.office_co2', above: 1000 }], conditions: [], actions: [{ type: 'log', level: 'warn', message: 'Open the office window' }] },
  { id: 'surplus-coffee', name: 'Solar surplus pre-heat', description: 'Turn on the coffee machine when solar surplus is above 1.5 kW.', enabled: false, triggers: [{ type: 'numeric_state', entity_id: 'power.solar', above: 2700 }], conditions: [{ type: 'time_range', after: '07:00', before: '09:00' }], actions: [{ type: 'call_service', entity_id: 'switch.coffee', action: 'turn_on' }] },
  { id: 'good-night', name: 'Good night', description: 'Everything off and the door locked at 23:30.', enabled: true, triggers: [{ type: 'time', at: '23:30' }], conditions: [], actions: [{ type: 'activate_scene', scene_id: 'night' }] }
];

let runs: AutomationRunItem[] = Array.from({ length: 14 }, (_, i) => {
  const a = automations[i % automations.length]!;
  return { id: `run-${i}`, automationId: a.id, automationName: a.name, triggerSource: a.triggers[0]?.type ?? 'manual', status: i === 3 ? 'failed' : 'success', detail: i === 3 ? 'garage door node unreachable' : `${a.actions.length} actions`, executedAt: mockUtil.ago((i * 53 + 4) * 60_000) };
});

let scenes: SceneItem[] = [
  { id: 'movie', name: 'Movie night', description: 'Dim living room, blinds down', entities: [{ entity_id: 'light.living_ceiling', action: 'turn_off' }, { entity_id: 'light.living_floor', action: 'turn_on', params: { brightness: 20 } }, { entity_id: 'cover.living_blinds', action: 'close' }] },
  { id: 'morning', name: 'Good morning', description: 'Kitchen on, coffee on, blinds up', entities: [{ entity_id: 'light.kitchen', action: 'turn_on' }, { entity_id: 'switch.coffee', action: 'turn_on' }, { entity_id: 'cover.living_blinds', action: 'open' }] },
  { id: 'away', name: 'Away', description: 'All lights off, door locked', entities: [{ entity_id: 'lock.front_door', action: 'lock' }] },
  { id: 'night', name: 'Night', description: 'All off, bedside dim', entities: [{ entity_id: 'light.bedroom', action: 'turn_on', params: { brightness: 10 } }] }
];

const SOURCES = ['zigbee2mqtt', 'matter', 'esphome', 'automation', 'api', 'energy'];
const MSGS: [string, string][] = [
  ['info', 'light.living_ceiling turned on (brightness 80)'],
  ['info', 'Automation "Hallway motion light" ran in 42 ms'],
  ['warn', 'Device dev-office (Tado) battery low: 12 %'],
  ['info', 'sensor.office_co2 = 912 ppm'],
  ['error', 'ESPHome node garage-reed: connection refused (10.0.20.41:6053)'],
  ['info', 'Battery charging at 1.1 kW, SoC 78 %'],
  ['debug', 'MQTT zigbee2mqtt/bridge/state online'],
  ['info', 'lock.front_door locked by automation "Good night"']
];
let logs: LogLineItem[] = Array.from({ length: 120 }, (_, i) => {
  const [level, msg] = MSGS[i % MSGS.length]!;
  const t = new Date(Date.now() - (120 - i) * 37_000);
  return { id: i + 1, time: t.toTimeString().slice(0, 8), timestamp: t.toISOString(), level, source: SOURCES[i % SOURCES.length]!, msg };
});

const tokens: ApiTokenItem[] = [
  { id: 'tok-1', subject: 'mock-admin', username: 'elia', displayName: 'Elia', groups: ['grp-admins'], name: 'Grafana scraper', tokenPrefix: 'hm_7f3a', lastUsedAt: mockUtil.ago(4 * 60_000), createdAt: mockUtil.ago(40 * 86_400_000) },
  { id: 'tok-2', subject: 'mock-admin', username: 'elia', displayName: 'Elia', groups: ['grp-admins'], name: 'Phone shortcuts', tokenPrefix: 'hm_19bd', lastUsedAt: null, createdAt: mockUtil.ago(3 * 86_400_000) }
];

const DEFAULT_WIDGETS: DashboardWidgetDto[] = [
  { id: 'w-living', kind: 'area', title: 'Living room', span: 4, config: { areaId: 'living', w: 4, h: 5 } },
  { id: 'w-energy', kind: 'energy_flow', title: 'Energy now', span: 5, config: { w: 5, h: 5 } },
  { id: 'w-climate', kind: 'climate', title: 'Living room heating', span: 3, config: { entityId: 'climate.living', w: 3, h: 5 } },
  { id: 'w-scenes', kind: 'scenes', title: 'Scenes', span: 6, config: { w: 6, h: 2 } },
  { id: 'w-door', kind: 'entity', title: 'Front door lock', span: 3, config: { entityId: 'lock.front_door', w: 3, h: 2 } },
  { id: 'w-coffee', kind: 'entity', title: 'Coffee machine', span: 3, config: { entityId: 'switch.coffee', w: 3, h: 2 } },
  { id: 'w-office', kind: 'area', title: 'Office', span: 4, config: { areaId: 'office', w: 4, h: 4 } },
  { id: 'w-bedroom', kind: 'area', title: 'Bedroom', span: 4, config: { areaId: 'bedroom', w: 4, h: 4 } },
  { id: 'w-co2', kind: 'sensor_graph', title: 'Office CO₂', span: 4, config: { entityId: 'sensor.office_co2', w: 4, h: 4 } },
  { id: 'w-auto', kind: 'automations', title: 'Automations', span: 6, config: { w: 6, h: 4 } },
  { id: 'w-activity', kind: 'activity', title: 'Recent activity', span: 6, config: { w: 6, h: 4 } }
];
const PANEL_WIDGETS: DashboardWidgetDto[] = [
  { id: 'p-clock', kind: 'clock', title: 'Clock', span: 5, config: { w: 5, h: 3 } },
  { id: 'p-alerts', kind: 'alerts', title: 'Needs attention', span: 7, config: { w: 7, h: 3 } },
  { id: 'p-scenes', kind: 'scenes', title: 'Scenes', span: 12, config: { w: 12, h: 2 } },
  { id: 'p-rooms', kind: 'rooms', title: 'Rooms', span: 12, config: { w: 12, h: 6 } }
];
let dashboards: DashboardLayoutResponse[] = [
  { dashboardId: 'home', title: 'Home', icon: null, position: 0, widgets: structuredClone(DEFAULT_WIDGETS), updatedAt: now() },
  { dashboardId: 'd-hallway', title: 'Hallway panel', icon: null, position: 1, widgets: structuredClone(PANEL_WIDGETS), updatedAt: now() }
];
function dash(id: string): DashboardLayoutResponse {
  return dashboards.find((d) => d.dashboardId === id) ?? mockError(404, 'dashboard not found');
}

function entity(id: string): EntityItem {
  return entities.find((e) => e.id === id) ?? mockError(404, `Entity ${id} not found`);
}

function setState(e: EntityItem, state: string, attrs: Record<string, unknown> = {}): EntityItem {
  e.state = state;
  e.attributes = { ...e.attributes, ...attrs };
  e.lastChanged = e.lastUpdated = now();
  return e;
}

function command(id: string, action: string, params: Record<string, unknown> = {}): EntityItem {
  const e = entity(id);
  if (action === 'turn_on') return setState(e, 'on', params);
  if (action === 'turn_off') return setState(e, 'off');
  if (action === 'toggle') return setState(e, e.state === 'on' ? 'off' : 'on');
  if (action === 'lock') return setState(e, 'locked');
  if (action === 'unlock') return setState(e, 'unlocked');
  if (action === 'open') return setState(e, 'open', { position: 100 });
  if (action === 'close') return setState(e, 'closed', { position: 0 });
  if (action === 'set_position') return setState(e, Number(params.position) > 0 ? 'open' : 'closed', params);
  if (action === 'set_brightness') return setState(e, Number(params.brightness) > 0 ? 'on' : 'off', params);
  if (action === 'set_temperature') return setState(e, e.state, { target: params.temperature });
  if (action === 'set_color') return setState(e, 'on', params);
  mockError(422, `Unsupported action ${action} for ${id}`);
}

// --- Energy --------------------------------------------------------------------
function energyFor(range: 'day' | 'week' | 'month'): EnergyDashboard {
  const n = range === 'day' ? 24 : range === 'week' ? 7 : 30;
  const buckets: EnergyBucket[] = Array.from({ length: n }, (_, i) => {
    const sun = range === 'day' ? Math.max(0, Math.sin(((i - 6) / 13) * Math.PI)) * 3.1 : 9 + ((i * 7) % 11);
    const home = range === 'day' ? 0.35 + (i >= 6 && i <= 8 ? 0.9 : 0) + (i >= 17 && i <= 22 ? 1.2 : 0) : 11 + ((i * 5) % 6);
    const toHome = Math.min(sun, home);
    const surplus = Math.max(0, sun - home);
    const charge = Math.min(surplus, range === 'day' ? 1.2 : 4);
    const exportK = surplus - charge;
    const discharge = range === 'day' && (i >= 19 || i < 2) ? Math.min(0.6, home - toHome) : 0;
    const imp = Math.max(0, home - toHome - discharge);
    const label = range === 'day' ? `${String(i).padStart(2, '0')}:00` : range === 'week' ? ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'][i]! : `${i + 1}`;
    const r = (v: number) => Math.round(v * 100) / 100;
    return { label, tip: label, solarKwh: r(sun), gridImportKwh: r(imp), gridExportKwh: r(exportK), batteryChargeKwh: r(charge), batteryDischargeKwh: r(discharge), homeKwh: r(home) };
  });
  const sum = (k: keyof EnergyBucket) => Math.round(buckets.reduce((a, b) => a + (b[k] as number), 0) * 10) / 10;
  const solar = sum('solarKwh');
  const exp = sum('gridExportKwh');
  const home = sum('homeKwh');
  const imp = sum('gridImportKwh');
  const solarW = Number(entity('power.solar').numericValue);
  const homeW = Number(entity('power.house').numericValue);
  const charge = Math.min(Math.max(0, solarW - homeW), 1100);
  const surplus = solarW - homeW - charge;
  return {
    range,
    flow: { solarW, homeW, gridImportW: Math.max(0, -surplus), gridExportW: Math.max(0, surplus), batteryChargeW: charge, batteryDischargeW: 0, batterySocPct: Number(entity('sensor.battery_soc').numericValue), hasBattery: true },
    totals: { solarKwh: solar, homeKwh: home, gridImportKwh: imp, gridExportKwh: exp, batteryChargedKwh: sum('batteryChargeKwh'), batteryDischargedKwh: sum('batteryDischargeKwh'), selfConsumptionPct: Math.round(((solar - exp) / Math.max(solar, 0.1)) * 100), selfSufficiencyPct: Math.round(((home - imp) / Math.max(home, 0.1)) * 100) },
    buckets,
    byDevice: [
      { entityId: 'switch.office_pc', name: 'Workstation', area: 'Office', powerW: 186, energyKwh: 2.4, sharePct: 21 },
      { entityId: 'switch.coffee', name: 'Coffee machine', area: 'Kitchen', powerW: 0, energyKwh: 0.6, sharePct: 5 },
      { entityId: 'climate.living', name: 'Heat pump (living)', area: 'Living room', powerW: 620, energyKwh: 5.8, sharePct: 50 },
      { entityId: 'light.living_ceiling', name: 'Lights', area: 'House', powerW: 42, energyKwh: 0.5, sharePct: 4 },
      { entityId: 'power.house', name: 'Other', area: 'House', powerW: 392, energyKwh: 2.3, sharePct: 20 }
    ],
    updatedAt: now()
  };
}

// --- Overview --------------------------------------------------------------------
function overview(): OverviewResponse {
  const labels = Array.from({ length: 48 }, (_, i) => `${String(Math.floor(i / 2)).padStart(2, '0')}:${i % 2 ? '30' : '00'}`);
  const curve = (shift: number) => labels.map((_, i) => Math.round(380 + Math.sin((i + shift) / 5) * 220 + (i > 34 && i < 44 ? 900 : 0) + ((i * 37) % 90)));
  const timeline = runs.slice(0, 6).map((r) => ({ time: new Date(r.executedAt).toTimeString().slice(0, 5), title: r.automationName, actor: r.triggerSource, detail: r.detail, meta: null, tone: r.status === 'failed' ? 'danger' : null, live: false }));
  return {
    summary: { onlineDevices: devices.filter((d) => d.status === 'online').length, devices: devices.length, entities: entities.length, degraded: devices.filter((d) => d.status !== 'online').length, activeLights: entities.filter((e) => e.domain === 'light' && e.state === 'on').length, automations: automations.length, scenes: scenes.length, storage: 'postgres' },
    telemetry: { labels, currentW: curve(0), yesterdayW: curve(3), hourlyKwh: labels.filter((_, i) => i % 2 === 0).map((l, i) => ({ label: l, tip: l, value: Math.round((0.3 + Math.abs(Math.sin(i / 4))) * 100) / 100 })), byArea: areas.map((a, i) => ({ label: a.name, value: 10 + i * 7, display: `${(0.4 + i * 0.3).toFixed(1)} kWh` })), currentPowerW: Number(entity('power.house').numericValue), energyTodayKwh: 11.6, energyDeltaPct: -8 },
    keyMetrics: [],
    uptime: Array.from({ length: 30 }, (_, i) => (i === 21 ? 'degraded' : 'up')),
    timeline
  };
}

// --- Topology --------------------------------------------------------------------
function topology(): TopologyGraph {
  const nodes = [
    { id: 'hub', name: 'Homemanager', x: 360, y: 40, kind: 'gateway', kindLabel: 'Hub', addr: '10.0.20.2', facts: 'v0.3.0', status: { tone: 'success' as const, label: 'Online' }, meters: [], protocol: 'virtual' as const },
    ...bridges.map((b, i) => ({ id: b.id, name: b.name, x: 120 + i * 240, y: 200, kind: 'switch', kindLabel: b.protocol, addr: b.endpoint.replace(/^\w+:\/\//, ''), facts: `${b.deviceCount} devices`, status: { tone: b.status === 'online' ? ('success' as const) : ('warning' as const), label: b.status }, meters: [], protocol: b.protocol }))
  ];
  return { zones: [], nodes, links: bridges.map((b, i) => ({ from: 'hub', to: b.id, points: [[360, 80], [360, 140], [120 + i * 240, 140], [120 + i * 240, 200]] as [number, number][], speed: '1g', state: b.status === 'online' ? 'up' : 'degraded', label: null, ports: ['eth0', b.protocol] as [string, string], rate: '', flow: null })) };
}

// --- Live simulation ---------------------------------------------------------------
/** Nudges sensors and power a little; the app calls this on a timer in mock mode. */
export function tickMock(): EntityItem[] {
  const changed: EntityItem[] = [];
  const nudge = (id: string, spread: number, lo: number, hi: number, digits = 1) => {
    const e = entities.find((x) => x.id === id);
    if (!e || e.numericValue == null) return;
    const v = Math.min(hi, Math.max(lo, e.numericValue + (Math.random() - 0.5) * spread));
    e.numericValue = Number(v.toFixed(digits));
    e.state = String(e.numericValue);
    e.lastUpdated = now();
    changed.push({ ...e });
  };
  nudge('power.house', 160, 380, 4200, 0);
  nudge('power.solar', 220, 0, 6800, 0);
  nudge('sensor.office_co2', 40, 420, 1400, 0);
  nudge('sensor.living_temp', 0.2, 19, 24);
  nudge('climate.living', 0.15, 19, 24);
  return changed;
}

export const homemanagerMock: Record<string, MockHandler> = {
  'GET /instance': () => ({ name: 'Homemanager', subtitle: 'Smart home', storage: 'postgres' }),
  'GET /overview': () => overview(),
  'GET /energy': ({ query }) => energyFor((query.get('range') as 'day' | 'week' | 'month') ?? 'day'),
  'GET /dashboards': () => dashboards,
  'POST /dashboards': ({ body }) => {
    const b = body as { title: string };
    if (!b.title?.trim()) mockError(422, 'a dashboard needs a name');
    const d: DashboardLayoutResponse = { dashboardId: `d-${Math.random().toString(36).slice(2, 10)}`, title: b.title.trim(), icon: null, position: Math.max(...dashboards.map((x) => x.position)) + 1, widgets: [], updatedAt: now() };
    dashboards.push(d);
    return d;
  },
  'GET /dashboards/:id': ({ params }) => dash(params.id!),
  'PUT /dashboards/:id': ({ params, body }) => {
    const cur = dash(params.id!);
    const b = body as { widgets: DashboardWidgetDto[]; title?: string; position?: number };
    Object.assign(cur, { widgets: b.widgets, title: b.title?.trim() || cur.title, position: b.position ?? cur.position, updatedAt: now() });
    dashboards.sort((a, x) => a.position - x.position);
    return cur;
  },
  'POST /dashboards/:id/reset': ({ params }) => {
    const cur = dash(params.id!);
    Object.assign(cur, { widgets: params.id === 'home' ? structuredClone(DEFAULT_WIDGETS) : [], updatedAt: now() });
    return cur;
  },
  'DELETE /dashboards/:id': ({ params }) => {
    if (params.id === 'home') mockError(409, 'the home dashboard cannot be deleted');
    dash(params.id!);
    dashboards = dashboards.filter((d) => d.dashboardId !== params.id);
    return null;
  },
  'GET /areas': () => ({ areas }),
  'POST /areas': ({ body }) => {
    const a = body as AreaItem;
    const area = { ...a, id: a.id || a.name.toLowerCase().replace(/\W+/g, '-') };
    areas.push(area);
    return { area };
  },
  'PUT /areas/:id': ({ params, body }) => {
    const i = areas.findIndex((a) => a.id === params.id);
    if (i < 0) mockError(404, 'Area not found');
    areas[i] = body as AreaItem;
    return { area: areas[i] };
  },
  'DELETE /areas/:id': ({ params }) => {
    areas.splice(areas.findIndex((a) => a.id === params.id), 1);
  },
  'GET /devices': () => ({ devices }),
  'GET /entities': () => ({ entities }),
  'GET /entities/:id/history': ({ params }) => {
    const e = entity(params.id!);
    const base = e.numericValue ?? (e.state === 'on' ? 1 : 0);
    return { entityId: e.id, unit: e.unit, points: mockUtil.series(96, base, Math.max(0.4, Math.abs(base) * 0.04), 15 * 60_000).map((p) => ({ recordedAt: new Date(p.t).toISOString(), numericValue: p.v })) };
  },
  'POST /entities/:id/command': ({ params, body }) => {
    const b = body as { action: string; params?: Record<string, unknown> };
    return { entity: { ...command(params.id!, b.action, b.params) } };
  },
  'GET /bridges': () => ({ bridges }),
  'POST /bridges/:id/pair': ({ params }) => ({ pairing: { bridgeId: params.id, started: true, message: 'Pairing open for 120 s. Put the device into pairing mode.' } }),
  'GET /topology': () => ({ topology: topology() }),
  'GET /automations': () => ({ automations }),
  'GET /automations/runs': () => ({ runs }),
  'POST /automations': ({ body }) => {
    const a = body as AutomationItem;
    if (automations.some((x) => x.id === a.id)) mockError(409, `Automation ${a.id} already exists`, [{ field: 'id', message: 'Already taken' }]);
    automations = [...automations, a];
    return { automation: a };
  },
  'PUT /automations/:id': ({ params, body }) => {
    automations = automations.map((a) => (a.id === params.id ? (body as AutomationItem) : a));
    return { automation: body };
  },
  'DELETE /automations/:id': ({ params }) => {
    automations = automations.filter((a) => a.id !== params.id);
  },
  'POST /automations/:id/toggle': ({ params, body }) => {
    const a = automations.find((x) => x.id === params.id) ?? mockError(404, 'Automation not found');
    a.enabled = Boolean((body as { enabled: boolean }).enabled);
    return { automation: a };
  },
  'POST /automations/:id/trigger': ({ params }) => {
    const a = automations.find((x) => x.id === params.id) ?? mockError(404, 'Automation not found');
    for (const act of a.actions) if (act.type === 'call_service') command(act.entity_id, act.action, act.params);
    const run = { id: mockUtil.id('run-'), automationId: a.id, automationName: a.name, triggerSource: 'manual', status: 'success', detail: `${a.actions.length} actions`, executedAt: now() };
    runs = [run, ...runs];
    return { run };
  },
  'GET /scenes': () => ({ scenes }),
  'POST /scenes': ({ body }) => {
    scenes = [...scenes, body as SceneItem];
    return { scene: body };
  },
  'PUT /scenes/:id': ({ params, body }) => {
    scenes = scenes.map((s) => (s.id === params.id ? (body as SceneItem) : s));
    return { scene: body };
  },
  'DELETE /scenes/:id': ({ params }) => {
    scenes = scenes.filter((s) => s.id !== params.id);
  },
  'POST /scenes/:id/activate': ({ params }) => {
    const s = scenes.find((x) => x.id === params.id) ?? mockError(404, 'Scene not found');
    for (const t of s.entities) command(t.entity_id, t.action, t.params);
    return { activated: true };
  },
  'GET /logs': () => ({ lines: logs }),
  'GET /tokens': () => ({ tokens }),
  'POST /tokens': ({ body }) => {
    const record = { ...tokens[0]!, id: mockUtil.id('tok-'), name: (body as { name: string }).name, tokenPrefix: `hm_${mockUtil.id().slice(0, 4)}`, lastUsedAt: null, createdAt: now() };
    tokens.push(record);
    return { token: `${record.tokenPrefix}_${mockUtil.id()}${mockUtil.id()}`, record };
  },
  'DELETE /tokens/:id': ({ params }) => {
    tokens.splice(tokens.findIndex((t) => t.id === params.id), 1);
  },
  // RBAC (kronos-rbac)
  'GET /rbac/permissions': () => ({
    groupPrefix: 'grp-homemanager-',
    permissions: [
      ['home.read', 'Home', 'View the home dashboard', 'read'],
      ['devices.read', 'Devices', 'View devices and entities', 'read'],
      ['devices.control', 'Devices', 'Switch lights, locks and climate', 'write'],
      ['automations.read', 'Automations', 'View automations and runs', 'read'],
      ['automations.manage', 'Automations', 'Create, edit and delete automations', 'manage'],
      ['energy.read', 'Energy', 'View solar and energy data', 'read'],
      ['bridges.read', 'Bridges', 'View bridges and topology', 'read'],
      ['bridges.manage', 'Bridges', 'Pair devices and change bridges', 'manage'],
      ['logs.read', 'System', 'Read event logs', 'read'],
      ['tokens.manage', 'System', 'Manage API tokens', 'manage'],
      ['rbac.read', 'Access', 'View access groups', 'read'],
      ['rbac.manage', 'Access', 'Edit access groups', 'manage']
    ].map(([key, domain, label, access]) => ({ key, domain, label, description: label, access }))
  }),
  'GET /rbac/groups': () => ({ groupPrefix: 'grp-homemanager-', adminGroups: ['grp-admins'], groups: rbacGroups }),
  'PUT /rbac/groups/:name': ({ params, body }) => {
    const b = body as { description?: string | null; permissions: string[] };
    const g = { name: params.name!, description: b.description ?? null, permissions: b.permissions, builtin: false, autoDiscovered: false, updatedAt: now() };
    rbacGroups = rbacGroups.some((x) => x.name === g.name) ? rbacGroups.map((x) => (x.name === g.name ? g : x)) : [...rbacGroups, g];
    return g;
  },
  'DELETE /rbac/groups/:name': ({ params }) => {
    rbacGroups = rbacGroups.filter((g) => g.name !== params.name);
    return { deleted: true };
  }
};

let rbacGroups: { name: string; description: string | null; permissions: string[]; builtin: boolean; autoDiscovered: boolean; updatedAt: string }[] = [
  { name: 'grp-admins', description: 'Full access', permissions: ['*'], builtin: true, autoDiscovered: false, updatedAt: now() },
  { name: 'grp-homemanager-family', description: 'Everyday control', permissions: ['home.read', 'devices.read', 'devices.control', 'energy.read'], builtin: false, autoDiscovered: false, updatedAt: now() },
  { name: 'grp-homemanager-guests', description: null, permissions: [], builtin: false, autoDiscovered: true, updatedAt: now() }
];
