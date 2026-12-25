<script lang="ts">
  /** A scene: devices and the state each of them takes. It can start from how the home is now. */
  import { Button, Drawer, Input, MultiSelect, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import { entityBrightness, entityPosition, entityTargetTemp, isOn, plainName } from '$lib/entity.js';
  import { getAreas, getEntities, saveScene } from '$lib/state/home.svelte.js';
  import { commandsFor, obeys } from '$lib/steps.js';
  import type { EntityItem, SceneEntityTarget, SceneItem } from '$lib/types/homemanager.js';
  import CommandStep from './CommandStep.svelte';
  import StepRow from './StepRow.svelte';

  interface Props {
    open: boolean;
    item: SceneItem | null;
  }
  let { open = $bindable(), item }: Props = $props();

  let draft = $state<SceneItem>({ id: '', name: '', description: '', entities: [] });
  let saving = $state(false);
  let failed = $state<string | null>(null);
  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      failed = null;
      draft = item ? (structuredClone($state.snapshot(item)) as SceneItem) : { id: '', name: '', description: '', entities: [] };
    }
    wasOpen = open;
  });

  /** How a device is right now, as a command that brings it back there. */
  function asNow(e: EntityItem): SceneEntityTarget {
    const id = e.id;
    if (e.domain === 'climate') return { entity_id: id, action: 'set_temperature', params: { temperature: entityTargetTemp(e) ?? 20 } };
    if (e.domain === 'lock') return { entity_id: id, action: 'lock', params: {} };
    if (e.domain === 'cover') {
      const p = entityPosition(e);
      return p > 0 && p < 100 ? { entity_id: id, action: 'set_position', params: { position: p } } : { entity_id: id, action: p > 0 ? 'open' : 'close', params: {} };
    }
    if (!isOn(e)) return { entity_id: id, action: 'turn_off', params: {} };
    return commandsFor(e).some((c) => c.value === 'set_brightness') ? { entity_id: id, action: 'set_brightness', params: { brightness: entityBrightness(e) } } : { entity_id: id, action: 'turn_on', params: {} };
  }
  const choices = $derived(
    getEntities()
      .filter(obeys)
      .map((e) => ({ value: e.id, label: plainName(e), hint: getAreas().find((a) => a.id === e.areaId)?.name }))
      .sort((a, b) => a.label.localeCompare(b.label))
  );
  const chosen = $derived(draft.entities.map((t) => t.entity_id));
  function choose(ids: string[]): void {
    draft.entities = [
      ...draft.entities.filter((t) => ids.includes(t.entity_id) || !choices.some((c) => c.value === t.entity_id)),
      ...ids.filter((id) => !chosen.includes(id)).flatMap((id) => getEntities().find((e) => e.id === id) ?? []).map(asNow)
    ];
  }

  async function save(): Promise<void> {
    saving = true;
    failed = null;
    try {
      await saveScene($state.snapshot(draft) as SceneItem, !item);
      open = false;
      pushToast({ title: item ? 'Scene changed' : 'Scene added', tone: 'success' });
    } catch (err) {
      failed = errorMessage(err);
    } finally {
      saving = false;
    }
  }
</script>

<Drawer bind:open size="lg" title={item ? `Edit ${item.name}` : 'New scene'} description="Set the lights how you like them, then pick the devices. The scene takes them as they are now.">
  <form id="scene" class="se" onsubmit={(e) => { e.preventDefault(); if (draft.name.trim() && draft.entities.length) void save(); }}>
    <div class="se-top">
      <Input label="Name" bind:value={draft.name} placeholder="Movie night" />
      <Input label="Note" optional bind:value={draft.description} />
    </div>
    <MultiSelect label="Devices" placeholder="Pick the devices" options={choices} value={chosen} onchange={choose} />
    {#if draft.entities.length}
      <ul>
        {#each draft.entities as t, i (i)}
          <StepRow remove="Leave this device out" onremove={() => (draft.entities = draft.entities.filter((_, n) => n !== i))}>
            <CommandStep scene entity={t.entity_id} action={t.action} params={t.params ?? {}} onchange={(n) => (draft.entities[i] = n)} />
          </StepRow>
        {/each}
      </ul>
    {/if}
    {#if failed}<p role="alert">{failed}</p>{/if}
  </form>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" type="submit" form="scene" loading={saving} disabled={!draft.name.trim() || !draft.entities.length}>{item ? 'Save' : 'Add scene'}</Button>
  {/snippet}
</Drawer>

<style>
  .se { display: flex; flex-direction: column; gap: var(--space-5); }
  .se-top { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: var(--space-3); }
  ul { list-style: none; margin: 0; padding: 0; border-top: 1px solid var(--line); }
  p { margin: 0; font-size: 14px; line-height: 20px; color: var(--danger); }
  @media (max-width: 720px) { .se-top { grid-template-columns: minmax(0, 1fr); } }
</style>
