import type { BridgeConfigItem, BridgeItem } from '$lib/types/homemanager.js';

export interface EspNode {
  id: string;
  name: string;
  host: string;
  port: string;
  password: string;
  area_id: string;
}

const port = (v: string, fallback: number) => Math.max(1, Math.min(65535, Number(v) || fallback));
export const slug = (s: string): string => s.trim().toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_|_$/g, '');

/** The settings of one connection as form fields, and back into what the server stores. */
export class ConnectionForm {
  id = $state('');
  enabled = $state(false);
  url = $state('');
  host = $state('');
  port = $state('');
  topic = $state('zigbee2mqtt');
  prefix = $state('homeassistant');
  username = $state('');
  password = $state('');
  nodes = $state<EspNode[]>([]);

  load(bridge: BridgeItem, rec: BridgeConfigItem | undefined): void {
    const c = rec?.config ?? {};
    const text = (v: unknown, fallback = '') => (typeof v === 'string' || typeof v === 'number' ? String(v) : fallback);
    this.id = bridge.id;
    this.enabled = rec?.enabled ?? bridge.enabled;
    this.url = rec?.endpoint ?? bridge.endpoint;
    this.host = text(bridge.id === 'zigbee_mqtt' ? c.broker_host : c.host);
    this.port = text(bridge.id === 'zigbee_mqtt' ? c.broker_port : c.port, bridge.id === 'nut' ? '3493' : '1883');
    this.topic = text(c.base_topic, 'zigbee2mqtt');
    this.prefix = text(c.ha_discovery_prefix, 'homeassistant');
    this.username = text(c.username);
    this.password = '';
    this.nodes = (Array.isArray(c.nodes) ? (c.nodes as Record<string, unknown>[]) : []).map((n) => ({
      id: text(n.id),
      name: text(n.name),
      host: text(n.host),
      port: text(n.port, '6053'),
      password: text(n.password),
      area_id: text(n.area_id)
    }));
  }

  get complete(): boolean {
    if (this.id === 'matter' || this.id === 'zwave') return /^wss?:\/\/.+/.test(this.url.trim());
    if (this.id === 'esphome') return this.nodes.every((n) => n.name.trim() && n.host.trim());
    return Boolean(this.host.trim());
  }

  body(): { enabled: boolean; endpoint: string; config: Record<string, unknown> } {
    const enabled = this.enabled;
    const host = this.host.trim();
    if (this.id === 'zigbee_mqtt') {
      const p = port(this.port, 1883);
      return {
        enabled,
        endpoint: `mqtt://${host}:${p}`,
        config: {
          enabled,
          broker_host: host,
          broker_port: p,
          base_topic: this.topic.trim() || 'zigbee2mqtt',
          ha_discovery_prefix: this.prefix.trim() || 'homeassistant',
          username: this.username.trim() || null,
          password: this.password || null
        }
      };
    }
    if (this.id === 'nut') {
      const p = port(this.port, 3493);
      return { enabled, endpoint: `${host}:${p}`, config: { enabled, host, port: p } };
    }
    if (this.id === 'esphome') {
      const nodes = this.nodes.map((n) => ({
        id: n.id.trim() || slug(n.name),
        name: n.name.trim(),
        area_id: n.area_id || null,
        host: n.host.trim(),
        port: port(n.port, 6053),
        password: n.password
      }));
      return { enabled, endpoint: `${nodes.length} node(s)`, config: { enabled, nodes } };
    }
    const url = this.url.trim();
    return { enabled, endpoint: url, config: { enabled, ws_url: url } };
  }
}

/** What went wrong with a connection, in words a person can act on. */
export function connectionProblem(b: BridgeItem): string {
  const d = b.detail;
  const where = b.endpoint.replace(/^\w+:\/\//, '');
  if (/lookup|not known|resolve|dns/i.test(d)) return `The network knows no device called “${where.replace(/[:/].*$/, '')}”. Check the name or use the IP address.`;
  if (/refused/i.test(d)) return `The device answers, but nothing runs on ${where}. Check the port and that the service is started.`;
  if (/unreachable|no route/i.test(d)) return `There is no way to ${where}. Is it in another network or blocked by the firewall?`;
  if (/time.?out|elapsed/i.test(d)) return `${where} does not answer. Is it switched on and in the same network?`;
  if (/auth|credential|password|login/i.test(d)) return `${where} refuses the user name or password.`;
  return d || `No connection to ${where}.`;
}
