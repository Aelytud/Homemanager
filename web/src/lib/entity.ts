import type { IconName, RailIconName, Tone } from '@aelytud/kronos-ui';
import type { EntityItem } from './types/homemanager.js';

/** Presentation helpers for entities: icon, on/off and the state as people read it. */

export function entityIcon(e: EntityItem): IconName | RailIconName {
  const cls = String(e.attributes.device_class ?? '');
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
      return cls.includes('door') ? 'door' : cls === 'motion' ? 'activity' : 'broadcast';
    default:
      if (e.unit === '°C') return 'thermometer';
      if (e.unit === '%' && e.name.toLowerCase().includes('humid')) return 'droplet';
      if (e.id.includes('battery')) return 'battery';
      return 'gauge';
  }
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
  if (e.domain === 'binary_sensor') {
    if (cls.includes('door')) return e.state === 'on' ? 'Open' : 'Closed';
    if (cls === 'motion') return e.state === 'on' ? 'Motion' : 'Clear';
    return e.state === 'on' ? 'Detected' : 'Clear';
  }
  if (e.domain === 'lock') return e.state === 'locked' ? 'Locked' : 'Unlocked';
  if (e.domain === 'cover') return e.state === 'open' ? `Open ${entityPosition(e)} %` : 'Closed';
  if (e.domain === 'light') return e.state === 'on' ? `On · ${entityBrightness(e)} %` : 'Off';
  if (e.domain === 'climate') {
    const cur = entityCurrentTemp(e);
    const tgt = entityTargetTemp(e);
    return `${cur ?? '?'} °C → ${tgt ?? '?'} °C`;
  }
  if (e.numericValue != null) {
    if (e.unit === 'W' && Math.abs(e.numericValue) >= 1000) return `${(e.numericValue / 1000).toFixed(2)} kW`;
    return `${e.numericValue}${e.unit ? (e.unit === '%' ? ' %' : ` ${e.unit}`) : ''}`;
  }
  return e.state === 'on' ? 'On' : e.state === 'off' ? 'Off' : e.state;
}

export function stateTone(e: EntityItem): Tone | undefined {
  if (e.id.includes('co2') && (e.numericValue ?? 0) > 1000) return 'warning';
  if (e.unit === '%' && e.name.toLowerCase().includes('humid') && (e.numericValue ?? 0) > 60) return 'warning';
  if (e.domain === 'lock' && e.state !== 'locked') return 'warning';
  if (e.domain === 'binary_sensor' && String(e.attributes.device_class ?? '').includes('door') && e.state === 'on') return 'warning';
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
