// Turning saved dashboard widgets into grid cards and back; shared by Home and the display.
import { KIND_ALIASES, type HomeCardItem } from '$lib/components/HomeCard.svelte';
import type { DashboardWidgetDto } from '$lib/types/homemanager.js';

const DEFAULT_H: Record<string, number> = { rooms: 5, clock: 3, alerts: 3, area: 4, entity: 2, climate: 5, sensor_graph: 3, energy_flow: 5, scenes: 2, automations: 4, activity: 4, controls: 5, sensors: 4, summary: 2 };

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
    minW: kind === 'entity' ? 2 : 3,
    minH: kind === 'entity' || kind === 'scenes' ? 2 : 3
  };
}

export function toDto(c: HomeCardItem): DashboardWidgetDto {
  return { id: c.id, kind: c.kind, title: c.title, span: c.w ?? 4, config: { ...c.config, w: c.w, h: c.h } };
}

/** What the display shows for a tab that has no cards yet. */
export const PANEL_FALLBACK: DashboardWidgetDto[] = [
  { id: 'fb-clock', kind: 'clock', title: 'Clock', span: 5, config: { w: 5, h: 3 } },
  { id: 'fb-alerts', kind: 'alerts', title: 'Needs attention', span: 7, config: { w: 7, h: 3 } },
  { id: 'fb-scenes', kind: 'scenes', title: 'Scenes', span: 12, config: { w: 12, h: 2 } },
  { id: 'fb-rooms', kind: 'rooms', title: 'Rooms', span: 12, config: { w: 12, h: 5 } }
];
