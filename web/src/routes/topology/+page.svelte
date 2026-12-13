<script lang="ts">
  import {
    Badge,
    Inspector,
    PageHeader,
    Status,
    Topology,
    TopologyNode
  } from '@aelytud/kronos-ui';
  import { getTopology } from '$lib/state/home.svelte.js';
  import { protocolTone, toTopoLink, toTopoNodeKind } from '$lib/types/homemanager.js';

  let selectedNodeId = $state<string | null>(null);

  const topology = $derived(getTopology());

  $effect(() => {
    if (!selectedNodeId && topology.nodes[0]) {
      selectedNodeId = topology.nodes[0].id;
    }
  });

  const selectedNode = $derived(
    topology.nodes.find((n) => n.id === selectedNodeId) || topology.nodes[0] || null
  );

  const topoLinks = $derived(topology.links.map(toTopoLink));

  const nodeLinks = $derived.by(() => {
    if (!selectedNode) return [];
    const id = selectedNode.id;
    return topology.links.filter((l) => l.from === id || l.to === id);
  });
</script>

<div style="display: flex; flex: 1; min-width: 0; min-height: 0">
  <div class="u-main-col">
    <PageHeader
      breadcrumbs={[{ label: 'Mesh' }]}
      title="Protocol topology"
      meta={[
        { value: topology.nodes.length, label: 'nodes' },
        { value: topology.links.length, label: 'links' },
        { value: topology.zones.length, label: 'fabrics' }
      ]}
    />
    <div class="h-topo-wrap">
      <Topology
        links={topoLinks}
        zones={topology.zones}
        activeNodeId={selectedNode?.id ?? null}
      >
        {#each topology.nodes as node (node.id)}
          <TopologyNode
            x={node.x}
            y={node.y}
            id={node.id}
            name={node.name}
            kind={toTopoNodeKind(node.kind)}
            kindLabel={node.kindLabel}
            addr={node.addr}
            status={node.status ?? undefined}
            details={[
              { label: 'facts', value: node.facts },
              ...node.meters.map((m) => ({ label: m.label, value: `${m.value} %`, meter: m.value }))
            ]}
            selected={selectedNode?.id === node.id}
            onclick={() => {
              selectedNodeId = node.id;
            }}
          />
        {/each}
      </Topology>
    </div>
  </div>

  {#if selectedNode}
    <Inspector
      title={selectedNode.name}
      subtitle={`${selectedNode.kindLabel} · ${selectedNode.addr}`}
    >
      {#snippet status()}
        {#if selectedNode.status}
          <Status tone={selectedNode.status.tone}>{selectedNode.status.label}</Status>
        {/if}
      {/snippet}

      <section class="u-section">
        <div class="u-section-head">
          <h3 class="u-section-title">Node</h3>
        </div>
        <dl class="u-kv">
          <dt>Protocol</dt>
          <dd><Badge tone={protocolTone(selectedNode.protocol)} dot>{selectedNode.protocol}</Badge></dd>
          <dt>Facts</dt>
          <dd>{selectedNode.facts}</dd>
        </dl>
      </section>

      <section class="u-section">
        <div class="u-section-head">
          <h3 class="u-section-title">Links</h3>
        </div>
        <dl class="u-kv">
          {#each nodeLinks as l, i (i)}
            <dt>{l.from === selectedNode.id ? l.to : l.from}</dt>
            <dd class="is-mono">{l.rate}</dd>
          {/each}
        </dl>
      </section>
    </Inspector>
  {/if}
</div>
