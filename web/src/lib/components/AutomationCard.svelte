<script lang="ts">
  /*
   * One automation as a sentence you can read out loud: "When the front door opens, if it is
   * after sunset: turn on Hallway light." Underneath when it last ran. On the right the switch that
   * matters most, Run (spins, then ticks) and a menu for edit and delete. Clicking the card edits.
   */
  import { Dropdown, Icon, Switch, type MenuItem } from '@aelytud/kronos-ui';
  import { formatRunStatus, isOpening, isRunError, plainName } from '$lib/entity.js';
  import { getEntities, getRuns, getScenes, toggleAutomation, triggerAutomation } from '$lib/state/home.svelte.js';
  import type { ActionDef, AutomationItem, ConditionDef, TriggerDef } from '$lib/types/homemanager.js';

  interface Props {
    auto: AutomationItem;
    canTrigger: boolean;
    canWrite: boolean;
    onedit: () => void;
    ondelete: () => void;
  }
  let { auto, canTrigger, canWrite, onedit, ondelete }: Props = $props();

  const find = (id: string) => getEntities().find((e) => e.id === id);
  const name = (id: string) => (find(id) ? plainName(find(id)!) : undefined) ?? id.split('.').pop()?.replaceAll('_', ' ') ?? id;
  const word = (s: string) => s.replaceAll('_', ' ');

  function when(t: TriggerDef): string {
    if (t.type === 'time') return `it is ${t.at}`;
    if (t.type === 'event') return `${word(t.event_type)} happens`;
    if (t.type === 'numeric_state') return t.above != null ? `${name(t.entity_id)} goes above ${t.above}` : `${name(t.entity_id)} drops below ${t.below}`;
    if (t.entity_id === 'sun.sun') return t.to === 'below_horizon' ? 'the sun sets' : 'the sun rises';
    const on = t.to === 'on';
    if (on || t.to === 'off') {
      const e = find(t.entity_id);
      const cls = String(e?.attributes.device_class ?? '');
      if (e && isOpening(e)) return `${name(t.entity_id)} ${on ? 'opens' : 'closes'}`;
      if (cls === 'motion' || cls === 'occupancy') return `${name(t.entity_id)} ${on ? 'sees movement' : 'sees no movement'}`;
      return `${name(t.entity_id)} turns ${t.to}`;
    }
    return `${name(t.entity_id)} becomes ${word(t.to)}`;
  }
  function onlyIf(c: ConditionDef): string {
    if (c.type === 'time_range') return `it is between ${c.after} and ${c.before}`;
    if (c.type === 'numeric_state') return c.above != null ? `${name(c.entity_id)} is above ${c.above}` : `${name(c.entity_id)} is below ${c.below}`;
    if (c.entity_id === 'sun.sun') return c.is === 'below_horizon' ? 'it is dark' : 'it is light';
    return `${name(c.entity_id)} is ${word(c.is)}`;
  }
  function act(a: ActionDef): string {
    if (a.type === 'delay') return a.seconds >= 60 ? `wait ${Math.round(a.seconds / 60)} min` : `wait ${a.seconds} s`;
    if (a.type === 'log') return 'write a note to the log';
    if (a.type === 'activate_scene') return `start ${getScenes().find((s) => s.id === a.scene_id)?.name ?? 'a scene'}`;
    const verb: Record<string, string> = { turn_on: 'turn on', turn_off: 'turn off', toggle: 'toggle', lock: 'lock', unlock: 'unlock', set_brightness: 'dim', set_temperature: 'set', open: 'open', close: 'close' };
    const p = (a.params ?? {}) as { temperature?: number; brightness?: number };
    const to = a.action === 'set_temperature' && p.temperature != null ? ` to ${p.temperature} °C` : a.action === 'set_brightness' && p.brightness != null ? ` to ${p.brightness} %` : '';
    return `${verb[a.action] ?? word(a.action)} ${name(a.entity_id)}${to}`;
  }
  /** "turn on A", "turn on B" → "turn on A and B". */
  function mergeVerbs(xs: string[]): string[] {
    const out: string[] = [];
    for (const x of xs) {
      const m = /^(turn on|turn off|lock|unlock|dim|open|close) (.+)$/.exec(x);
      const prev = out.at(-1);
      const pm = prev ? /^(turn on|turn off|lock|unlock|dim|open|close) (.+)$/.exec(prev) : null;
      if (m && pm && m[1] === pm[1]) out[out.length - 1] = `${prev} & ${m[2]}`;
      else out.push(x);
    }
    return out.map((x) => x.replace(/ & ([^&]+)$/, ' and $1').replaceAll(' & ', ', '));
  }
  const join = (xs: string[]) => (xs.length <= 1 ? (xs[0] ?? '') : `${xs.slice(0, -1).join(', ')} and ${xs.at(-1)}`);

  const sentence = $derived({
    when: join(auto.triggers.map(when)) || 'you run it',
    cond: join(auto.conditions.map(onlyIf)),
    then: join(mergeVerbs(auto.actions.map(act))) || 'nothing yet'
  });
  const lead = $derived(auto.triggers[0]?.type === 'time' ? 'clock' : auto.triggers[0]?.type === 'numeric_state' ? 'gauge' : 'zap');
  const last = $derived(getRuns().find((r) => r.automationId === auto.id) ?? null);
  const lastText = $derived.by(() => {
    if (!last) return 'Has not run yet';
    const d = new Date(last.executedAt);
    const today = d.toDateString() === new Date().toDateString();
    const at = today ? d.toTimeString().slice(0, 5) : d.toLocaleDateString([], { day: 'numeric', month: 'short' });
    return `Last ran ${at}`;
  });

  let phase = $state<'idle' | 'busy' | 'done'>('idle');
  async function run(ev: MouseEvent): Promise<void> {
    ev.stopPropagation();
    if (phase === 'busy') return;
    phase = 'busy';
    const t0 = performance.now();
    try {
      await triggerAutomation(auto.id);
      await new Promise((r) => setTimeout(r, Math.max(0, 450 - (performance.now() - t0))));
      phase = 'done';
      setTimeout(() => (phase = 'idle'), 1400);
    } catch {
      phase = 'idle';
    }
  }
  const menu = $derived<MenuItem[]>([
    { label: 'Edit', onSelect: onedit },
    { separator: true },
    { label: 'Delete', danger: true, onSelect: ondelete }
  ]);
</script>

<article class="ac" class:is-off={!auto.enabled}>
  <button type="button" class="ac-main" onclick={() => canWrite && onedit()} disabled={!canWrite} aria-label="Edit {auto.name}">
    <span class="ac-ic"><Icon name={lead} size={18} /></span>
    <span class="ac-text">
      <strong>{auto.name}</strong>
      <span class="ac-rule">
        <em>When</em> {sentence.when}{#if sentence.cond}, <em>if</em> {sentence.cond}{/if}: {sentence.then}.
      </span>
      <span class="ac-last" class:is-bad={Boolean(last && isRunError(last.status))}>{lastText}{last && isRunError(last.status) ? `, ${formatRunStatus(last.status).toLowerCase()}` : ''}{!auto.enabled ? ', paused' : ''}</span>
    </span>
  </button>
  <div class="ac-side">
    <button type="button" class="ac-run is-{phase}" disabled={!canTrigger || !auto.enabled} onclick={run} aria-label="Run {auto.name} now">
      {#if phase === 'busy'}<span class="ac-spin" aria-hidden="true"></span>{:else if phase === 'done'}<span class="ac-pop"><Icon name="check" size={14} /></span>{:else}<Icon name="play" size={14} />{/if}
      <span>{phase === 'done' ? 'Done' : 'Run'}</span>
    </button>
    <Switch label="{auto.name} on" hideLabel checked={auto.enabled} disabled={!canTrigger} onchange={(v) => void toggleAutomation(auto.id, v)} />
    {#if canWrite}
      <Dropdown items={menu} align="end">
        {#snippet trigger({ toggle })}
          <button type="button" class="ac-more" aria-label="More for {auto.name}" onclick={toggle}><Icon name="more-horizontal" size={16} /></button>
        {/snippet}
      </Dropdown>
    {/if}
  </div>
</article>

<style>
  .ac { display: flex; align-items: center; gap: var(--space-4); padding: var(--space-1) var(--space-4) var(--space-1) var(--space-1); border-radius: 14px; background: var(--bg-100); box-shadow: inset 0 0 0 1px var(--line); transition: background-color 160ms ease, opacity 200ms ease; }
  .ac:hover { background: color-mix(in srgb, var(--ink) 3%, var(--bg-100)); }
  .ac-main { display: flex; align-items: flex-start; gap: var(--space-4); flex: 1; min-width: 0; padding: var(--space-4) 0 var(--space-4) var(--space-4); border: 0; background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; }
  .ac-main:disabled { cursor: default; }
  .ac-main:focus-visible { outline: 2px solid var(--focus); outline-offset: -2px; border-radius: 12px; }
  .ac-ic { display: grid; place-items: center; flex: none; width: 20px; height: 20px; color: var(--ink-muted); }
  .ac-text { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .ac-text strong { font-size: 15px; line-height: 20px; font-weight: 600; }
  .ac-rule { font-size: 14px; line-height: 20px; color: var(--ink); text-wrap: pretty; }
  .ac-rule em { font-style: normal; color: var(--ink-muted); }
  .ac.is-off .ac-rule { color: var(--ink-muted); }
  .ac-last { margin-top: var(--space-1); font-size: 13px; line-height: 18px; color: var(--ink-muted); }
  .ac-last.is-bad { color: var(--danger); }

  .ac-side { display: flex; align-items: center; gap: var(--space-3); flex: none; }
  .ac-run { display: inline-flex; align-items: center; gap: var(--space-2); height: 32px; padding: 0 var(--space-3); border: 0; border-radius: var(--radius-md); background: var(--bg-200); color: var(--ink); font: inherit; font-size: 14px; font-weight: 500; cursor: pointer; transition: background-color 140ms ease, color 140ms ease, scale 100ms ease; }
  .ac-run:hover:not(:disabled) { background: var(--bg-300); }
  .ac-run:active:not(:disabled) { scale: 0.96; }
  .ac-run:disabled { opacity: 0.45; cursor: not-allowed; }
  .ac-run.is-done { background: color-mix(in srgb, var(--success) 18%, var(--bg-200)); color: var(--success); }
  .ac-spin { width: 12px; height: 12px; border-radius: 50%; border: 1.5px solid var(--line-strong); border-top-color: var(--ink); animation: ac-spin 700ms linear infinite; }
  @keyframes ac-spin { to { rotate: 360deg; } }
  .ac-pop { display: grid; animation: ac-pop 300ms cubic-bezier(0.34, 1.6, 0.64, 1) both; }
  @keyframes ac-pop { from { scale: 0.3; opacity: 0; } to { scale: 1; opacity: 1; } }
  .ac-more { display: grid; place-items: center; width: 32px; height: 32px; border: 0; border-radius: var(--radius-md); background: none; color: var(--ink-muted); cursor: pointer; }
  .ac-more:hover { background: var(--bg-200); color: var(--ink); }

  @media (max-width: 720px) {
    .ac { flex-direction: column; align-items: stretch; padding: var(--space-1) var(--space-1) var(--space-3); }
    .ac-side { padding-left: calc(var(--space-6) + var(--space-8)); }
  }
  @media (prefers-reduced-motion: reduce) { .ac-spin { animation-duration: 2s; } .ac-pop { animation: none; } }
</style>
