<script lang="ts">
  /* The kit's tile, filled from a device and wired to its commands. */
  import { EntityTile } from '@aelytud/kronos-ui';
  import { entityBrightness, entityCurrentTemp, entityIcon, entityTargetTemp, isControllable, isOn, plainName, stateText, stateTone } from '$lib/entity.js';
  import { getAreas } from '$lib/state/home.svelte.js';
  import type { EntityItem } from '$lib/types/homemanager.js';
  import { flip, run } from './actions.js';

  interface Props {
    entity: EntityItem;
    /** Shorter name where the room is already said. */
    label?: string;
    /** Show the room under the name. */
    showArea?: boolean;
    fill?: boolean;
    compact?: boolean;
  }
  let { entity, label, showArea = false, fill = false, compact = false }: Props = $props();

  const kind = $derived(
    entity.domain === 'light' && entity.capabilities.includes('brightness') ? 'level' : entity.domain === 'climate' ? 'climate' : isControllable(entity) ? 'toggle' : 'sensor'
  );
  const room = $derived(showArea ? (getAreas().find((a) => a.id === entity.areaId)?.name ?? '') : '');
  // A low tile has two lines under the icon: the room shares the second one with the state.
  const one = $derived(fill && (kind === 'toggle' || kind === 'sensor'));
</script>

<EntityTile
  name={label ?? plainName(entity)}
  icon={entityIcon(entity)}
  {kind}
  {fill}
  {compact}
  on={kind === 'climate' ? entity.attributes.action === 'Heating' : isOn(entity)}
  level={entityBrightness(entity)}
  target={entityTargetTemp(entity) ?? 20}
  current={entityCurrentTemp(entity)}
  state={kind === 'toggle' || kind === 'sensor' ? (one && kind === 'toggle' && room ? `${room}, ${stateText(entity)}` : stateText(entity)) : undefined}
  tone={stateTone(entity)}
  hue={typeof entity.attributes.hue === 'number' ? entity.attributes.hue : null}
  area={one && kind === 'toggle' ? '' : room}
  unavailable={entity.state === 'unavailable'}
  ontoggle={() => flip(entity)}
  onlevel={(v) => void run(entity, 'set_brightness', { brightness: v })}
  ontarget={(t) => void run(entity, 'set_temperature', { temperature: t })}
/>
