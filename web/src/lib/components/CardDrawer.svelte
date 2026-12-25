<script lang="ts" module>
  import type { WidgetOption } from '@aelytud/kronos-ui';

  export interface CatalogEntry extends WidgetOption {
    /** Width on the page where the example is narrower. */
    wide?: number;
    needs?: 'area' | 'entity' | 'climate' | 'sensors' | 'switches' | 'readings' | 'climates' | 'rooms' | 'battery' | 'section';
  }

  export const CATALOG: CatalogEntry[] = [
    { kind: 'rooms', group: 'Rooms', label: 'Rooms', description: 'Every room as a tile, tap one to open it', w: 6, h: 4, wide: 12, needs: 'rooms' },
    { kind: 'area', group: 'Rooms', label: 'One room', description: 'Its lights on and off, tap to open it', w: 3, h: 2, needs: 'area' },
    { kind: 'heading', group: 'Rooms', label: 'Heading', description: 'Starts a section, for a room with its temperature', w: 4, h: 1, wide: 12, needs: 'section' },
    { kind: 'entity', group: 'Devices', label: 'Device', description: 'One light, switch, lock or sensor as a large tile', w: 3, h: 2, needs: 'entity' },
    { kind: 'devices', group: 'Devices', label: 'List of devices', description: 'Several lights, plugs or blinds, a line each', w: 4, h: 4, needs: 'switches' },
    { kind: 'readings', group: 'Devices', label: 'List of readings', description: 'Several sensors, a line each', w: 4, h: 4, needs: 'readings' },
    { kind: 'scenes', group: 'Devices', label: 'Scenes', description: 'One button per scene', w: 6, h: 1, wide: 12 },
    { kind: 'climate', group: 'Climate', label: 'Thermostat', description: 'One radiator with large buttons', w: 4, h: 3, needs: 'climate' },
    { kind: 'climate_list', group: 'Climate', label: 'All heating', description: 'Several thermostats in one card', w: 5, h: 5, needs: 'climates' },
    { kind: 'sensor_graph', group: 'Climate', label: 'History', description: 'The last 24 hours of a sensor, or of several rooms', w: 6, h: 4, needs: 'sensors' },
    { kind: 'energy_flow', group: 'Energy', label: 'Energy now', description: 'Where power comes from and where it goes', w: 6, h: 6 },
    { kind: 'energy_history', group: 'Energy', label: 'Energy today', description: 'Used, made and bought, hour by hour', w: 8, h: 5 },
    { kind: 'consumers', group: 'Energy', label: 'What uses power', description: 'The largest consumers right now', w: 4, h: 4 },
    { kind: 'battery', group: 'Energy', label: 'Battery or UPS', description: 'Charge, load and how long it lasts', w: 4, h: 3, needs: 'battery' },
    { kind: 'alerts', group: 'Information', label: 'Needs attention', description: 'Open doors, unlocked locks, smoke, water, bad air', w: 6, h: 3 },
    { kind: 'clock', group: 'Information', label: 'Clock', description: 'Time, date and the temperature outside', w: 4, h: 2 },
    { kind: 'automations', group: 'Information', label: 'Automations', description: 'Switch them on and off, run them now', w: 6, h: 4 },
    { kind: 'activity', group: 'Information', label: 'Recent activity', description: 'What the automations did last', w: 6, h: 4 },
    { kind: 'custom', group: 'Information', label: 'Custom code', description: 'Your own HTML, CSS and JavaScript', w: 4, h: 4 }
  ];
</script>

<script lang="ts">
  /** Adds a card to a dashboard or changes one that is there. */
  import { CodeEditor, Combobox, Input, MultiSelect, Select, WidgetPicker, reveal } from '@aelytud/kronos-ui';
  import { isControllable, plainName } from '$lib/entity.js';
  import { getAreas, getEnergy, getEntities } from '$lib/state/home.svelte.js';
  import type { EntityItem } from '$lib/types/homemanager.js';
  import { CUSTOM_TEMPLATE } from './CustomCard.svelte';
  import HomeCard, { type HomeCardItem } from './HomeCard.svelte';
  import { setContext } from 'svelte';
  setContext('hm-dashboard', undefined);

  interface Props {
    open: boolean;
    /** The card to change; without one a new card is added. */
    card: HomeCardItem | null;
    onsave: (card: { kind: string; title: string; config: Record<string, unknown>; w: number; h: number }) => void;
  }
  let { open = $bindable(), card, onsave }: Props = $props();

  let picked = $state<CatalogEntry | null>(null);
  let areaId = $state<string>('');
  let areaIds = $state<string[]>([]);
  let one = $state<string | null>(null);
  let many = $state<string[]>([]);
  let title = $state('');
  let code = $state(CUSTOM_TEMPLATE);

  const areas = $derived(getAreas());
  const entities = $derived(getEntities());
  const batteries = $derived(getEnergy()?.flow.batteries ?? []);
  const roomOf = (e: EntityItem) => areas.find((a) => a.id === e.areaId)?.name ?? '';
  const quiet = (e: EntityItem) => e.attributes.entity_category === 'diagnostic' || e.attributes.entity_category === 'config';

  function fits(e: EntityItem, needs: CatalogEntry['needs']): boolean {
    if (quiet(e)) return false;
    if (needs === 'climate' || needs === 'climates') return e.domain === 'climate';
    if (needs === 'sensors') return e.numericValue != null && e.domain !== 'climate';
    if (needs === 'switches') return isControllable(e);
    if (needs === 'readings') return !isControllable(e) && e.domain !== 'climate';
    return needs === 'entity';
  }
  const several = $derived(picked?.needs === 'sensors' || picked?.needs === 'switches' || picked?.needs === 'readings' || picked?.needs === 'climates');
  /** A chart has one scale, so the unit of the first choice decides about the others. */
  const unit = $derived(picked?.needs === 'sensors' && many.length ? entities.find((e) => e.id === many[0])?.unit : undefined);
  const choices = $derived(
    entities
      .filter((e) => fits(e, picked?.needs) && (unit === undefined || e.unit === unit || many.includes(e.id)))
      .map((e) => ({ value: e.id, label: plainName(e), hint: [roomOf(e), e.domain === 'sensor' ? String(e.attributes.label ?? '') : ''].filter(Boolean).join(', '), group: e.domain.replace('_', ' ') }))
      .sort((a, b) => a.group.localeCompare(b.group) || a.label.localeCompare(b.label))
  );

  /** Something real to look at before anything is chosen. */
  function sample(o: CatalogEntry): Record<string, unknown> {
    const of = entities.filter((e) => fits(e, o.needs));
    switch (o.needs) {
      case 'area': return { areaId: areas[0]?.id };
      case 'section': return { areaId: areas[0]?.id };
      case 'entity': return { entityId: (entities.find((e) => e.domain === 'light') ?? of[0])?.id };
      case 'climate': return { entityId: of[0]?.id };
      case 'battery': return { deviceId: batteries[0]?.deviceId };
      case 'sensors': {
        const best = of.filter((e) => e.unit === '°C' && !/target/i.test(e.id));
        return { entityIds: (best.length ? best : of).slice(0, best.length ? 3 : 1).map((e) => e.id) };
      }
      case 'readings': {
        const best = of.filter((e) => e.unit === '°C' && !/target/i.test(e.id));
        return { entityIds: (best.length > 1 ? best : of).slice(0, 5).map((e) => e.id) };
      }
      case 'switches': case 'climates': return { entityIds: of.slice(0, 5).map((e) => e.id) };
      default: return o.kind === 'custom' ? { code } : {};
    }
  }
  const nameFor = (o: CatalogEntry, config: Record<string, unknown>): string => {
    if (config.areaId) return areas.find((a) => a.id === config.areaId)?.name ?? o.label;
    if (config.entityId) {
      const e = entities.find((x) => x.id === config.entityId);
      return e ? plainName(e) : o.label;
    }
    if (config.deviceId) return batteries.find((b) => b.deviceId === config.deviceId)?.name ?? o.label;
    if (Array.isArray(config.entityIds) && config.entityIds.length === 1) return entities.find((x) => x.id === (config.entityIds as string[])[0])?.name ?? o.label;
    if (Array.isArray(config.entityIds) && config.entityIds.length) return listName(config.entityIds as string[]) ?? o.label;
    return o.label;
  };
  const KINDS: Record<string, string> = { light: 'Lights', switch: 'Plugs', cover: 'Blinds', lock: 'Locks', climate: 'Heating' };
  const UNITS: Record<string, string> = { '°C': 'Temperature', '%': 'Humidity', ppm: 'CO₂', W: 'Power' };
  /** "Lights" when all of them are lights, "Temperature" when all are measured in degrees. */
  function listName(ids: string[]): string | null {
    const of = ids.flatMap((id) => entities.find((e) => e.id === id) ?? []);
    const domains = new Set(of.map((e) => e.domain));
    if (domains.size !== 1) return null;
    if (KINDS[of[0]!.domain]) return KINDS[of[0]!.domain]!;
    const units = new Set(of.map((e) => (e.unit === '%' && e.attributes.device_class !== 'humidity' ? '' : (e.unit ?? ''))));
    return units.size === 1 ? (UNITS[of[0]!.unit ?? ''] ?? null) : null;
  }

  const config = $derived.by((): Record<string, unknown> => {
    switch (picked?.needs) {
      case 'area': return { areaId };
      case 'section': return areaId ? { areaId } : {};
      case 'rooms': return areaIds.length ? { areaIds } : {};
      case 'battery': return { deviceId: one };
      case 'entity': case 'climate': return { entityId: one };
      case undefined: return picked?.kind === 'custom' ? { code } : {};
      default: return { entityIds: many };
    }
  });
  const ready = $derived(picked?.needs === 'area' ? !!areaId : ['entity', 'climate', 'battery'].includes(picked?.needs ?? '') ? !!one : several ? many.length > 0 : true);

  const show = (o: CatalogEntry, cfg: Record<string, unknown>, name: string): HomeCardItem => ({ id: `preview-${o.kind}`, kind: o.kind, title: name, w: o.w, h: o.h, config: cfg });

  function pick(): void {
    areaId = picked?.needs === 'area' ? (areas[0]?.id ?? '') : '';
    areaIds = [];
    one = picked?.needs === 'battery' ? (batteries[0]?.deviceId ?? null) : null;
    many = [];
    title = '';
  }

  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      const entry = card ? CATALOG.find((o) => o.kind === card.kind) : null;
      picked = entry && card ? { ...entry, w: card.w ?? entry.w, h: card.h ?? entry.h } : null;
      if (entry && card) {
        const c = card.config;
        const ids = (v: unknown) => (Array.isArray(v) ? [...(v as string[])] : []);
        areaId = String(c.areaId ?? '');
        areaIds = ids(c.areaIds);
        one = (c.entityId ?? c.deviceId ?? null) as string | null;
        many = ids(c.entityIds).length ? ids(c.entityIds) : c.entityId ? [String(c.entityId)] : [];
        code = typeof c.code === 'string' ? c.code : CUSTOM_TEMPLATE;
        const plain = nameFor(entry, c);
        title = card.title === plain ? '' : card.title;
      }
    }
    wasOpen = open;
  });

  function save(o: CatalogEntry): void {
    onsave({ kind: o.kind, title: title.trim() || nameFor(o, config), config: { ...config }, w: card ? o.w : (o.wide ?? o.w), h: o.h });
    open = false;
  }
</script>

<WidgetPicker
  bind:open
  bind:picked
  options={CATALOG}
  editing={!!card}
  title="Add a card"
  addLabel="Add to dashboard"
  description="Each one shows your own data. Pick one to set it up."
  canSave={ready}
  onpick={pick}
  onsave={save}
>
  {#snippet preview(o)}
    {@const cfg = sample(o)}
    <HomeCard card={show(o, cfg, nameFor(o, cfg))} h={o.h} />
  {/snippet}
  {#snippet live(o)}
    {@const cfg = ready ? config : sample(o)}
    <HomeCard card={show(o, cfg, title.trim() || nameFor(o, cfg))} h={o.h} />
  {/snippet}
  {#snippet form(o)}
    <div class="cd">
      {#if o.needs === 'area'}
        <Select label="Room" options={areas.map((a) => ({ value: a.id, label: a.name }))} bind:value={areaId} />
      {:else if o.needs === 'section'}
        <Select label="Room" options={[{ value: '', label: 'No room, only a title' }, ...areas.map((a) => ({ value: a.id, label: a.name }))]} bind:value={areaId} />
      {:else if o.needs === 'rooms'}
        <MultiSelect label="Rooms" optional placeholder="All rooms" hint="In the order you pick them." options={areas.map((a) => ({ value: a.id, label: a.name }))} bind:value={areaIds} />
      {:else if o.needs === 'battery'}
        <Select label="Battery" options={batteries.map((b) => ({ value: b.deviceId, label: b.name }))} value={one ?? ''} onchange={(v: string) => (one = v)} />
      {:else if several}
        <MultiSelect
          label={o.needs === 'sensors' || o.needs === 'readings' ? 'Sensors' : o.needs === 'climates' ? 'Thermostats' : 'Devices'}
          placeholder="Pick one or more"
          hint={o.needs === 'sensors' ? 'Up to five with the same unit share a chart.' : undefined}
          options={choices.map((c) => ({ value: c.value, label: c.label, hint: c.hint, disabled: o.needs === 'sensors' && many.length >= 5 && !many.includes(c.value) }))}
          bind:value={many}
        />
      {:else if o.needs}
        <Combobox label={o.needs === 'climate' ? 'Thermostat' : 'Device'} options={choices} bind:value={one} placeholder="Search by name or room" />
      {/if}
      {#if !ready}<p transition:reveal>The preview shows an example until you pick something.</p>{/if}
      {#if o.kind !== 'clock' && o.kind !== 'scenes' && o.kind !== 'rooms'}<Input label="Title" optional placeholder={nameFor(o, config)} bind:value={title} />{/if}
      {#if o.kind === 'custom'}<CodeEditor bind:value={code} language="text" label="Code" height="300px" />{/if}
      {#if !card}<p>It goes at the end of the page. You can move and resize it there.</p>{/if}
    </div>
  {/snippet}
</WidgetPicker>

<style>
  .cd { display: flex; flex-direction: column; gap: var(--space-4); }
  .cd p { margin: 0; font-size: 13px; line-height: 20px; color: var(--ink-muted); }
</style>
