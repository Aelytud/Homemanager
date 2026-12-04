<script lang="ts">
  import {
    Button,
    Callout,
    Dialog,
    Input,
    PageHeader,
    Status,
    Table,
    type TableColumn,
    type Tone
  } from '@aelytud/kronos-ui';
  import { getBridges, refreshAll, startPairing } from '$lib/state/home.svelte.js';
  import type { BridgeItem } from '$lib/types/homemanager.js';

  type BridgeRow = BridgeItem & Record<string, unknown>;

  const bridges = $derived(getBridges());

  let pairOpen = $state(false);
  let activeBridge = $state<BridgeItem | null>(null);
  let pairCode = $state('');
  let pairResult = $state<string | null>(null);
  let pairError = $state<string | null>(null);
  let pairing = $state(false);

  const columns: TableColumn<BridgeRow>[] = [
    { key: 'name', label: 'Bridge', sortable: true, render: nameCell },
    { key: 'kind', label: 'Official implementation', mono: true, muted: true },
    { key: 'endpoint', label: 'Endpoint', mono: true, muted: true },
    { key: 'version', label: 'Version', mono: true, muted: true },
    { key: 'status', label: 'State', width: '110px', render: statusCell }
  ];

  function toneFor(b: BridgeItem): Tone | undefined {
    if (!b.enabled) return undefined;
    if (b.status === 'online') return 'success';
    if (b.status === 'degraded' || b.status === 'pairing') return 'warning';
    return 'danger';
  }

  function openPair(b: BridgeItem): void {
    activeBridge = b;
    pairCode = '';
    pairResult = null;
    pairError = null;
    pairOpen = true;
  }

  async function submitPair(): Promise<void> {
    if (!activeBridge) return;
    pairing = true;
    pairError = null;
    pairResult = null;
    try {
      const res = await startPairing(activeBridge.id, pairCode);
      pairResult = res.pairing.message;
    } catch (err) {
      pairError = err instanceof Error ? err.message : 'Could not start pairing.';
    } finally {
      pairing = false;
    }
  }
</script>

{#snippet nameCell(row: BridgeRow)}
  <span class="u-name">{row.name}</span>
{/snippet}

{#snippet statusCell(row: BridgeRow)}
  <Status tone={toneFor(row)}>
    {row.enabled ? row.status : 'Disabled'}
  </Status>
{/snippet}

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Protocols' }]}
    title="Official protocol bridges"
    description="Homemanager connects directly to upstream official protocol servers via WebSocket RPC, MQTT, and ESPHome Native TCP."
    meta={[
      { value: bridges.filter((b) => b.enabled).length, label: 'enabled' },
      {
        value: bridges.filter((b) => b.status === 'online').length,
        label: 'online',
        tone: 'success'
      }
    ]}
  >
    {#snippet actions()}
      <Button icon="refresh" onclick={() => void refreshAll()}>Refresh</Button>
    {/snippet}
  </PageHeader>

  <div class="u-main-body">
    <Table {columns} rows={bridges as BridgeRow[]} onrowclick={openPair}>
      {#snippet rowActions(row)}
        <Button size="sm" variant="ghost" onclick={() => openPair(row)}>Pair</Button>
      {/snippet}
    </Table>
  </div>

  <Dialog
    open={pairOpen}
    title={`Pair via ${activeBridge?.name || 'bridge'}`}
    description={activeBridge?.detail}
    onclose={() => (pairOpen = false)}
  >
    <div style="display: flex; flex-direction: column; gap: 12px">
      {#if activeBridge?.id === 'matter' || activeBridge?.id === 'esphome'}
        <Input
          bind:value={pairCode}
          label={activeBridge.id === 'matter' ? 'Matter setup code or QR payload' : 'ESPHome host IP'}
          placeholder={activeBridge.id === 'matter' ? 'MT:Y.K9042C00KA0648G00' : '10.10.20.51'}
          mono
        />
      {:else}
        <p class="u-page-desc" style="margin: 0">
          Opens join/inclusion mode on the official {activeBridge?.kind} server for 120 seconds.
        </p>
      {/if}

      {#if pairError}
        <Callout tone="danger" word="Blocked">{pairError}</Callout>
      {:else if pairResult}
        <Callout tone="success" word="Ready">{pairResult}</Callout>
      {/if}
    </div>

    {#snippet footer()}
      <Button variant="ghost" onclick={() => (pairOpen = false)}>Close</Button>
      <Button variant="primary" loading={pairing} onclick={submitPair}>
        Start pairing
      </Button>
    {/snippet}
  </Dialog>
</div>
