<script lang="ts">
  /*
   * First-run guide on the home page. A fresh Homemanager has no devices, no rooms and no meter,
   * and nothing on screen says where to begin. The guide lists the few things that make a home
   * work, in order, ticks each one off from real data, and takes you straight to the place where
   * it is done. It hides itself once the essentials are done, or when you close it.
   */
  import { Button, Icon, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import { getAreas, getBridges, getDevices, getEntities, saveArea } from '$lib/state/home.svelte.js';
  import { session } from '$lib/state/session.svelte.js';

  interface Props {
    /** Called when the person closes the guide. */
    onhide: () => void;
  }
  let { onhide }: Props = $props();

  const areas = $derived(getAreas());
  const devices = $derived(getDevices());
  const entities = $derived(getEntities());
  const bridges = $derived(getBridges().filter((b) => b.protocol !== 'virtual'));

  const canBridges = $derived(session.can('bridges.manage'));
  const canRooms = $derived(session.can('devices.manage'));

  const connected = $derived(bridges.some((b) => b.enabled && b.status === 'online') || devices.some((d) => d.protocol !== 'virtual'));
  const hasRooms = $derived(areas.length > 0);
  const unplaced = $derived(devices.filter((d) => !d.areaId).length);
  const placed = $derived(devices.length > 0 && unplaced === 0);
  const metered = $derived(entities.some((e) => typeof e.attributes.energy_role === 'string' && e.attributes.energy_role !== ''));

  const essentials = $derived([connected, hasRooms, placed]);
  const done = $derived(essentials.filter(Boolean).length);

  /** How devices reach Homemanager; one bridge per radio or protocol. */
  const WAYS = [
    { id: 'zigbee_mqtt', name: 'Zigbee', need: 'A Zigbee USB stick running Zigbee2MQTT, and an MQTT broker.' },
    { id: 'matter', name: 'Matter / Thread', need: 'A Matter server (python-matter-server) reachable over WebSocket.' },
    { id: 'zwave', name: 'Z-Wave', need: 'A Z-Wave stick running Z-Wave JS UI with its WebSocket server on.' },
    { id: 'esphome', name: 'ESPHome', need: 'ESP boards flashed with ESPHome; you only need their IP address.' }
  ] as const;

  const bridgeState = (id: string) => bridges.find((b) => b.id === id);

  const ROOM_IDEAS = ['Living room', 'Kitchen', 'Bedroom', 'Bathroom', 'Office', 'Hallway', 'Garden'];
  const freeIdeas = $derived(ROOM_IDEAS.filter((n) => !areas.some((a) => a.name.toLowerCase() === n.toLowerCase())));
  let adding = $state<string | null>(null);

  async function addRoom(name: string): Promise<void> {
    adding = name;
    try {
      const id = name.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_|_$/g, '');
      await saveArea({ id, name, floor: 'ground' }, true);
    } catch (err) {
      pushToast({ title: `Could not add ${name}`, description: errorMessage(err), tone: 'danger' });
    } finally {
      adding = null;
    }
  }

  const ART = [
    '        /\\        ',
    '       /  \\   ~   ',
    '      /    \\      ',
    '     /______\\     ',
    '     | []  []|    ',
    '     |   __  |    ',
    '_____|__|__|_|____'
  ].join('\n');
</script>

<section class="sg" aria-labelledby="sg-title">
  <header class="sg-head">
    <pre class="sg-art" aria-hidden="true">{ART}</pre>
    <div class="sg-intro">
      <h2 id="sg-title">Set up your home</h2>
      <p>Three steps until this page shows your own rooms and devices. {done} of 3 done.</p>
      <div class="sg-bar" role="progressbar" aria-label="Setup progress" aria-valuemin={0} aria-valuemax={3} aria-valuenow={done}>
        <span style:width="{(done / 3) * 100}%"></span>
      </div>
    </div>
    <button type="button" class="sg-close" onclick={onhide}>Hide guide</button>
  </header>

  <ol class="sg-steps">
    <li class:is-done={connected}>
      <span class="sg-num">{#if connected}<Icon name="check" size={14} />{:else}1{/if}</span>
      <div class="sg-body">
        <h3>Connect your devices</h3>
        <p>Pick how your devices talk. Homemanager connects to the hub or radio you already run and brings in everything paired to it.</p>
        <ul class="sg-ways">
          {#each WAYS as w (w.id)}
            {@const b = bridgeState(w.id)}
            <li>
              <div>
                <strong>{w.name}</strong>
                {#if b?.enabled}<em class:is-ok={b.status === 'online'}>{b.status === 'online' ? `connected · ${b.deviceCount} devices` : b.status}</em>{/if}
                <span>{w.need}</span>
              </div>
              {#if canBridges}
                <Button size="sm" variant={b?.enabled ? 'ghost' : 'secondary'} href={`/settings?tab=integrations&configure=${w.id}`}>{b?.enabled ? 'Settings' : 'Connect'}</Button>
              {/if}
            </li>
          {/each}
        </ul>
        {#if !canBridges}<p class="sg-note">Only an administrator can connect bridges.</p>{/if}
      </div>
    </li>

    <li class:is-done={hasRooms}>
      <span class="sg-num">{#if hasRooms}<Icon name="check" size={14} />{:else}2{/if}</span>
      <div class="sg-body">
        <h3>Add your rooms</h3>
        <p>{hasRooms ? `${areas.map((a) => a.name).join(', ')}.` : 'Rooms group your devices and become the big tiles on this page.'} Tap to add one:</p>
        {#if canRooms}
          <div class="sg-chips">
            {#each freeIdeas as name (name)}
              <button type="button" class="sg-chip" disabled={adding !== null} onclick={() => void addRoom(name)}>
                <Icon name="plus" size={13} />{adding === name ? 'Adding…' : name}
              </button>
            {/each}
            <a class="sg-chip is-link" href="/settings">Other room…</a>
          </div>
        {:else}
          <p class="sg-note">Only an administrator can add rooms.</p>
        {/if}
      </div>
    </li>

    <li class:is-done={placed}>
      <span class="sg-num">{#if placed}<Icon name="check" size={14} />{:else}3{/if}</span>
      <div class="sg-body">
        <h3>Put each device in its room</h3>
        <p>
          {#if devices.length === 0}
            Once devices are connected, open each one and choose its room.
          {:else if unplaced}
            {unplaced} of {devices.length} devices have no room yet.
          {:else}
            All {devices.length} devices have a room.
          {/if}
        </p>
        {#if devices.length}<Button size="sm" variant={placed ? 'ghost' : 'secondary'} href="/devices">Open devices</Button>{/if}
      </div>
    </li>

    <li class="is-optional" class:is-done={metered}>
      <span class="sg-num">{#if metered}<Icon name="check" size={14} />{:else}<Icon name="zap" size={13} />{/if}</span>
      <div class="sg-body">
        <h3>Optional: show your power use</h3>
        <p>If a meter, plug or inverter measures power, open it under Devices and set what it measures (home, solar, grid or battery). The energy page and the power card fill in from that.</p>
      </div>
    </li>
  </ol>
</section>

<style>
  .sg { display: flex; flex-direction: column; gap: var(--space-5); padding: var(--space-6); border-radius: 20px; background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line); }
  .sg-head { display: flex; align-items: center; gap: var(--space-6); }
  .sg-art { flex: none; margin: 0; font-family: var(--font-mono); font-size: 12px; line-height: 14px; color: var(--ink-subtle); }
  .sg-intro { flex: 1; min-width: 0; }
  .sg-intro h2 { margin: 0; font-size: 20px; line-height: 28px; font-weight: 600; letter-spacing: -0.01em; }
  .sg-intro p { margin: 4px 0 10px; color: var(--ink-muted); font-size: 14px; }
  .sg-bar { max-width: 320px; height: 6px; border-radius: 3px; background: var(--bg-300); overflow: hidden; }
  .sg-bar span { display: block; height: 100%; border-radius: inherit; background: var(--ink); transition: width 300ms ease; }
  .sg-close { align-self: flex-start; padding: 6px 10px; border: 0; border-radius: var(--radius-md); background: none; color: var(--ink-muted); font: inherit; font-size: 13px; cursor: pointer; }
  .sg-close:hover { background: var(--bg-200); color: var(--ink); }
  .sg-close:focus-visible, .sg-chip:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }

  .sg-steps { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  .sg-steps > li { display: grid; grid-template-columns: 28px minmax(0, 1fr); gap: var(--space-4); padding: var(--space-4) 0; border-top: 1px solid var(--line); }
  .sg-num { display: grid; place-items: center; width: 28px; height: 28px; border-radius: 50%; background: var(--bg-000); box-shadow: inset 0 0 0 1px var(--line-strong); font-size: 13px; font-weight: 600; color: var(--ink); }
  .is-done .sg-num { background: var(--ink); color: var(--bg-000); box-shadow: none; }
  .is-optional .sg-num { color: var(--ink-muted); }
  .sg-body h3 { margin: 3px 0 4px; font-size: 15px; line-height: 22px; font-weight: 600; }
  .is-done .sg-body h3 { color: var(--ink-muted); }
  .sg-body > p { margin: 0 0 var(--space-3); max-width: 70ch; font-size: 14px; line-height: 21px; color: var(--ink-muted); }
  .sg-note { font-size: 13px !important; }

  .sg-ways { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: var(--space-2); }
  .sg-ways li { display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); padding: 12px 14px; border-radius: 12px; background: var(--bg-000); box-shadow: inset 0 0 0 1px var(--line); }
  .sg-ways div { display: flex; flex-direction: column; min-width: 0; font-size: 13px; line-height: 19px; color: var(--ink-muted); }
  .sg-ways strong { font-size: 14px; font-weight: 600; color: var(--ink); }
  .sg-ways em { font-style: normal; font-size: 12px; color: var(--warning); }
  .sg-ways em.is-ok { color: var(--success); }

  .sg-chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .sg-chip { display: inline-flex; align-items: center; gap: 4px; height: 32px; padding: 0 12px; border: 0; border-radius: 16px; background: var(--bg-000); box-shadow: inset 0 0 0 1px var(--line-strong); color: var(--ink); font: inherit; font-size: 13px; text-decoration: none; cursor: pointer; }
  .sg-chip:hover:not(:disabled) { background: var(--bg-200); }
  .sg-chip:disabled { opacity: 0.5; cursor: default; }
  .sg-chip.is-link { box-shadow: none; color: var(--ink-muted); }

  @media (max-width: 720px) { .sg-art { display: none; } .sg-head { flex-wrap: wrap; } }
</style>
