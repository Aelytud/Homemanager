// What needs somebody: one list for the card, the line on Home and the notifications.
import type { IconName, RailIconName } from '@aelytud/kronos-ui';
import { entityIcon, isOpening, baseName } from './entity.js';
import type { EntityItem } from './types/homemanager.js';

export interface Alert {
  entity: EntityItem;
  text: string;
  /** Short form for lines that say many things at once. */
  detail?: string;
  icon: IconName | RailIconName;
  /** Smoke, gas and water cannot wait. */
  urgent: boolean;
}

const DANGER: Record<string, string> = { smoke: 'Smoke', gas: 'Gas', carbon_monoxide: 'Carbon monoxide', moisture: 'Water' };

export function alertOf(e: EntityItem): Alert | null {
  const cls = String(e.attributes.device_class ?? '');
  const name = baseName(e);
  if (e.domain === 'binary_sensor' && e.state === 'on' && DANGER[cls]) return { entity: e, text: `${DANGER[cls]}: ${name}`, icon: 'alert-triangle', urgent: true };
  if (e.domain === 'lock' && e.state === 'unlocked') return { entity: e, text: `${name} is unlocked`, icon: 'unlock', urgent: false };
  if (isOpening(e) && e.state === 'on') return { entity: e, text: `${name} is open`, icon: entityIcon(e), urgent: false };
  if (e.unit === 'ppm' && (e.numericValue ?? 0) >= 1000) return { entity: e, text: `${name}: open a window`, detail: `CO₂ ${Math.round(e.numericValue ?? 0)} ppm`, icon: entityIcon(e), urgent: false };
  if (e.unit === '%' && (cls === 'battery' || /_battery$/.test(e.id)) && (e.numericValue ?? 100) < 15) return { entity: e, text: `${name}: battery low`, detail: `${Math.round(e.numericValue ?? 0)} %`, icon: 'battery', urgent: false };
  return null;
}

export function alertsOf(entities: EntityItem[]): Alert[] {
  const rank = (a: Alert) => (a.urgent ? 0 : a.entity.domain === 'lock' ? 1 : a.entity.domain === 'binary_sensor' ? 2 : a.entity.unit === 'ppm' ? 3 : 4);
  return entities.flatMap((e) => alertOf(e) ?? []).sort((a, b) => rank(a) - rank(b));
}
