<script lang="ts">
  /* When the network was searched, and under "Advanced" where, why, and what to leave out. */
  import { Button, SectionDisclosure, Switch, Table, TagInput, errorMessage, pushToast, relativeTime, type TableColumn, Reveal, reveal } from '@aelytud/kronos-ui';
  import { discovery, whyText, type FoundItem, type SearchedNetwork } from '$lib/state/discovery.svelte.js';
  import { session } from '$lib/state/session.svelte.js';

  const allowed = $derived(session.can('bridges.manage'));
  $effect(() => {
    void discovery.refresh().catch(() => null);
  });
  // The times are relative, so they have to move on.
  let tick = $state(0);
  $effect(() => {
    const t = setInterval(() => (tick += 1), 20_000);
    return () => clearInterval(t);
  });
  const status = $derived.by(() => {
    void tick;
    if (!discovery.loaded) return 'Looking for devices in your network';
    if (!discovery.enabled) return 'The network search is turned off.';
    if (discovery.scanning) {
      const { done, total } = discovery.progress;
      return total ? `Searching your network, ${done} of ${total} addresses` : 'Searching your network';
    }
    if (!discovery.lastScan) return 'The first search starts in a few seconds.';
    return `Searched ${relativeTime(discovery.lastScan)}${discovery.nextScan ? `, next search ${relativeTime(discovery.nextScan)}` : ''}.`;
  });

  async function run(what: () => Promise<void>): Promise<boolean> {
    try {
      await what();
      return true;
    } catch (e) {
      pushToast({ title: errorMessage(e), tone: 'danger' });
      return false;
    }
  }

  // What is typed but not saved yet.
  let edited = $state<{ networks: string[]; exclude: string[] } | null>(null);
  let saving = $state(false);
  const values = $derived(edited ?? { networks: [...discovery.settings.networks], exclude: [...discovery.settings.exclude] });
  async function save(enabled: boolean): Promise<void> {
    saving = true;
    if (await run(() => discovery.configure({ enabled, ...values }))) edited = null;
    saving = false;
  }

  const four = /^(\d{1,3})\.(\d{1,3})\.\d{1,3}\.\d{1,3}(\/\d{1,2})?$/;
  const PRIVATE = 'Only private networks such as 192.168.1.0/24 can be searched';
  function network(v: string): string | null {
    const m = four.exec(v.trim());
    if (!m) return 'Write it like 192.168.1.0/24';
    const [a, b] = [Number(m[1]), Number(m[2])];
    return a === 10 || a === 127 || (a === 192 && b === 168) || (a === 172 && b >= 16 && b <= 31) ? null : PRIVATE;
  }
  const exclude = (v: string) => (four.test(v.trim()) || v.includes(':') ? null : 'Write an address or a network such as 192.168.1.0/24');

  const networkColumns: TableColumn<SearchedNetwork>[] = [
    { key: 'network', label: 'Network', mono: true },
    { key: 'why', label: 'Why', width: '60%', text: (n) => n.reasons.map(whyText).join('. ') },
    { key: 'found', label: 'Found', num: true, text: (n) => n.found }
  ];
  const ignoredColumns: TableColumn<FoundItem>[] = [
    { key: 'name', label: 'Ignored' },
    { key: 'detail', label: 'What', width: '45%', text: (f) => `${f.detail}, ${f.host}` },
    { key: 'actions', label: '', num: true, render: again }
  ];
</script>

{#snippet again(f: FoundItem)}<Button size="sm" variant="ghost" onclick={() => void run(() => discovery.ignore(f.id, false))}>Show again</Button>{/snippet}

<section class="ns" aria-label="Network search">
  <div class="ns-line">
    <p role="status">{status}</p>
    {#if allowed && discovery.enabled}<Button size="sm" variant="secondary" loading={discovery.scanning} onclick={() => void run(() => discovery.search())}>Search now</Button>{/if}
  </div>
  <SectionDisclosure title="Network search" description="Which networks are searched and why, and what is left out">
    <div class="ns-body">
      {#if discovery.fixed.off}
        <p>The search is turned off in the configuration file (bridges.discovery.enabled).</p>
      {:else}
        <Switch label="Search by itself" description="Looks for new devices after every start and then every few hours. It only asks who is there and never tries a password." checked={discovery.enabled} disabled={!allowed || saving} onchange={(on) => void save(on)} />
        <Reveal when={discovery.enabled}>
          <Table columns={networkColumns} rows={discovery.searched} rowKey={(n) => n.network}>
            {#snippet empty()}No network searched yet.{/snippet}
          </Table>
          {#if allowed}
            <form onsubmit={(e) => { e.preventDefault(); void save(true); }}>
              <TagInput label="Also search" value={values.networks} validate={network} placeholder="192.168.20.0/24" hint="Only for networks that are missing above" onchange={(v) => (edited = { ...values, networks: v })} />
              <TagInput label="Never search" value={values.exclude} validate={exclude} placeholder="192.168.1.50" hint={discovery.fixed.exclude.length ? `The configuration file also leaves out ${discovery.fixed.exclude.join(', ')}` : 'Addresses or whole networks'} onchange={(v) => (edited = { ...values, exclude: v })} />
              {#if edited}
                <div class="ns-acts" transition:reveal>
                  <Button type="submit" size="sm" variant="primary" loading={saving}>Save</Button>
                  <Button size="sm" variant="ghost" onclick={() => (edited = null)}>Cancel</Button>
                </div>
              {/if}
            </form>
          {/if}
        </Reveal>
        {#if discovery.ignored.length}<Table columns={ignoredColumns} rows={discovery.ignored} rowKey={(f) => f.id} />{/if}
      {/if}
    </div>
  </SectionDisclosure>
</section>

<style>
  .ns { display: flex; flex-direction: column; gap: var(--space-3); }
  .ns p { margin: 0; font-size: 13px; line-height: 20px; color: var(--ink-muted); font-variant-numeric: tabular-nums; }
  .ns-line { display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); min-height: 32px; }
  .ns-body, .ns form { display: flex; flex-direction: column; gap: var(--space-4); }
  .ns-acts { display: flex; gap: var(--space-2); }
</style>
