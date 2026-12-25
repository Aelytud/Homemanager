import type { IconName, RailIconName, Tone } from '@aelytud/kronos-ui';
import type { EntityItem } from './types/homemanager.js';

/** Presentation helpers for entities: icon, on/off and the state as people read it. */

export function entityIcon(e: EntityItem): IconName | RailIconName {
  const cls = String(e.attributes.device_class ?? '');
  if (e.attributes.ups_role) return e.attributes.ups_role === 'load' ? 'zap' : 'battery';
  switch (e.domain) {
    case 'light':
      return 'lightbulb';
    case 'switch':
      return 'plug';
    case 'fan':
      return 'fan';
    case 'cover':
      return 'blinds';
    case 'lock':
      return e.state === 'locked' ? 'lock' : 'unlock';
    case 'power':
      return e.id.includes('solar') ? 'sun' : 'zap';
    case 'climate':
      return 'flame';
    case 'binary_sensor':
      return isOpening(e) ? 'door' : cls === 'motion' || cls === 'occupancy' ? 'activity' : cls === 'smoke' ? 'flame' : cls === 'moisture' ? 'droplet' : 'broadcast';
    default:
      if (e.unit === '°C') return 'thermometer';
      if (e.unit === '%' && e.name.toLowerCase().includes('humid')) return 'droplet';
      if (e.id.includes('battery')) return 'battery';
      return 'gauge';
  }
}

/** A door or window contact. */
export function isOpening(e: EntityItem): boolean {
  return e.domain === 'binary_sensor' && ['door', 'window', 'garage_door', 'opening', 'contact'].includes(String(e.attributes.device_class ?? ''));
}

/** "Kitchen window" instead of "Kitchen window Opening": bridges append what is measured. */
export function plainName(e: EntityItem): string {
  // A device can have several readings: there the label tells them apart.
  return e.domain === 'sensor' || e.domain === 'power' ? e.name : baseName(e);
}

/** The name without what is measured: "Living room air" for "Living room air CO₂". */
export function baseName(e: EntityItem): string {
  const label = String(e.attributes.label ?? '');
  const rest = label && e.name.endsWith(` ${label}`) ? e.name.slice(0, -label.length).trim() : '';
  return rest || e.name;
}

export function isControllable(e: EntityItem): boolean {
  return ['light', 'switch', 'fan', 'cover', 'lock'].includes(e.domain);
}

export function isOn(e: EntityItem): boolean {
  if (e.domain === 'lock') return e.state === 'locked';
  if (e.domain === 'cover') return e.state === 'open';
  if (e.domain === 'binary_sensor') return e.state === 'on';
  return e.state === 'on' || e.state === 'heat';
}

export function entityBrightness(e: EntityItem): number {
  const raw =
    typeof e.attributes.brightness === 'number'
      ? e.attributes.brightness
      : typeof e.numericValue === 'number'
        ? e.numericValue
        : 100;
  return Math.max(0, Math.min(100, Math.round(raw)));
}

export function entityPosition(e: EntityItem): number {
  const raw =
    typeof e.attributes.position === 'number'
      ? e.attributes.position
      : typeof e.numericValue === 'number'
        ? e.numericValue
        : 100;
  return Math.max(0, Math.min(100, Math.round(raw)));
}

export function entityTargetTemp(e: EntityItem): number | null {
  if (typeof e.attributes.target === 'number') return e.attributes.target;
  if (typeof e.numericValue === 'number') return e.numericValue;
  return null;
}

export function entityCurrentTemp(e: EntityItem): number | null {
  if (typeof e.attributes.current === 'number') return e.attributes.current;
  if (typeof e.numericValue === 'number') return e.numericValue;
  return null;
}

export function isRunError(status: string): boolean {
  return status !== 'ok';
}

export function formatRunStatus(status: string): string {
  switch (status) {
    case 'ok':
      return 'ok';
    case 'partial_error':
      return 'partial error';
    case 'cancelled':
      return 'cancelled';
    default:
      return status.replaceAll('_', ' ');
  }
}

export function formatRunDetail(detail: string): string {
  const trimmed = detail.trim();
  if (trimmed.startsWith('[')) {
    try {
      const parsed = JSON.parse(trimmed) as unknown;
      if (Array.isArray(parsed)) {
        return parsed.map((item) => String(item)).join(', ');
      }
    } catch {
      // Fall back to raw detail string when not valid JSON.
    }
  }
  return detail;
}

export function stateText(e: EntityItem): string {
  const cls = String(e.attributes.device_class ?? '');
  if (e.state === 'unknown' && e.numericValue == null) return 'No reading yet';
  if (e.domain === 'binary_sensor') {
    if (isOpening(e)) return e.state === 'on' ? 'Open' : 'Closed';
    if (cls === 'smoke' || cls === 'gas') return e.state === 'on' ? 'Alarm' : 'Clear';
    if (cls === 'moisture') return e.state === 'on' ? 'Wet' : 'Dry';
    if (cls === 'motion') return e.state === 'on' ? 'Motion' : 'Clear';
    return e.state === 'on' ? 'Detected' : 'Clear';
  }
  if (e.domain === 'lock') return e.state === 'locked' ? 'Locked' : 'Unlocked';
  if (e.domain === 'cover') return e.state === 'open' ? `Open ${entityPosition(e)} %` : 'Closed';
  if (e.domain === 'light') return e.state === 'on' ? `On, ${entityBrightness(e)} %` : 'Off';
  if (e.domain === 'climate') {
    const cur = entityCurrentTemp(e);
    const tgt = entityTargetTemp(e);
    return cur === null ? `Set to ${tgt ?? '?'} °C` : `${cur} °C, set to ${tgt ?? '?'} °C`;
  }
  if (e.numericValue != null) {
    if (e.attributes.ups_role === 'runtime') return e.numericValue >= 120 ? `${(e.numericValue / 60).toFixed(1)} h` : `${Math.round(e.numericValue)} min`;
    if (e.unit === 'W' && Math.abs(e.numericValue) >= 1000) return `${(e.numericValue / 1000).toFixed(2)} kW`;
    return `${e.numericValue}${e.unit ? (e.unit === '%' ? ' %' : ` ${e.unit}`) : ''}`;
  }
  return e.state === 'on' ? 'On' : e.state === 'off' ? 'Off' : e.state;
}

export function stateTone(e: EntityItem): Tone | undefined {
  if (e.id.includes('co2') && (e.numericValue ?? 0) > 1000) return 'warning';
  if (e.unit === '%' && e.name.toLowerCase().includes('humid') && (e.numericValue ?? 0) > 60) return 'warning';
  if (e.domain === 'lock' && e.state !== 'locked') return 'warning';
  if (isOpening(e) && e.state === 'on') return 'warning';
  if (e.domain === 'binary_sensor' && ['smoke', 'gas', 'moisture'].includes(String(e.attributes.device_class ?? '')) && e.state === 'on') return 'danger';
  return undefined;
}

/** The command that switches an entity on or off. */
export function toggleCommand(e: EntityItem, on: boolean): { action: string; params?: Record<string, unknown> } {
  if (e.domain === 'lock') return { action: on ? 'lock' : 'unlock' };
  if (e.domain === 'cover') return { action: on ? 'open' : 'close' };
  return { action: on ? 'turn_on' : 'turn_off' };
}

const POWER_UNITS = new Set(['W', 'kW', 'Wh', 'kWh']);

/** True when something in the home measures power (a meter, a plug, an inverter). */
export function hasPowerMeter(entities: { unit?: string | null }[]): boolean {
  return entities.some((e) => POWER_UNITS.has(e.unit ?? ''));
}

/** Readings about the device itself: signal, battery, supply voltage. */
export function isDiagnostic(e: EntityItem): boolean {
  return e.attributes.entity_category === 'diagnostic' || /_(linkquality|battery|voltage)$/.test(e.id);
}

/** What a reading is called next to its device: "Temperature", not "Bathroom Temperature". */
export function readingLabel(e: EntityItem, deviceName: string): string {
  const rest = e.name.startsWith(deviceName) ? e.name.slice(deviceName.length).trim() : e.name;
  if (rest) return rest;
  return { light: 'Light', switch: 'Switch', climate: 'Thermostat', cover: 'Blind', lock: 'Lock', fan: 'Fan' }[e.domain as string] ?? 'State';
}

const RANK = ['climate', 'lock', 'cover', 'light', 'fan', 'switch', 'binary_sensor', 'sensor', 'power'];
/** The entity a device is about. */
export function mainEntity(list: EntityItem[]): EntityItem | null {
  const rank = (e: EntityItem) => RANK.indexOf(e.domain) + (isDiagnostic(e) ? 100 : 0);
  return [...list].sort((a, b) => rank(a) - rank(b))[0] ?? null;
}

export function deviceIcon(list: EntityItem[]): IconName | RailIconName {
  const main = mainEntity(list);
  return main ? entityIcon(main) : 'broadcast';
}

/** The state of a device in a few words: "On, 45 W" or "21.5 °C, 48 %". */
export function deviceSummary(list: EntityItem[]): string {
  const main = mainEntity(list);
  if (!main || isDiagnostic(main)) return '';
  const readings = list.filter((e) => e !== main && ['sensor', 'power'].includes(e.domain) && !isDiagnostic(e) && e.numericValue != null && !(main.domain === 'climate' && e.unit === '°C'));
  // What people ask for first: warmth before humidity, watts before the meter.
  const units = ['°C', '%', 'W', 'kW', 'ppm', 'lx'];
  const order = (e: EntityItem) => (units.indexOf(e.unit ?? '') + units.length + 1) % (units.length + 1);
  const all = main.domain === 'sensor' || main.domain === 'power' ? [main, ...readings].sort((a, b) => order(a) - order(b)) : [main, ...readings.sort((a, b) => order(a) - order(b))];
  return all.slice(0, 3).map(stateText).filter((s) => s && s !== 'No reading yet').join(', ');
}

/** "ground" is what the files say, "Ground floor" what people read. */
const FLOORS: Record<string, string> = { ground: 'Ground floor', upper: 'Upper floor', basement: 'Basement', attic: 'Attic', outside: 'Outside' };
export const FLOOR_OPTIONS = Object.entries(FLOORS).map(([value, label]) => ({ value, label }));
export const floorName = (f: string): string => FLOORS[f.toLowerCase()] ?? f;
