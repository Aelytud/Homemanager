import { api } from './api/client.js';

export interface History {
  /** Local time of each value, "14:30". */
  labels: string[];
  values: number[];
}
interface Point {
  recordedAt: string;
  numericValue?: number | null;
}

const FRESH = 60_000;
const cache = new Map<string, { at: number; points: Promise<{ at: number; value: number }[]> }>();

/** The last 24 hours of a reading. Several cards with the same one ask the server only once. */
function load(id: string): Promise<{ at: number; value: number }[]> {
  const known = cache.get(id);
  if (known && Date.now() - known.at < FRESH) return known.points;
  const points = api
    .get<{ points: Point[] }>(`/api/v1/entities/${encodeURIComponent(id)}/history?range=24h`)
    .then((r) => r.points.flatMap((p) => (typeof p.numericValue === 'number' ? [{ at: Date.parse(p.recordedAt), value: p.numericValue }] : [])));
  cache.set(id, { at: Date.now(), points });
  points.catch(() => cache.delete(id));
  return points;
}

export const clock = (at: number): string => new Date(at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });

export async function history(id: string): Promise<History> {
  const p = await load(id);
  return { labels: p.map((x) => clock(x.at)), values: p.map((x) => x.value) };
}

/** Several readings on one time line: each step holds the last value that was reported. */
export async function histories(ids: string[], steps = 96): Promise<{ labels: string[]; lines: Map<string, number[]> }> {
  const all = await Promise.all(ids.map(load));
  const starts = all.flatMap((p) => (p.length ? [p[0]!.at] : []));
  const lines = new Map<string, number[]>();
  if (!starts.length) return { labels: [], lines };
  const from = Math.max(Math.min(...starts), Date.now() - 24 * 3_600_000);
  const width = Math.max(1, (Date.now() - from) / (steps - 1));
  const times = Array.from({ length: steps }, (_, i) => from + i * width);
  ids.forEach((id, n) => {
    const p = all[n]!;
    if (!p.length) return;
    let i = 0;
    lines.set(id, times.map((t) => {
      while (i + 1 < p.length && p[i + 1]!.at <= t) i += 1;
      return p[i]!.value;
    }));
  });
  return { labels: times.map(clock), lines };
}
