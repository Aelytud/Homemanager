<script lang="ts">
  /** One device and what it does: "Bedroom radiator, set to 17 °C". For automations and scenes. */
  import { Combobox, Input, Select } from '@aelytud/kronos-ui';
  import { getAreas, getEntities } from '$lib/state/home.svelte.js';
  import { commandsFor, deviceChoices, obeys } from '$lib/steps.js';

  interface Props {
    entity: string;
    action: string;
    params: Record<string, unknown>;
    /** A scene is a state: "switch over" makes no sense there. */
    scene?: boolean;
    onchange: (next: { entity_id: string; action: string; params: Record<string, unknown> }) => void;
  }
  let { entity, action, params, scene = false, onchange }: Props = $props();

  const find = (id: string) => getEntities().find((e) => e.id === id);
  const listed = (id: string) => commandsFor(find(id)).filter((c) => !scene || c.value !== 'toggle');
  const commands = $derived(listed(entity));
  /** Files may hold commands this form does not offer; they stay as they are. */
  const options = $derived([...commands.map((c) => ({ value: c.value, label: c.label })), ...(commands.some((c) => c.value === action) ? [] : [{ value: action, label: action.replaceAll('_', ' ') }])]);
  const command = $derived(commands.find((c) => c.value === action));
  const param = $derived(command?.param ?? (action === 'turn_on' && params.brightness != null ? commands.find((c) => c.value === 'set_brightness')?.param : undefined));

  function setDevice(id: string | null): void {
    if (!id) return;
    const next = listed(id);
    const same = next.find((c) => c.value === action) ?? next[0]!;
    onchange({ entity_id: id, action: same.value, params: same.value === action ? params : same.param ? { [same.param.key]: same.param.start } : {} });
  }
  function setCommand(value: string): void {
    const p = commands.find((c) => c.value === value)?.param;
    onchange({ entity_id: entity, action: value, params: p ? { [p.key]: params[p.key] ?? p.start } : {} });
  }
  function setValue(text: string): void {
    if (!param || text === '') return;
    const n = Math.min(param.max, Math.max(param.min, Number(text)));
    if (Number.isFinite(n)) onchange({ entity_id: entity, action, params: { ...params, [param.key]: n } });
  }
</script>

<div class="cs" class:has-value={!!param}>
  <Combobox label="Device" options={deviceChoices(getEntities(), getAreas(), obeys, entity || undefined)} value={entity || null} onchange={setDevice} placeholder="Search by name or room" />
  <Select label="Does" {options} value={action} onchange={setCommand} />
  {#if param}
    <Input label={param.label} type="number" min={param.min} max={param.max} step={param.step} suffix={param.unit} value={String(params[param.key] ?? param.start)} onchange={(e) => setValue(e.currentTarget.value)} />
  {/if}
</div>

<style>
  .cs { display: grid; grid-template-columns: minmax(0, 2fr) minmax(0, 1fr); gap: var(--space-3); }
  .cs.has-value { grid-template-columns: minmax(0, 2fr) minmax(0, 1fr) minmax(0, 1fr); }
  @media (max-width: 720px) {
    .cs, .cs.has-value { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
    .cs > :global(:first-child) { grid-column: 1 / -1; }
  }
</style>
