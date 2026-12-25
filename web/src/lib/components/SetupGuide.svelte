<script lang="ts">
  /*
   * First run on the home page: what is still missing before the page shows the own home. Each
   * line disappears once it is done, and the whole block with the last one.
   */
  import { Button, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import { integrationName, slug } from '$lib/connection.svelte.js';
  import { getAreas, getBridges, getDevices, saveArea } from '$lib/state/home.svelte.js';
  import { session } from '$lib/state/session.svelte.js';

  interface Props {
    /** Called when the person closes the guide. */
    onhide: () => void;
  }
  let { onhide }: Props = $props();

  const areas = $derived(getAreas());
  const devices = $derived(getDevices());
  const failing = $derived(getBridges().filter((b) => b.enabled && b.status !== 'online'));
  const unplaced = $derived(devices.filter((d) => !d.areaId).length);
  const canAdd = $derived(session.can('bridges.manage') && session.can('devices.manage'));
  const canRooms = $derived(session.can('devices.manage'));

  const IDEAS = ['Living room', 'Kitchen', 'Bedroom', 'Bathroom', 'Office', 'Hallway'];
  const ideas = $derived(IDEAS.filter((n) => !areas.some((a) => a.name.toLowerCase() === n.toLowerCase())));
  let adding = $state<string | null>(null);

  async function addRoom(name: string): Promise<void> {
    adding = name;
    try {
      await saveArea({ id: slug(name), name, floor: 'ground' }, true);
    } catch (err) {
      pushToast({ title: `Could not add ${name}`, description: errorMessage(err), tone: 'danger' });
    } finally {
      adding = null;
    }
  }
</script>

<section class="sg" aria-labelledby="sg-title">
  <header><h2 id="sg-title">Still to do</h2><Button size="sm" variant="ghost" onclick={onhide}>Hide</Button></header>
  <ul class="hm-list">
      {#each failing as b (b.id)}
        <li><span>{integrationName(b.id)} does not connect</span><span>{#if canAdd}<Button size="sm" variant="secondary" href={`/devices/add?kind=${b.id}`}>Fix</Button>{/if}</span></li>
      {/each}
      {#if !devices.length}
      <li>
        <span class="hm-cell">Add the first device<small>Zigbee, Matter, Z-Wave, ESPHome or a UPS</small></span>
        <span>{#if canAdd}<Button size="sm" variant="secondary" href="/devices/add">Add device</Button>{/if}</span>
      </li>
      {/if}
      {#if canRooms && ideas.length && areas.length < 3}
        <li>
          <span class="hm-cell">Rooms<small>{areas.length ? areas.map((a) => a.name).join(', ') : 'Devices are grouped by the room they are in'}</small></span>
          <span class="sg-rooms">
            {#each ideas as name (name)}<Button size="sm" variant="secondary" disabled={adding !== null} loading={adding === name} onclick={() => void addRoom(name)}>{name}</Button>{/each}
            <Button size="sm" variant="ghost" href="/settings">Other</Button>
          </span>
        </li>
      {/if}
      {#if unplaced && areas.length}
        <li><span>{unplaced} {unplaced === 1 ? 'device has' : 'devices have'} no room</span><span><Button size="sm" variant="secondary" href="/devices">Choose rooms</Button></span></li>
      {/if}
  </ul>
</section>

<style>
  header { display: flex; align-items: center; justify-content: space-between; margin-bottom: var(--space-2); }
  h2 { margin: 0; font-size: 16px; line-height: 24px; font-weight: 600; }
  .sg-rooms { display: flex; flex-wrap: wrap; gap: var(--space-1); }
</style>
