<script lang="ts" module>
  /** What a new custom card starts with: shows the bridge, the theme and a fetch. */
  export const CUSTOM_TEMPLATE = `<!-- One file: HTML, <\u0073tyle> and <\u0073cript>. Runs in a sandbox. -->
<\u0073tyle>
  .big { font-size: 40px; font-weight: 300; }
  .muted { color: var(--ink-muted); }
<\/style>

<div class="big" id="temp">–</div>
<div class="muted" id="where">Living room</div>

<\u0073cript>
  // homemanager.on(cb) gets every device whenever something changes.
  homemanager.on((entities) => {
    const t = entities.find((e) => e.unit === '°C');
    if (!t) return;
    document.getElementById('temp').textContent = t.value + ' °C';
    document.getElementById('where').textContent = t.name;
  });
  // homemanager.call('light.living_ceiling', 'toggle') sends a command.
  // fetch('https://…') works for sites that allow it (CORS).
<\/script>
`;
</script>

<script lang="ts">
  /*
   * A card made from your own code. It runs in /custom/frame.html, a sandboxed iframe with an
   * opaque origin (no access to Homemanager's session), gets the dashboard's colours as CSS
   * variables and a small bridge: `homemanager.on(cb)` for live device states and
   * `homemanager.call(entityId, action, params)` for commands (only if you may control devices).
   */
  import { getEntities, sendCommand } from '$lib/state/home.svelte.js';
  import { session } from '$lib/state/session.svelte.js';

  interface Props {
    code: string;
    title?: string;
  }
  let { code, title = 'Custom card' }: Props = $props();

  let frame = $state<HTMLIFrameElement>();
  let ready = $state(false);

  const THEME_VARS = ['--ink', '--ink-muted', '--ink-subtle', '--bg-000', '--bg-100', '--bg-200', '--bg-300', '--line', '--line-strong', '--accent', '--success', '--warning', '--danger', '--info', '--amber', '--emerald', '--sky', '--font-sans', '--font-mono'];

  function theme(): string {
    const cs = getComputedStyle(document.documentElement);
    const vars = THEME_VARS.map((v) => `${v}: ${cs.getPropertyValue(v).trim()};`).join(' ');
    return `:root { ${vars} color-scheme: ${document.documentElement.dataset.theme === 'light' ? 'light' : 'dark'}; }
html, body { margin: 0; height: 100%; background: transparent; color: var(--ink); font: 14px/1.4 var(--font-sans); }
body { overflow: hidden; }
a { color: var(--accent); }`;
  }

  const BRIDGE = `(function(){
var subs=[];var hm={entities:[],on:function(cb){subs.push(cb);if(hm.entities.length)cb(hm.entities);return function(){subs=subs.filter(function(f){return f!==cb})}},
entity:function(id){return hm.entities.find(function(e){return e.id===id})},
call:function(id,action,params){parent.postMessage({type:'hm:call',id:id,action:action,params:params||{}},'*')}};
window.homemanager=hm;
addEventListener('message',function(e){if(e.source!==parent)return;var m=e.data||{};if(m.type==='hm:state'){hm.entities=m.entities;subs.forEach(function(f){try{f(m.entities)}catch(err){console.error(err)}})}});
parent.postMessage({type:'hm:hello'},'*');})();`;

  function page(): string {
    return `<!doctype html><html><head><meta charset="utf-8"><style>${theme()}</style><script>${BRIDGE}<\/script></head><body>${code}</body></html>`;
  }

  function states() {
    return getEntities().map((e) => ({ id: e.id, name: e.name, domain: e.domain, state: e.state, value: e.numericValue ?? null, unit: e.unit ?? null, areaId: e.areaId ?? null, attributes: $state.snapshot(e.attributes) }));
  }

  function onMessage(e: MessageEvent): void {
    if (!frame || e.source !== frame.contentWindow) return;
    const m = (e.data ?? {}) as { type?: string; id?: string; action?: string; params?: Record<string, unknown> };
    if (m.type === 'hm:ready') frame.contentWindow?.postMessage({ type: 'hm:boot', html: page() }, '*');
    else if (m.type === 'hm:hello') {
      ready = true;
      frame.contentWindow?.postMessage({ type: 'hm:state', entities: states() }, '*');
    } else if (m.type === 'hm:call' && typeof m.id === 'string' && typeof m.action === 'string') {
      if (!session.can('devices.control')) return;
      if (!getEntities().some((x) => x.id === m.id)) return;
      void sendCommand(m.id, m.action, m.params ?? {});
    }
  }

  // Live states: every change goes to the card.
  $effect(() => {
    const list = states();
    if (ready) frame?.contentWindow?.postMessage({ type: 'hm:state', entities: list }, '*');
  });
  // New code: reload the frame.
  let src = $state('/custom/frame.html');
  $effect(() => {
    void code;
    ready = false;
    src = `/custom/frame.html?v=${Math.random().toString(36).slice(2, 8)}`;
  });
</script>

<svelte:window onmessage={onMessage} />

<iframe bind:this={frame} class="cc" {src} {title} sandbox="allow-scripts allow-forms allow-popups" referrerpolicy="no-referrer" loading="lazy"></iframe>

<style>
  .cc { display: block; flex: 1; width: 100%; height: 100%; min-height: 0; border: 0; background: transparent; }
</style>
