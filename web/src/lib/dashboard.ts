// Turning saved dashboard widgets into grid cards and back; shared by Home and the display.
import { KIND_ALIASES, type HomeCardItem } from '$lib/components/HomeCard.svelte';
import type { DashboardWidgetDto } from '$lib/types/homemanager.js';

const DEFAULT_H: Record<string, number> = { rooms: 5, clock: 3, alerts: 3, area: 4, entity: 2, climate: 5, sensor_graph: 3, energy_flow: 5, scenes: 2, automations: 4, activity: 4, controls: 5, sensors: 4, summary: 2, heading: 1, devices: 4, readings: 4, climate_list: 5, battery: 3, consumers: 4, energy_history: 5 };

export function fromDto(w: DashboardWidgetDto): HomeCardItem {
  const kind = KIND_ALIASES[w.kind] ?? w.kind;
  const cfg = w.config ?? {};
  const width = typeof cfg.w === 'number' ? cfg.w : Math.max(2, Math.min(12, w.span || 4));
  return {
    id: w.id,
    kind,
    title: w.title,
    config: cfg,
    w: width,
    h: typeof cfg.h === 'number' ? cfg.h : (DEFAULT_H[kind] ?? 3),
    minW: kind === 'entity' || kind === 'area' ? 2 : 3,
    minH: kind === 'heading' || kind === 'scenes' ? 1 : ['entity', 'area', 'rooms', 'clock', 'alerts'].includes(kind) ? 2 : 3
  };
}

const count = (v: unknown, all: number): number => (Array.isArray(v) && v.length ? v.length : all);
const rows = (px: number): number => Math.ceil((px + 16) / 72);

/**
 * On a phone every card is as wide as the screen, so cards that show several things need other
 * heights than on the grid. Only for showing; what is saved stays as it was arranged.
 */
export function forPhone(cards: HomeCardItem[], home: { rooms: number; scenes: number }): HomeCardItem[] {
  return cards.map((c) => {
    let h = c.h;
    if (c.kind === 'rooms') h = rows(Math.ceil(count(c.config.areaIds, home.rooms) / 2) * 116);
    else if (c.kind === 'scenes') h = rows(Math.ceil(home.scenes / 2) * 64);
    else if (c.kind === 'area' || c.kind === 'entity') h = 2;
    else if (c.kind === 'clock') h = 2;
    else if (c.kind === 'alerts') h = 3;
    else if (c.kind === 'sensor_graph') h = Math.max(4, c.h ?? 4);
    else if (['devices', 'readings', 'climate_list'].includes(c.kind)) h = rows(76 + 40 * count(c.config.entityIds, 1));
    return { ...c, h };
  });
}

export function toDto(c: HomeCardItem): DashboardWidgetDto {
  return { id: c.id, kind: c.kind, title: c.title, span: c.w ?? 4, config: { ...c.config, w: c.w, h: c.h } };
}

const list = (v: unknown): string[] => (Array.isArray(v) ? (v as string[]) : typeof v === 'string' && v ? [v] : []);

/** The name the server gives a card, so that it can be left out of a proposal. */
export function cardKey(c: { kind: string; config: Record<string, unknown> }): string {
  if (c.kind === 'rooms') return c.kind;
  const { entityIds, entityId, areaId, deviceId } = c.config;
  const of = [entityIds, entityId, areaId, deviceId].map(list).find((x) => x.length) ?? [];
  return of.length ? `${c.kind}:${of.join(',')}` : c.kind;
}

let serial = 0;
/** An id no other card has; proposals number their cards from one. */
export const newId = (kind: string): string => `w-${kind}-${Date.now().toString(36)}${(serial++).toString(36)}`;

/**
 * Places n tiles in rows of `cols` so that the last row is full as well: its tiles are wider
 * instead of leaving a hole. Returns the number of grid columns and the span of tile `i`.
 */
export function fullRows(n: number, cols: number): { tracks: number; span: (i: number) => number } {
  const rest = n % cols;
  if (!rest || n < cols) return { tracks: n < cols ? Math.max(1, n) : cols, span: () => 1 };
  return { tracks: cols * rest, span: (i) => (i >= n - rest ? cols : rest) };
}
