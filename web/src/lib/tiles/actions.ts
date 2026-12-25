// What a tap on a tile does. One place for commands and their error toasts, so every tile
// behaves the same in the app and on the display.
import { errorMessage, pushToast } from '@aelytud/kronos-ui';
import { isOn, toggleCommand } from '$lib/entity.js';
import { getEntities, sendCommand } from '$lib/state/home.svelte.js';
import { session } from '$lib/state/session.svelte.js';
import type { EntityItem } from '$lib/types/homemanager.js';

export function canControl(): boolean {
  return session.can('devices.control');
}

export async function run(e: EntityItem, action: string, params: Record<string, unknown> = {}): Promise<void> {
  if (!canControl()) {
    pushToast({ title: 'You may look but not switch', description: 'Ask an admin for control rights.', tone: 'info' });
    return;
  }
  try {
    await sendCommand(e.id, action, params);
  } catch (err) {
    pushToast({ title: `Could not change ${e.name}`, description: errorMessage(err), tone: 'danger' });
  }
}

export function flip(e: EntityItem): void {
  const c = toggleCommand(e, !isOn(e));
  void run(e, c.action, c.params);
}

/** Turns every light of a room off when any is on, otherwise all of them on. */
export function flipRoomLights(areaId: string): void {
  const lights = getEntities().filter((e) => e.areaId === areaId && e.domain === 'light');
  const lit = lights.filter(isOn);
  (lit.length ? lit : lights).forEach(flip);
}

export function roomFacts(areaId: string): { temp: EntityItem | null; humidity: EntityItem | null; lights: EntityItem[]; lit: EntityItem[]; switches: EntityItem[] } {
  const inRoom = getEntities().filter((e) => e.areaId === areaId);
  const lights = inRoom.filter((e) => e.domain === 'light');
  const heaters = new Set(inRoom.filter((e) => e.domain === 'climate').map((e) => e.deviceId));
  return {
    // The sensor of the room, not the target or the one at the radiator.
    temp:
      inRoom
        .filter((e) => e.domain === 'sensor' && e.unit === '°C' && e.numericValue != null && !/target|setpoint/i.test(`${e.id} ${e.name}`))
        .sort((a, b) => Number(heaters.has(a.deviceId)) - Number(heaters.has(b.deviceId)))[0] ?? null,
    humidity: inRoom.find((e) => e.domain === 'sensor' && e.unit === '%' && e.numericValue != null && (e.attributes.device_class === 'humidity' || /humid/i.test(e.name))) ?? null,
    lights,
    lit: lights.filter(isOn),
    switches: inRoom.filter((e) => e.domain === 'switch' && e.attributes.entity_category === undefined)
  };
}
