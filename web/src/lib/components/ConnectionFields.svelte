<script lang="ts">
  /** The fields of one connection. Only what is needed; the rest is under "More settings". */
  import { Button, Input, Select, reveal } from '@aelytud/kronos-ui';
  import type { ConnectionForm } from '$lib/connection.svelte.js';
  import { getAreas } from '$lib/state/home.svelte.js';

  interface Props {
    form: ConnectionForm;
  }
  let { form }: Props = $props();
  let more = $state(false);
  const rooms = $derived([{ value: '', label: 'No room' }, ...getAreas().map((a) => ({ value: a.id, label: a.name }))]);
</script>

<div class="cf">
  {#if form.id === 'matter' || form.id === 'zwave'}
    <Input label="Address" bind:value={form.url} required placeholder={form.id === 'matter' ? 'ws://matter.lan:5580/ws' : 'ws://zwave.lan:3000'} />
  {:else if form.id === 'zigbee_mqtt' || form.id === 'nut'}
    <div class="cf-host">
      <Input label={form.id === 'nut' ? 'Address of the UPS or NAS' : 'Address of the MQTT broker'} bind:value={form.host} required placeholder={form.id === 'nut' ? 'ups.lan' : 'mqtt.lan'} />
      <Input label="Port" type="number" bind:value={form.port} required />
    </div>
    {#if form.id === 'zigbee_mqtt'}
      <div class="cf-two">
        <Input label="User" optional bind:value={form.username} autocomplete="off" />
        <Input label="Password" optional type="password" bind:value={form.password} autocomplete="new-password" placeholder={form.hasPassword ? 'Saved, leave empty to keep it' : ''} />
      </div>
      <div><Button size="sm" variant="ghost" iconRight={more ? 'chevron-up' : 'chevron-down'} aria-expanded={more} onclick={() => (more = !more)}>More settings</Button></div>
      {#if more}
        <div class="cf-two" transition:reveal>
          <Input label="Zigbee2MQTT topic" bind:value={form.topic} />
          <Input label="Discovery prefix" bind:value={form.prefix} />
        </div>
      {/if}
    {/if}
  {:else if form.id === 'esphome'}
    {#each form.nodes as node, i (i)}
      <fieldset transition:reveal>
        <legend>{node.name || 'New board'}</legend>
        <div class="cf-two">
          <Input label="Name" bind:value={node.name} required placeholder="Hallway sensor" />
          <Select label="Room" options={rooms} bind:value={node.area_id} />
        </div>
        <div class="cf-host">
          <Input label="Address" bind:value={node.host} required placeholder="hallway-sensor.lan" />
          <Input label="Port" type="number" bind:value={node.port} required />
        </div>
        <Input label="Encryption key" optional bind:value={node.encryption_key} autocomplete="off" placeholder={node.has_secret ? 'Saved, leave empty to keep it' : ''} hint="In the YAML of the board under api, encryption, key" />
        <div><Button size="sm" variant="ghost" onclick={() => (form.nodes = form.nodes.filter((_, n) => n !== i))}>Remove board</Button></div>
      </fieldset>
    {/each}
    <div><Button size="sm" variant="secondary" icon="plus" onclick={() => (form.nodes = [...form.nodes, { id: '', name: '', host: '', port: '6053', password: '', encryption_key: '', area_id: '' }])}>Add board</Button></div>
  {/if}
</div>

<style>
  .cf { display: flex; flex-direction: column; gap: var(--space-4); }
  .cf-two { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-3); }
  .cf-host { display: grid; grid-template-columns: minmax(0, 1fr) 112px; gap: var(--space-3); }
  .cf fieldset { display: flex; flex-direction: column; gap: var(--space-3); margin: 0; padding: 0 0 var(--space-4); border: 0; border-bottom: 1px solid var(--line); }
  .cf legend { padding: 0 0 var(--space-2); font-size: 14px; font-weight: 600; }
  @media (max-width: 560px) { .cf-two { grid-template-columns: 1fr; } }
</style>
