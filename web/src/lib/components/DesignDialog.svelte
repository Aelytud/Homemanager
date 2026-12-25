<script lang="ts">
  /*
   * "Design for me": several finished layouts of this home, shown with its own data. Options and
   * a wish in plain words change all of them at once. A layout is used as a whole, or single
   * cards of it go onto the page as it is.
   */
  import { Button, Callout, Checkbox, Dialog, Input, MultiSelect, Segmented, Skeleton, errorMessage, Reveal, reveal } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import { homeApi } from '$lib/api/homemanager.js';
  import { cardKey, fromDto } from '$lib/dashboard.js';
  import { getAreas } from '$lib/state/home.svelte.js';
  import type { DesignAnswer, DesignOptions, InstanceInfo } from '$lib/types/homemanager.js';
  import type { HomeCardItem } from './HomeCard.svelte';
  import LayoutPreview from './LayoutPreview.svelte';

  interface Props {
    open: boolean;
    tab: string;
    title: string;
    onuse: (cards: HomeCardItem[], how: 'replace' | 'add') => void;
  }
  let { open = $bindable(), tab, title, onuse }: Props = $props();

  const NONE: DesignOptions = { size: 'normal', show: [], hide: [], skipRooms: [], without: [] };
  let options = $state<DesignOptions>(structuredClone(NONE));
  let wish = $state('');
  let answer = $state.raw<DesignAnswer | null>(null);
  let chosen = $state('');
  let loading = $state(false);
  let failed = $state<string | null>(null);
  let how = $state('replace');
  let single = $state<string[]>([]);

  let ai = $state<InstanceInfo['ai']>('none');
  let aiBusy = $state(false);
  let aiError = $state<string | null>(null);
  let aiProposal = $state.raw<DesignAnswer['proposals'][number] | null>(null);
  const hasAi = $derived(ai !== undefined && ai !== 'none');

  const proposals = $derived([...(answer?.proposals ?? []), ...(aiProposal ? [aiProposal] : [])]);
  const current = $derived(proposals.find((p) => p.id === chosen) ?? proposals[0] ?? null);
  const layouts = $derived(new Map(proposals.map((p) => [p.id, p.widgets.map(fromDto)])));
  const cards = $derived(current ? (layouts.get(current.id) ?? []) : []);
  const changed = $derived(options.size !== 'normal' || wish.trim() !== '' || [options.show, options.hide, options.skipRooms, options.without].some((l) => l.length > 0));

  function choose(id: string): void {
    chosen = id;
    single = [];
  }

  let turn = 0;
  async function load(): Promise<void> {
    const mine = ++turn;
    loading = true;
    try {
      const r = await homeApi.designDashboard(tab, { options: $state.snapshot(options), wish, ai: false });
      if (mine !== turn) return;
      const asked = r.wish.style && r.wish.style !== answer?.wish.style ? r.wish.style : null;
      answer = r;
      failed = null;
      if (asked && r.proposals.some((p) => p.id === asked)) chosen = asked;
      single = [];
    } catch (err) {
      if (mine === turn) failed = errorMessage(err);
    } finally {
      if (mine === turn) loading = false;
    }
  }

  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      options = structuredClone(NONE);
      wish = '';
      chosen = '';
      how = 'replace';
      aiProposal = null;
      aiError = null;
      void load();
      void api.get<InstanceInfo>('/api/v1/instance').then((r) => (ai = r.ai)).catch(() => null);
    }
    wasOpen = open;
  });

  let wait: ReturnType<typeof setTimeout> | undefined;
  function typed(): void {
    clearTimeout(wait);
    wait = setTimeout(() => void load(), 450);
  }
  const without = (list: string[], id: string) => list.filter((x) => x !== id);
  function setGroup(id: string, on: boolean): void {
    options.show = on ? [...without(options.show, id), id] : without(options.show, id);
    options.hide = on ? without(options.hide, id) : [...without(options.hide, id), id];
    void load();
  }
  function press(c: HomeCardItem): void {
    if (how === 'add') {
      single = single.includes(c.id) ? without(single, c.id) : [...single, c.id];
    } else if (current?.id === 'ai' && aiProposal) {
      aiProposal = { ...aiProposal, widgets: aiProposal.widgets.filter((w) => w.id !== c.id) };
    } else {
      options.without = [...options.without, cardKey(c)];
      void load();
    }
  }
  function startOver(): void {
    options = structuredClone(NONE);
    wish = '';
    void load();
  }
  async function askAi(): Promise<void> {
    aiBusy = true;
    aiError = null;
    try {
      const style = current && current.id !== 'ai' ? current.id : 'overview';
      const r = await homeApi.designDashboard(tab, { options: $state.snapshot(options), wish, ai: true, style });
      aiProposal = r.proposals.find((p) => p.id === 'ai') ?? null;
      chosen = 'ai';
    } catch (err) {
      aiError = errorMessage(err);
    } finally {
      aiBusy = false;
    }
  }
  function use(): void {
    const picked = how === 'add' ? cards.filter((c) => single.includes(c.id)) : cards;
    open = false;
    onuse(picked, how === 'add' ? 'add' : 'replace');
  }
</script>

<Dialog bind:open title="Design for me" description="Finished layouts for your home. Nothing changes until you use one." maxWidth="1240px">
  <div class="dd">
    <div class="dd-side">
      <Input label="Wish" optional placeholder="Office first, no automations" maxlength={500} bind:value={wish} oninput={typed} />
      {#if wish.trim() && answer && (answer.wish.understood.length || answer.wish.unclear.length)}
        <div class="dd-said" transition:reveal aria-live="polite">
          {#each answer.wish.understood as u (u)}<p>{u}</p>{/each}
          {#each answer.wish.unclear as u (u)}<p class="is-unclear">Not understood: {u}</p>{/each}
        </div>
      {/if}
      <div class="dd-field">
        <span class="dd-label">Size of the cards</span>
        <Segmented block items={[{ value: 'compact', label: 'Small' }, { value: 'normal', label: 'Normal' }, { value: 'large', label: 'Large' }]} bind:value={options.size} onchange={() => void load()} />
      </div>
      {#if current && current.groups.length}
        <fieldset>
          <legend class="dd-label">On the page</legend>
          <div class="dd-groups">
            {#each current.groups as g (g.id)}<Checkbox label={g.label} checked={g.on} onchange={(v) => setGroup(g.id, v)} />{/each}
          </div>
        </fieldset>
      {/if}
      {#if getAreas().length > 1}
        <MultiSelect label="Leave out rooms" optional placeholder="All rooms are in" options={getAreas().map((a) => ({ value: a.id, label: a.name }))} bind:value={options.skipRooms} onchange={() => void load()} />
      {/if}
      {#if changed}
        <p class="dd-note" transition:reveal>
          {#if options.without.length}{options.without.length} {options.without.length === 1 ? 'card' : 'cards'} left out.{/if}
          <button type="button" onclick={startOver}>Start over</button>
        </p>
      {/if}
      {#if hasAi}
        <div class="dd-ai">
          <Button size="sm" variant="secondary" loading={aiBusy} onclick={() => void askAi()}>{ai === 'ollama' ? 'Ask the local AI' : 'Ask Claude'}</Button>
          <p class="dd-note">{ai === 'ollama' ? 'One more proposal. It runs in your network.' : 'One more proposal. Sends the names of rooms, devices, scenes and automations to Anthropic.'}</p>
          <Reveal when={aiError}><Callout tone="danger" word="No proposal">{aiError}</Callout></Reveal>
        </div>
      {/if}
    </div>

    <div class="dd-main">
      {#if failed}
        <Callout tone="danger" word="No proposals">{failed}</Callout>
        <Button variant="secondary" onclick={() => void load()}>Try again</Button>
      {:else}
        <div>
          <!-- The small pictures are for the pointer; the names below are the control. -->
          <div class="dd-list" aria-hidden="true">
            {#if !answer}
              {#each [1, 2, 3, 4, 5] as i (i)}<div class="dd-prop"><Skeleton shape="block" height={104} /></div>{/each}
            {:else}
              {#each proposals as p (p.id)}
                <div class="dd-prop" class:is-on={p.id === current?.id}>
                  <div class="dd-thumb" inert><LayoutPreview cards={layouts.get(p.id) ?? []} /></div>
                  <button type="button" tabindex="-1" onclick={() => choose(p.id)}>{p.title}</button>
                </div>
              {/each}
            {/if}
          </div>
          {#if answer}<Segmented block items={proposals.map((p) => ({ value: p.id, label: p.title }))} value={current?.id} onchange={choose} />{:else}<Skeleton shape="block" height={36} />{/if}
        </div>
        <div class="dd-bar">
          <p>{current?.description ?? ''}</p>
          <Segmented items={[{ value: 'replace', label: 'Whole layout' }, { value: 'add', label: 'Single cards' }]} bind:value={how} onchange={() => (single = [])} />
        </div>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div class="dd-stage" class:is-loading={loading} tabindex="0" role="region" aria-label="Preview of {current?.title ?? 'the layout'}">
          {#if current && cards.length}
            <LayoutPreview {cards} onpress={press} action={how === 'add' ? 'Choose' : 'Leave out'} marked={how === 'add' && single.length ? single : null} />
          {:else if current}
            <p class="dd-note">Nothing is left to show. Turn something on again.</p>
          {/if}
        </div>
      {/if}
    </div>
  </div>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" disabled={!cards.length || loading || (how === 'add' && !single.length)} onclick={use}>
      {how === 'add' ? `Add ${single.length || ''} ${single.length === 1 ? 'card' : 'cards'}`.replace('  ', ' ') : `Use for ${title}`}
    </Button>
  {/snippet}
</Dialog>

<style>
  .dd { display: grid; grid-template-columns: 260px minmax(0, 1fr); gap: var(--space-8); height: min(680px, 100dvh - 260px); }
  .dd-side { display: flex; flex-direction: column; gap: var(--space-5); min-height: 0; overflow-y: auto; padding: 2px; margin: -2px; }
  .dd-side > :global(*) { flex: none; }
  .dd-label { display: block; margin: 0 0 var(--space-2); padding: 0; font-size: 13px; line-height: 20px; font-weight: 500; color: var(--ink); }
  fieldset { margin: 0; padding: 0; border: 0; min-width: 0; }
  .dd-groups { display: grid; grid-template-columns: 1fr; gap: var(--space-2); }
  .dd-said p, .dd-note { margin: 0; font-size: 13px; line-height: 20px; color: var(--ink-muted); }
  .dd-said { margin-top: calc(-1 * var(--space-3)); }
  .dd-said .is-unclear { color: var(--warning); }
  .dd-note button { padding: 0; border: 0; background: none; color: var(--ink); font: inherit; text-decoration: underline; text-underline-offset: 3px; cursor: pointer; }
  .dd-note button:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; border-radius: 2px; }
  .dd-ai { display: flex; flex-direction: column; align-items: flex-start; gap: var(--space-2); }

  .dd-main { display: flex; flex-direction: column; gap: var(--space-4); min-width: 0; min-height: 0; }
  .dd-list { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(0, 1fr); gap: var(--space-2); margin-bottom: var(--space-2); }
  .dd-prop { position: relative; min-width: 0; padding: var(--space-2); border-radius: 12px; }
  .dd-prop button { position: absolute; inset: 0; border: 0; border-radius: inherit; background: none; font-size: 0; cursor: pointer; }
  .dd-prop:has(button):hover { background: var(--hover); }
  .dd-prop.is-on { box-shadow: inset 0 0 0 1px var(--ink); }
  .dd-thumb { --tile-bg: var(--bg-200); --tile-well: var(--bg-300); height: 104px; border-radius: 4px; overflow: hidden; }
  .dd-bar { display: flex; align-items: center; justify-content: space-between; gap: var(--space-4); flex: none; }
  .dd-bar p { margin: 0; font-size: 14px; line-height: 20px; color: var(--ink-muted); }
  .dd-stage { flex: 1; min-height: 0; overflow-y: auto; padding: var(--space-4); border-radius: 12px; background: var(--bg-000); box-shadow: inset 0 0 0 1px var(--line); transition: opacity 160ms ease; }
  .dd-stage.is-loading { opacity: 0.6; }
  .dd-stage:focus-visible { outline: 2px solid var(--focus); outline-offset: -2px; }
  @media (max-width: 860px) {
    .dd { grid-template-columns: minmax(0, 1fr); height: auto; gap: var(--space-6); }
    .dd-side { overflow: visible; order: 2; }
    .dd-list { display: none; }
    .dd-groups { grid-template-columns: 1fr 1fr; }
    .dd-stage { max-height: 60dvh; }
    .dd-bar { flex-direction: column; align-items: flex-start; }
  }
  @media (prefers-reduced-motion: reduce) { .dd-stage { transition: none; } }
</style>
