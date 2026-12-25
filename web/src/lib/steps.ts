// What automations and scenes can do with a device and react to, in plain words.
import type { ComboOption } from '@aelytud/kronos-ui';
import { isControllable, isDiagnostic, isOpening, plainName } from './entity.js';
import type { AreaItem, EntityItem } from './types/homemanager.js';

export interface Param {
  key: string;
  label: string;
  unit: string;
  min: number;
  max: number;
  step: number;
  start: number;
}
export interface Command {
  value: string;
  label: string;
  param?: Param;
}

const BRIGHTNESS: Param = { key: 'brightness', label: 'Brightness', unit: '%', min: 1, max: 100, step: 1, start: 60 };
const POSITION: Param = { key: 'position', label: 'Open', unit: '%', min: 0, max: 100, step: 5, start: 50 };
const TEMPERATURE: Param = { key: 'temperature', label: 'Temperature', unit: '°C', min: 5, max: 30, step: 0.5, start: 20 };

/** The commands a device understands. */
export function commandsFor(e: EntityItem | undefined): Command[] {
  switch (e?.domain) {
    case 'climate':
      return [{ value: 'set_temperature', label: 'Set to', param: TEMPERATURE }];
    case 'lock':
      return [{ value: 'lock', label: 'Lock' }, { value: 'unlock', label: 'Unlock' }];
    case 'cover':
      return [{ value: 'open', label: 'Open' }, { value: 'close', label: 'Close' }, { value: 'set_position', label: 'Move to', param: POSITION }];
    case 'light':
      if (e.capabilities.includes('brightness')) {
        return [{ value: 'turn_on', label: 'Turn on' }, { value: 'set_brightness', label: 'Dim to', param: BRIGHTNESS }, { value: 'turn_off', label: 'Turn off' }, { value: 'toggle', label: 'Switch over' }];
      }
  }
  return [{ value: 'turn_on', label: 'Turn on' }, { value: 'turn_off', label: 'Turn off' }, { value: 'toggle', label: 'Switch over' }];
}

/** The states a device can change to: what is stored and what people say. */
export function statesOf(e: EntityItem | undefined): { value: string; becomes: string; is: string }[] {
  const cls = String(e?.attributes.device_class ?? '');
  if (e && isOpening(e)) return [{ value: 'on', becomes: 'opens', is: 'is open' }, { value: 'off', becomes: 'closes', is: 'is closed' }];
  if (cls === 'motion' || cls === 'occupancy') return [{ value: 'on', becomes: 'sees movement', is: 'sees movement' }, { value: 'off', becomes: 'sees no movement', is: 'sees no movement' }];
  if (cls === 'smoke' || cls === 'gas') return [{ value: 'on', becomes: 'gives alarm', is: 'gives alarm' }, { value: 'off', becomes: 'is clear again', is: 'is clear' }];
  if (cls === 'moisture') return [{ value: 'on', becomes: 'gets wet', is: 'is wet' }, { value: 'off', becomes: 'is dry again', is: 'is dry' }];
  if (e?.domain === 'lock') return [{ value: 'locked', becomes: 'is locked', is: 'is locked' }, { value: 'unlocked', becomes: 'is unlocked', is: 'is unlocked' }];
  if (e?.domain === 'cover') return [{ value: 'open', becomes: 'opens', is: 'is open' }, { value: 'closed', becomes: 'closes', is: 'is closed' }];
  return [{ value: 'on', becomes: 'turns on', is: 'is on' }, { value: 'off', becomes: 'turns off', is: 'is off' }];
}

export const measures = (e: EntityItem): boolean => (e.domain === 'sensor' || e.domain === 'power') && e.unit != null && !isDiagnostic(e);
export const hasStates = (e: EntityItem): boolean => (isControllable(e) || e.domain === 'binary_sensor') && e.domain !== 'climate' && !isDiagnostic(e);
export const obeys = (e: EntityItem): boolean => (isControllable(e) || e.domain === 'climate') && !isDiagnostic(e);

/** Devices by room for a search field. An id that is gone stays visible instead of vanishing. */
export function deviceChoices(entities: EntityItem[], areas: AreaItem[], fits: (e: EntityItem) => boolean, chosen?: string): ComboOption[] {
  const room = (e: EntityItem) => areas.find((a) => a.id === e.areaId)?.name ?? 'No room';
  const list: ComboOption[] = entities
    .filter((e) => fits(e) || e.id === chosen)
    .map((e) => ({ value: e.id, label: plainName(e), group: room(e) }))
    .sort((a, b) => a.group.localeCompare(b.group) || a.label.localeCompare(b.label));
  if (chosen && !entities.some((e) => e.id === chosen)) list.unshift({ value: chosen, label: `Gone: ${chosen}` });
  return list;
}
