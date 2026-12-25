<script lang="ts">
  /*
   * One scene as a button that answers the press: it gives a little under the finger, a ring
   * spreads from where it was touched, a bar runs along the bottom while the home switches,
   * then a check shows and the button stays marked as the scene that is on.
   */
  import { Icon, errorMessage, pushToast } from '@aelytud/kronos-ui';
  import { activateScene, getLastScene } from '$lib/state/home.svelte.js';
  import type { SceneItem } from '$lib/types/homemanager.js';

  interface Props {
    scene: SceneItem;
    disabled?: boolean;
  }
  let { scene, disabled = false }: Props = $props();

  type Phase = 'idle' | 'busy' | 'done';
  let phase = $state<Phase>('idle');
  let ripple = $state<{ x: number; y: number; key: number } | null>(null);

  const on = $derived(getLastScene()?.id === scene.id);
  const since = $derived(on ? new Date(getLastScene()!.at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) : '');

  const icon = $derived.by(() => {
    const n = scene.name.toLowerCase();
    if (/movie|film|tv|cinema/.test(n)) return 'play';
    if (/morning|wake|day/.test(n)) return 'sun';
    if (/away|leave|out|lock/.test(n)) return 'lock';
    if (/night|sleep|bed/.test(n)) return 'moon';
    return 'lightbulb';
  });

  const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

  async function press(ev: MouseEvent): Promise<void> {
    if (phase === 'busy' || disabled) return;
    const box = (ev.currentTarget as HTMLElement).getBoundingClientRect();
    // Keyboard presses have no pointer position: start the ring in the middle.
    const x = ev.clientX ? ev.clientX - box.left : box.width / 2;
    const y = ev.clientY ? ev.clientY - box.top : box.height / 2;
    ripple = { x, y, key: Date.now() };
    phase = 'busy';
    try {
      // At least a moment of "working", so a fast answer still reads as something happening.
      await Promise.all([activateScene(scene.id), wait(450)]);
      phase = 'done';
      navigator.vibrate?.(12);
      await wait(1200);
    } catch (err) {
      pushToast({ title: `${scene.name} did not start`, description: errorMessage(err), tone: 'danger' });
    } finally {
      phase = 'idle';
    }
  }

  const sub = $derived(
    phase === 'busy' ? 'Starting…' : phase === 'done' ? 'Done' : on ? `On since ${since}` : `${scene.entities.length} ${scene.entities.length === 1 ? 'device' : 'devices'}`
  );
</script>

<button
  type="button"
  class="sb is-{phase}"
  class:is-on={on}
  {disabled}
  aria-pressed={on}
  aria-busy={phase === 'busy'}
  onclick={press}
>
  {#if ripple}
    {#key ripple.key}<span class="sb-ripple" style:left="{ripple.x}px" style:top="{ripple.y}px"></span>{/key}
  {/if}
  <span class="sb-ic">
    {#key phase === 'done'}
      <span class="sb-ic-in"><Icon name={phase === 'done' ? 'check' : (icon as 'play')} size={20} /></span>
    {/key}
  </span>
  <span class="sb-text">
    <strong>{scene.name}</strong>
    <span aria-live="polite">{sub}</span>
  </span>
  <span class="sb-bar" aria-hidden="true"></span>
</button>

<style>
  .sb { position: relative; isolation: isolate; overflow: hidden; display: flex; align-items: center; gap: var(--space-3); width: 100%; height: 100%; min-height: 0; padding: var(--space-3) var(--space-4); border: 0; border-radius: var(--tile-radius, 20px); background: var(--tile-bg, var(--bg-100)); color: var(--ink); font: inherit; text-align: left; cursor: pointer; transition: transform 160ms cubic-bezier(0.2, 0.8, 0.2, 1), background-color 260ms ease; }
  .sb:hover:not(:disabled) { background: color-mix(in srgb, var(--ink) 4%, var(--tile-bg, var(--bg-100))); }
  .sb:active:not(:disabled) { transform: scale(0.97); transition-duration: 80ms; }
  .sb:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .sb:disabled { opacity: 0.5; cursor: not-allowed; }
  .sb.is-on, .sb.is-done { background: color-mix(in srgb, var(--accent) 16%, var(--tile-bg, var(--bg-100))); }

  .sb-ic { display: grid; place-items: center; flex: none; width: 40px; height: 40px; border-radius: 50%; background: var(--tile-well, var(--bg-200)); color: var(--ink-muted); transition: background-color 260ms ease, color 260ms ease, transform 300ms cubic-bezier(0.34, 1.56, 0.64, 1); }
  .sb.is-on .sb-ic, .sb.is-done .sb-ic { background: var(--accent); color: white; }
  .sb.is-done .sb-ic { transform: scale(1.08); }
  .sb-ic-in { display: grid; animation: sb-pop 320ms cubic-bezier(0.34, 1.56, 0.64, 1); }
  @keyframes sb-pop { from { transform: scale(0.4); opacity: 0; } }

  .sb-text { display: flex; flex-direction: column; min-width: 0; }
  .sb-text strong { font-size: var(--tile-name, 15px); line-height: 1.3; font-weight: 600; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; }
  .sb-text span { font-size: 13px; line-height: 18px; color: var(--ink-muted); font-variant-numeric: tabular-nums; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

  .sb-ripple { position: absolute; z-index: -1; width: 16px; height: 16px; margin: calc(-1 * var(--space-2)) 0 0 calc(-1 * var(--space-2)); border-radius: 50%; background: var(--accent); opacity: 0.25; pointer-events: none; animation: sb-ripple 600ms ease-out forwards; }
  @keyframes sb-ripple { to { transform: scale(40); opacity: 0; } }

  .sb-bar { position: absolute; left: 0; right: 0; bottom: 0; height: 3px; background: var(--accent); transform: scaleX(0); transform-origin: left; opacity: 0; }
  .sb.is-busy .sb-bar { opacity: 1; animation: sb-run 900ms cubic-bezier(0.4, 0, 0.2, 1) infinite; }
  .sb.is-done .sb-bar { opacity: 0; transform: scaleX(1); transition: opacity 400ms ease; }
  @keyframes sb-run { 0% { transform: scaleX(0); transform-origin: left; } 50% { transform: scaleX(1); transform-origin: left; } 50.1% { transform-origin: right; } 100% { transform: scaleX(0); transform-origin: right; } }

  /* Narrow tile: icon over the name, no detail line. */
  @container (max-width: 150px) and (min-height: 90px) {
    .sb { flex-direction: column; justify-content: center; gap: var(--space-2); text-align: center; }
    .sb-text { align-items: center; }
    .sb-text span { display: none; }
  }

  @media (prefers-reduced-motion: reduce) {
    .sb, .sb-ic { transition: none; }
    .sb-ripple { display: none; }
    .sb-ic-in { animation: none; }
    .sb.is-busy .sb-bar { animation: none; transform: scaleX(0.6); }
  }
  /* Low buttons: one line, smaller icon. */
  @container (max-height: 80px) {
    .sb { padding: var(--space-2) var(--space-3); gap: var(--space-3); }
    .sb-ic { width: 32px; height: 32px; }
    .sb-text span { display: none; }
  }
</style>
