import { relativeTime } from '@aelytud/kronos-ui';
import type { BridgeConfigItem, BridgeItem } from '$lib/types/homemanager.js';

export interface EspNode {
  id: string;
  name: string;
  host: string;
  port: string;
  password: string;
  encryption_key: string;
  /** A secret is stored; the server never sends it. */
  has_secret?: boolean;
  area_id: string;
}

const LOOPBACK = /127\.0\.0\.1|localhost|\[::1\]/;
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
  /** A password is stored; leaving the field empty keeps it. */
  hasPassword = $state(false);
  nodes = $state<EspNode[]>([]);

  load(bridge: BridgeItem, rec: BridgeConfigItem | undefined, asStored = false): void {
    const c = rec?.config ?? {};
    const text = (v: unknown, fallback = '') => (typeof v === 'string' || typeof v === 'number' ? String(v) : fallback);
    this.id = bridge.id;
    this.enabled = rec?.enabled ?? bridge.enabled;
    // The built-in address is the server itself, where nothing of this runs: ask instead.
    const own = (v: string): string => (!asStored && LOOPBACK.test(v) ? '' : v);
    this.url = own(rec?.endpoint ?? bridge.endpoint);
    this.host = own(text(bridge.id === 'zigbee_mqtt' ? c.broker_host : c.host));
    this.port = text(bridge.id === 'zigbee_mqtt' ? c.broker_port : c.port, bridge.id === 'nut' ? '3493' : '1883');
    this.topic = text(c.base_topic, 'zigbee2mqtt');
    this.prefix = text(c.ha_discovery_prefix, 'homeassistant');
    this.username = text(c.username);
    this.password = '';
    this.hasPassword = c.has_password === true;
    this.nodes = (Array.isArray(c.nodes) ? (c.nodes as Record<string, unknown>[]) : []).map((n) => ({
      id: text(n.id),
      name: text(n.name),
      host: text(n.host),
      port: text(n.port, '6053'),
      password: '',
      encryption_key: '',
      has_secret: n.has_password === true || n.has_encryption_key === true,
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
        password: n.password,
        encryption_key: n.encryption_key.trim()
      }));
      return { enabled, endpoint: `${nodes.length} node(s)`, config: { enabled, nodes } };
    }
    const url = this.url.trim();
    return { enabled, endpoint: url, config: { enabled, ws_url: url } };
  }
}

/** What can be integrated, in the order people have it. */
export const INTEGRATIONS = [
  { id: 'zigbee_mqtt', name: 'Zigbee', what: 'Bulbs, plugs, buttons and sensors from IKEA, Hue, Aqara and others', via: 'The Zigbee antenna is run by Zigbee2MQTT. Homemanager reads it through its MQTT broker.' },
  { id: 'nut', name: 'UPS or rack battery', what: 'A UPS or NAS that shares its state over NUT', via: 'Only the address is needed; the UPS shows up by itself.' },
  { id: 'esphome', name: 'ESPHome board', what: 'ESP32 and ESP8266 boards in the Wi-Fi', via: 'The board must already run ESPHome and be in the network. Its name in ESPHome is also its address.' },
  { id: 'matter', name: 'Matter or Thread', what: 'Devices with a Matter logo and an 11-digit code', via: 'Matter devices are reached through a Matter server (python-matter-server).' },
  { id: 'zwave', name: 'Z-Wave', what: 'Mostly locks, blinds and wall switches', via: 'The Z-Wave antenna is run by Z-Wave JS UI. Its WebSocket server must be switched on.' }
] as const;
export type IntegrationId = (typeof INTEGRATIONS)[number]['id'];

export const integrationName = (id: string): string => INTEGRATIONS.find((i) => i.id === id)?.name ?? id;

/** State of an integration in one word or two. */
export function connectionState(b: BridgeItem): { word: string; tone?: 'success' | 'danger' | 'info' } {
  if (b.id === 'esphome' && b.deviceCount === 0 && b.status !== 'offline') return { word: 'No boards yet' };
  if (b.status === 'online') return { word: 'Connected', tone: 'success' };
  if (b.status === 'pairing') return { word: 'Connecting', tone: 'info' };
  return { word: 'Not connected', tone: 'danger' };
}

const SERVER: Record<string, string> = { matter: 'Matter server', zwave: 'Z-Wave JS server', zigbee_mqtt: 'MQTT broker', nut: 'UPS or NAS' };

/** "Since 14:03, next try in 40 seconds" for a connection that does not stand. */
export function connectionSince(b: BridgeItem): string {
  if (!b.failingSince) return '';
  const at = new Date(b.failingSince);
  const today = at.toDateString() === new Date().toDateString();
  const since = today ? at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) : at.toLocaleDateString([], { day: 'numeric', month: 'long' });
  const left = b.nextTry ? Date.parse(b.nextTry) - Date.now() : 0;
  return `Since ${since}${left > 1000 ? `, next try ${relativeTime(b.nextTry!)}` : ''}`;
}

/** What went wrong with a connection, in words a person can act on. */
export function connectionProblem(b: BridgeItem): string {
  const d = b.detail;
  const where = b.endpoint.replace(/^\w+:\/\//, '').replace(/\/.*$/, '');
  if (/lookup|not known|resolve|dns/i.test(d)) return `The network knows no device called “${where.replace(/[:/].*$/, '')}”. Check the name or use the IP address.`;
  if (/encryption key/i.test(d)) return 'The board encrypts its connection. Enter its encryption key, in its YAML under api, encryption, key.';
  // A broker says "Connection refused, NotAuthorized", so this comes before the closed port.
  if (/not ?auth|authenti|bad ?user|credential|password|login/i.test(d)) return `${where} refuses the user name or password.`;
  if (/refused/i.test(d) && LOOPBACK.test(where))
    return `Nothing runs at ${where}, which is this server itself. Enter the address of your ${SERVER[b.id] ?? 'server'}, or turn this off if you have none.`;
  if (/refused/i.test(d)) return `The device answers, but nothing runs on ${where}. Check the port and that the service is started.`;
  if (/unreachable|no route/i.test(d)) return `There is no way to ${where}. Is it in another network or blocked by the firewall?`;
  if (/time.?out|elapsed/i.test(d)) return `${where} does not answer. Is it switched on and in the same network?`;
  return d || `No connection to ${where}.`;
}
