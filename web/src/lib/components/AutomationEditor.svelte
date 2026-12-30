<script lang="ts">
  /*
   * An automation as three questions: when does it start, does something else have to be true,
   * and what happens. Every line is a device from the home and words, no ids.
   */
  import { Button, Combobox, Drawer, Input, Select, Switch, TimePicker, errorMessage, pushToast, reveal } from '@aelytud/kronos-ui';
  import { getAreas, getEntities, getScenes, saveAutomation } from '$lib/state/home.svelte.js';
  import { commandsFor, deviceChoices, hasStates, measures, obeys, statesOf } from '$lib/steps.js';
  import type { ActionDef, AutomationItem, ConditionDef, EntityItem, TriggerDef } from '$lib/types/homemanager.js';
  import CommandStep from './CommandStep.svelte';
  import StepRow from './StepRow.svelte';

  interface Props {
    open: boolean;
    /** The automation to change; without one a new one is made. */
    item: AutomationItem | null;
  }
  let { open = $bindable(), item }: Props = $props();

  let draft = $state<AutomationItem>(blank());
  let saving = $state(false);
  let failed = $state<string | null>(null);

  const entities = $derived(getEntities());
  const find = (id: string) => getEntities().find((e) => e.id === id);
  const first = (fits: (e: EntityItem) => boolean) => getEntities().find(fits);

  function blank(): AutomationItem {
    return { id: '', name: '', description: '', enabled: true, triggers: [], conditions: [], actions: [] };
  }
  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      failed = null;
      draft = item ? (structuredClone($state.snapshot(item)) as AutomationItem) : { ...blank(), triggers: [newTrigger('state')], actions: [newAction('call_service')] };
    }
    wasOpen = open;
  });

  function newTrigger(type: string): TriggerDef {
    if (type === 'numeric_state') return { type, entity_id: '', above: null, below: null };
    if (type === 'time') return { type, at: '20:00' };
    if (type === 'event') return { type, event_type: 'scene_activated' };
    return { type: 'state', entity_id: '', to: 'on' };
  }
  function newCondition(type: string): ConditionDef {
    if (type === 'numeric_state') return { type, entity_id: '', above: null, below: null };
    if (type === 'state') return { type, entity_id: '', is: 'on' };
    return { type: 'time_range', after: '22:00', before: '06:00' };
  }
  function newAction(type: string): ActionDef {
    if (type === 'activate_scene') return { type, scene_id: getScenes()[0]?.id ?? '' };
    if (type === 'delay') return { type, seconds: 60 };
    if (type === 'log') return { type, level: 'info', message: '' };
    const e = first((x) => x.domain === 'light' && obeys(x)) ?? first(obeys);
    return { type: 'call_service', entity_id: '', action: commandsFor(e)[0]!.value, params: {} };
  }

  type Limit = { entity_id: string; above?: number | null; below?: number | null };
  const side = (l: Limit) => (l.below != null && l.above == null ? 'below' : 'above');
  function setLimit(l: Limit, s: string, text?: string): void {
    const value = text === undefined ? (l.above ?? l.below ?? null) : text === '' ? null : Number(text);
    l.above = s === 'above' ? value : null;
    l.below = s === 'below' ? value : null;
  }
  const stateOptions = (id: string, now: string, how: 'becomes' | 'is') => {
    const list = statesOf(find(id)).map((s) => ({ value: s.value, label: s[how] }));
    return list.some((s) => s.value === now) ? list : [...list, { value: now, label: `${how === 'is' ? 'is' : 'becomes'} ${now}` }];
  };
  const firstState = (id: string) => statesOf(find(id))[0]!.value;

  const limitOk = (l: Limit) => !!l.entity_id && (l.above != null || l.below != null);
  const ready = $derived(
    draft.name.trim() !== '' &&
      draft.actions.length > 0 &&
      draft.triggers.every((t) => (t.type === 'state' ? !!t.entity_id : t.type === 'numeric_state' ? limitOk(t) : t.type === 'time' ? !!t.at : !!t.event_type.trim())) &&
      draft.conditions.every((c) => (c.type === 'state' ? !!c.entity_id : c.type === 'numeric_state' ? limitOk(c) : !!c.after && !!c.before)) &&
      draft.actions.every((a) => (a.type === 'call_service' ? !!a.entity_id : a.type === 'activate_scene' ? !!a.scene_id : a.type === 'delay' ? a.seconds > 0 : !!a.message.trim()))
  );

  async function save(): Promise<void> {
    saving = true;
    failed = null;
    try {
      await saveAutomation($state.snapshot(draft) as AutomationItem, !item);
      open = false;
      pushToast({ title: item ? 'Automation changed' : 'Automation added', tone: 'success' });
    } catch (err) {
      failed = errorMessage(err);
    } finally {
      saving = false;
    }
  }
</script>

{#snippet limit(l: Limit)}
  <div class="ae-three">
    <Combobox label="Sensor" options={deviceChoices(entities, getAreas(), measures, l.entity_id || undefined).map((o) => ({ ...o, label: find(o.value)?.name ?? o.label }))} value={l.entity_id || null} onchange={(v) => (l.entity_id = v ?? '')} placeholder="Search by name or room" />
    <Select label="Is" options={[{ value: 'above', label: 'above' }, { value: 'below', label: 'below' }]} value={side(l)} onchange={(v) => setLimit(l, v)} />
    <Input label="Value" type="number" step="any" suffix={find(l.entity_id)?.unit ?? ''} value={String(l.above ?? l.below ?? '')} onchange={(e) => setLimit(l, side(l), e.currentTarget.value)} />
  </div>
{/snippet}

<Drawer bind:open size="lg" title={item ? `Edit ${item.name}` : 'New automation'}>
  <form id="automation" class="ae" onsubmit={(e) => { e.preventDefault(); if (ready) void save(); }}>
    <div class="ae-top">
      <Input label="Name" bind:value={draft.name} placeholder="Hallway light on motion" />
      <Input label="Note" optional bind:value={draft.description} />
    </div>
    <Switch label="Switched on" bind:checked={draft.enabled} />

    <section>
      <header><h3>When</h3><Button size="sm" variant="ghost" icon="plus" onclick={() => (draft.triggers = [...draft.triggers, newTrigger('state')])}>Add</Button></header>
      {#if !draft.triggers.length}<p>Nothing starts it by itself. It only runs when you press Run.</p>{:else if draft.triggers.length > 1}<p>One of these is enough.</p>{/if}
      <ul>
        {#each draft.triggers as t, i (i)}
          <StepRow remove="Remove this start" onremove={() => (draft.triggers = draft.triggers.filter((_, n) => n !== i))}>
            {#snippet kind()}
              <Select label="Start" value={t.type} onchange={(v) => (draft.triggers[i] = newTrigger(v))} options={[{ value: 'state', label: 'Device changes' }, { value: 'numeric_state', label: 'Value reached' }, { value: 'time', label: 'Time of day' }, { value: 'event', label: 'Event' }]} />
            {/snippet}
            {#if t.type === 'state'}
              <div class="ae-two">
                <Combobox label="Device" options={deviceChoices(entities, getAreas(), hasStates, t.entity_id || undefined)} value={t.entity_id || null} onchange={(v) => { t.entity_id = v ?? ''; t.to = firstState(t.entity_id); }} placeholder="Search by name or room" />
                <Select label="Change" options={stateOptions(t.entity_id, t.to, 'becomes')} value={t.to} onchange={(v) => (t.to = v)} />
              </div>
            {:else if t.type === 'numeric_state'}
              {@render limit(t)}
            {:else if t.type === 'time'}
              <TimePicker label="Time" step={1} zone="" bind:value={t.at} />
            {:else}
              <Input label="Name of the event" mono bind:value={t.event_type} />
            {/if}
          </StepRow>
        {/each}
      </ul>
    </section>

    <section>
      <header><h3>Only if</h3><Button size="sm" variant="ghost" icon="plus" onclick={() => (draft.conditions = [...draft.conditions, newCondition('time_range')])}>Add</Button></header>
      {#if !draft.conditions.length}<p>Always. Add a time or a state, for example only at night.</p>{:else if draft.conditions.length > 1}<p>All of these have to be true.</p>{/if}
      <ul>
        {#each draft.conditions as c, i (i)}
          <StepRow remove="Remove this condition" onremove={() => (draft.conditions = draft.conditions.filter((_, n) => n !== i))}>
            {#snippet kind()}
              <Select label="Condition" value={c.type} onchange={(v) => (draft.conditions[i] = newCondition(v))} options={[{ value: 'time_range', label: 'Time of day' }, { value: 'state', label: 'State of a device' }, { value: 'numeric_state', label: 'Value of a sensor' }]} />
            {/snippet}
            {#if c.type === 'time_range'}
              <div class="ae-two">
                <TimePicker label="From" step={1} zone="" bind:value={c.after} />
                <TimePicker label="Until" step={1} zone="" bind:value={c.before} />
              </div>
            {:else if c.type === 'state'}
              <div class="ae-two">
                <Combobox label="Device" options={deviceChoices(entities, getAreas(), hasStates, c.entity_id || undefined)} value={c.entity_id || null} onchange={(v) => { c.entity_id = v ?? ''; c.is = firstState(c.entity_id); }} placeholder="Search by name or room" />
                <Select label="State" options={stateOptions(c.entity_id, c.is, 'is')} value={c.is} onchange={(v) => (c.is = v)} />
              </div>
            {:else}
              {@render limit(c)}
            {/if}
          </StepRow>
        {/each}
      </ul>
    </section>

    <section>
      <header><h3>Then</h3><Button size="sm" variant="ghost" icon="plus" onclick={() => (draft.actions = [...draft.actions, newAction('call_service')])}>Add</Button></header>
      {#if !draft.actions.length}<p>Add what should happen.</p>{:else if draft.actions.length > 1}<p>One after the other.</p>{/if}
      <ul>
        {#each draft.actions as a, i (i)}
          <StepRow remove="Remove this step" onremove={() => (draft.actions = draft.actions.filter((_, n) => n !== i))}>
            {#snippet kind()}
              <Select label="Step" value={a.type} onchange={(v) => (draft.actions[i] = newAction(v))} options={[{ value: 'call_service', label: 'Control a device' }, ...(getScenes().length ? [{ value: 'activate_scene', label: 'Start a scene' }] : []), { value: 'delay', label: 'Wait' }, { value: 'log', label: 'Write to the log' }]} />
            {/snippet}
            {#if a.type === 'call_service'}
              <CommandStep entity={a.entity_id} action={a.action} params={a.params ?? {}} onchange={(n) => (draft.actions[i] = { type: 'call_service', ...n })} />
            {:else if a.type === 'activate_scene'}
              <Select label="Scene" options={getScenes().map((s) => ({ value: s.id, label: s.name }))} value={a.scene_id} onchange={(v) => (a.scene_id = v)} />
            {:else if a.type === 'delay'}
              <Input label="Time" type="number" min={1} suffix="seconds" value={String(a.seconds)} onchange={(e) => (a.seconds = Math.max(1, Math.round(Number(e.currentTarget.value) || 1)))} />
            {:else}
              <Input label="Text" bind:value={a.message} />
            {/if}
          </StepRow>
        {/each}
      </ul>
    </section>
    {#if failed}<p class="ae-bad" role="alert" transition:reveal>{failed}</p>{/if}
  </form>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" type="submit" form="automation" loading={saving} disabled={!ready}>{item ? 'Save' : 'Add automation'}</Button>
  {/snippet}
</Drawer>

<style>
  .ae { display: flex; flex-direction: column; gap: var(--space-6); }
  .ae-top, .ae-two { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: var(--space-3); }
  .ae-two { grid-template-columns: minmax(0, 2fr) minmax(0, 1fr); }
  .ae-three { display: grid; grid-template-columns: minmax(0, 2fr) minmax(0, 1fr) minmax(0, 1fr); gap: var(--space-3); }
  header { display: flex; align-items: center; justify-content: space-between; }
  h3 { margin: 0; font-size: 16px; line-height: 24px; font-weight: 600; }
  section p { margin: 0; font-size: 13px; line-height: 20px; color: var(--ink-muted); }
  ul { list-style: none; margin: 0; padding: 0; }
  .ae-bad { margin: 0; font-size: 14px; line-height: 20px; color: var(--danger); }
  @media (max-width: 720px) {
    .ae-top { grid-template-columns: minmax(0, 1fr); }
    .ae-three { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
    .ae-three > :global(:first-child) { grid-column: 1 / -1; }
  }
</style>
