import type { EnergyPart } from '@aelytud/kronos-ui';
import type { EnergyBattery, EnergyDeviceBreakdown, EnergyFlow } from '$lib/types/homemanager.js';

/** "220 W", "2.40 kW". */
export const watts = (w: number): string => (w >= 1000 ? `${(w / 1000).toFixed(2)} kW` : `${Math.round(w)} W`);
export const kwh = (n: number): string => `${n.toFixed(1)} kWh`;
/** "36 min", "2.5 h". */
export const minutes = (m: number): string => (m >= 120 ? `${(m / 60).toFixed(1)} h` : `${Math.round(m)} min`);

/** "Office desk" for "Office desk Power": that it is power is clear. */
export const meterName = (n: string): string => n.replace(/ (power|load)$/i, '');

/** All arrays as one and all batteries of the house as one, with the mean charge. */
function merged(flow: EnergyFlow): EnergyFlow {
  const storages = flow.batteries.filter((b) => b.kind === 'storage');
  if (storages.length < 2) return { ...flow, arrays: [] };
  const known = storages.filter((b) => b.socPct !== null);
  const one: EnergyBattery = {
    ...storages[0]!,
    deviceId: 'batteries',
    name: `${storages.length} batteries`,
    socPct: known.length ? known.reduce((n, b) => n + (b.socPct ?? 0), 0) / known.length : null,
    chargeW: flow.batteryChargeW,
    dischargeW: flow.batteryDischargeW,
    runtimeMin: null
  };
  return { ...flow, arrays: [], batteries: [one, ...flow.batteries.filter((b) => b.kind !== 'storage')] };
}

/**
 * The two sides of the flow diagram: every array, battery and the grid that gives power, and what
 * takes it. The largest devices come by name; overlapping meters are left out so nothing counts twice.
 * `slots` limits each side for a small card: arrays and batteries become one entry each.
 */
export function energyParts(full: EnergyFlow, devices: EnergyDeviceBreakdown[], slots?: number): { sources: EnergyPart[]; uses: EnergyPart[] } {
  const flow = slots ? merged(full) : full;
  const extra = 1 + flow.batteries.filter((b) => b.kind === 'storage' && b.chargeW > 0).length + (flow.gridExportW > 0 ? 1 : 0);
  const maxDevices = slots ? Math.max(0, slots - extra) : 8;
  const storages = flow.batteries.filter((b) => b.kind === 'storage');
  const backups = flow.batteries.filter((b) => b.kind === 'backup');
  const onBattery = (b: EnergyBattery) => b.state === 'discharging' || b.state === 'low';

  const sources: EnergyPart[] = flow.arrays.length
    ? flow.arrays.map((a) => ({ id: a.entityId, name: meterName(a.name), watts: Math.max(0, a.watts), kind: 'solar' }))
    : flow.hasSolar
      ? [{ id: 'solar', name: 'Solar', watts: flow.solarW, kind: 'solar' }]
      : [];
  for (const b of storages) {
    if (b.chargeW > 0) continue;
    sources.push({ id: b.deviceId, name: b.name, watts: b.dischargeW, kind: 'battery', level: b.socPct, detail: b.dischargeW > 0 ? (b.runtimeMin ? `${minutes(b.runtimeMin)} left` : 'Discharging') : 'Idle' });
  }
  if (flow.hasGridMeter || flow.gridImportW > 0) sources.push({ id: 'grid', name: 'Grid', watts: flow.gridImportW, kind: 'grid' });

  const uses: EnergyPart[] = [];
  let left = flow.homeW;
  for (const d of [...devices].sort((a, b) => b.powerW - a.powerW)) {
    if (uses.length >= maxDevices) break;
    if (d.powerW < 1 || d.powerW > left + 1) continue;
    const ups = backups.find((b) => b.trendEntityId === d.entityId);
    uses.push({
      id: d.entityId,
      name: ups?.name ?? meterName(d.name),
      watts: d.powerW,
      kind: 'use',
      detail: ups ? (onBattery(ups) ? 'On battery' : 'On mains') : d.area || undefined,
      level: ups?.socPct
    });
    left -= d.powerW;
  }
  if (left >= 1) uses.push({ id: 'rest', name: uses.length ? 'Everything else' : 'Home', watts: left, kind: uses.length ? 'rest' : 'use' });
  for (const b of storages) {
    if (b.chargeW > 0) uses.push({ id: b.deviceId, name: b.name, watts: b.chargeW, kind: 'battery', level: b.socPct, detail: 'Charging' });
  }
  if (flow.gridExportW > 0) uses.push({ id: 'export', name: 'Sold to the grid', watts: flow.gridExportW, kind: 'grid' });
  return { sources, uses };
}
