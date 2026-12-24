import { api } from '../api/client.js';
import { session } from './session.svelte.js';
import type { BridgeItem } from '../types/homemanager.js';

/** Boards and services in the network that are not connected yet. */
export interface FoundItem {
  id: string;
  /** The integration that takes it. */
  bridge: string;
  name: string;
  detail: string;
  host: string;
  port: number;
  needs: 'nothing' | 'login' | 'key' | 'code';
  seenAt: string;
}
interface DiscoveryResponse {
  items: FoundItem[];
  scanning: boolean;
  lastScan: string | null;
  networks: string[];
}

const HIDDEN_KEY = 'homemanager:discovery:hidden';
function readHidden(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(HIDDEN_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((x) => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

class Discovery {
  items = $state<FoundItem[]>([]);
  scanning = $state(false);
  lastScan = $state<string | null>(null);
  networks = $state<string[]>([]);
  hidden = $state<string[]>(readHidden());
  visible = $derived(this.items.filter((i) => !this.hidden.includes(i.id)));

  async refresh(): Promise<void> {
    if (!session.can('bridges.read')) return;
    const r = await api.get<DiscoveryResponse>('/api/v1/discovery');
    this.items = r.items;
    this.scanning = r.scanning;
    this.lastScan = r.lastScan;
    this.networks = r.networks;
  }

  async scan(networks: string[]): Promise<void> {
    await api.post('/api/v1/discovery/scan', { networks });
    this.scanning = true;
    // The search runs on the server; it takes a few seconds per network.
    const started = Date.now();
    do {
      await new Promise((r) => setTimeout(r, 1200));
      await this.refresh();
    } while (this.scanning && Date.now() - started < 90_000);
  }

  async add(id: string, body: { name?: string; areaId?: string; username?: string; password?: string; key?: string }): Promise<BridgeItem> {
    return (await api.post<{ bridge: BridgeItem }>(`/api/v1/discovery/${encodeURIComponent(id)}/add`, body)).bridge;
  }

  hide(id: string): void {
    this.hidden = [...this.hidden, id];
    this.#store();
  }
  showAll(): void {
    this.hidden = [];
    this.#store();
  }
  #store(): void {
    try {
      localStorage.setItem(HIDDEN_KEY, JSON.stringify(this.hidden));
    } catch {
      // Private mode: hidden until the page is closed.
    }
  }
}
export const discovery = new Discovery();
