import { api } from '../api/client.js';
import { session } from './session.svelte.js';
import type { BridgeItem } from '../types/homemanager.js';

/** A room by its name; without an id it does not exist yet. */
export interface RoomGuess {
  id: string | null;
  name: string;
}

/** Something in the network that is not connected yet. */
export interface FoundItem {
  id: string;
  kind: string;
  /** The integration that takes it; empty when there is none for it. */
  bridge: string;
  name: string;
  detail: string;
  /** What to do about it, or why it cannot be added. */
  hint: string;
  host: string;
  port: number;
  needs: 'nothing' | 'login' | 'key' | 'code';
  room: RoomGuess | null;
  firstSeen: string;
}

type Why = 'configured' | 'added' | 'own' | 'node' | 'router' | 'browser' | 'connected' | 'neighbour' | 'usual';
export interface SearchedNetwork {
  network: string;
  reasons: { why: Why; of?: string }[];
  found: number;
}

interface DiscoveryResponse {
  items: FoundItem[];
  ignored: FoundItem[];
  rooms: Record<string, RoomGuess>;
  enabled: boolean;
  scanning: boolean;
  progress: { done: number; total: number };
  lastScan: string | null;
  nextScan: string | null;
  searched: SearchedNetwork[];
  settings: { networks: string[]; exclude: string[] };
  fixed: { off: boolean; automatic: boolean; networks: string[]; exclude: string[] };
}

const EMPTY: DiscoveryResponse = {
  items: [],
  ignored: [],
  rooms: {},
  enabled: true,
  scanning: false,
  progress: { done: 0, total: 0 },
  lastScan: null,
  nextScan: null,
  searched: [],
  settings: { networks: [], exclude: [] },
  fixed: { off: false, automatic: true, networks: [], exclude: [] }
};

/** What the server found by itself. It searches in the background; this only shows the result. */
class Discovery {
  #r = $state.raw<DiscoveryResponse>(EMPTY);
  loaded = $state(false);
  #poll: ReturnType<typeof setTimeout> | null = null;

  /** What can be connected here. */
  items = $derived(this.#r.items.filter((i) => i.bridge));
  /** Recognised, but there is no integration for it. */
  unsupported = $derived(this.#r.items.filter((i) => !i.bridge));
  get ignored() { return this.#r.ignored; }
  get rooms() { return this.#r.rooms; }
  get enabled() { return this.#r.enabled; }
  get scanning() { return this.#r.scanning; }
  get progress() { return this.#r.progress; }
  get lastScan() { return this.#r.lastScan; }
  get nextScan() { return this.#r.nextScan; }
  get searched() { return this.#r.searched; }
  get settings() { return this.#r.settings; }
  get fixed() { return this.#r.fixed; }

  #set(r: DiscoveryResponse): void {
    this.#r = r;
    this.loaded = true;
    // Results arrive while the search runs, so look again until it is done.
    if (r.scanning && !this.#poll) {
      this.#poll = setTimeout(() => {
        this.#poll = null;
        void this.refresh().catch(() => null);
      }, 1500);
    }
  }

  async refresh(): Promise<void> {
    if (!session.can('bridges.read')) return;
    this.#set(await api.get<DiscoveryResponse>('/api/v1/discovery'));
  }

  async search(): Promise<void> {
    await api.post('/api/v1/discovery/scan', { networks: [] });
    this.#set({ ...this.#r, scanning: true, progress: { done: 0, total: 0 } });
  }

  async configure(body: { enabled: boolean; networks: string[]; exclude: string[] }): Promise<void> {
    this.#set(await api.put<DiscoveryResponse>('/api/v1/discovery/settings', body));
  }

  /** Ignored things stay ignored, for everyone and after a restart, until they are shown again. */
  async ignore(id: string, on: boolean): Promise<void> {
    const path = `/api/v1/discovery/${encodeURIComponent(id)}/ignore`;
    this.#set(on ? await api.put<DiscoveryResponse>(path, {}) : await api.delete<DiscoveryResponse>(path));
  }

  async add(id: string, body: { name?: string; areaId?: string; username?: string; password?: string; key?: string }): Promise<BridgeItem> {
    return (await api.post<{ bridge: BridgeItem }>(`/api/v1/discovery/${encodeURIComponent(id)}/add`, body)).bridge;
  }
}
export const discovery = new Discovery();

/** Why a network is searched, for the list under "Advanced". */
export function whyText(r: { why: Why; of?: string }): string {
  switch (r.why) {
    case 'configured':
      return 'Set in the configuration file';
    case 'added':
      return 'Added by you';
    case 'own':
      return 'Homemanager is in it';
    case 'node':
      return 'The machine Homemanager runs on is in it';
    case 'router':
      return r.of ? `The router ${r.of} is in it` : 'The router is in it';
    case 'browser':
      return 'A phone or computer with this page open is in it';
    case 'connected':
      return r.of ? `${r.of} is in it` : 'A connected device is in it';
    case 'neighbour':
      return r.of ? `Next to ${r.of}, and its router answers` : 'Its router answers';
    case 'usual':
      return 'Common home network, and its router answers';
  }
}
