<script lang="ts">
  import {
    Badge,
    Button,
    EnergyFlowDiagram,
    EntityTile,
    KpiStrip,
    PageHeader,
    ThermostatDial,
    Timeline,
    WidgetGrid,
    pushToast,
    type IconName,
    type KpiItem,
    type RailIconName,
    type WidgetCatalogEntry,
    type WidgetInstance,
    type WidgetSpan
  } from '@aelytud/kronos-ui';
  import { session } from '$lib/state/session.svelte.js';
  import {
    activateScene,
    getAutomations,
    getDashboard,
    getEnergy,
    getEntities,
    getOverview,
    getScenes,
    resetHomeDashboard,
    saveHomeDashboard,
    sendCommand
  } from '$lib/state/home.svelte.js';
  import {
    entityHue,
    sceneHue,
    toTimelineItems,
    type DashboardWidgetDto,
    type EntityItem
  } from '$lib/types/homemanager.js';

  const WIDGET_CATALOG: WidgetCatalogEntry[] = [
    {
      type: 'energy_flow',
      label: 'Solar & Energy Flow',
      description: 'Live solar generation, battery charge/discharge, grid tie, and home load.',
      defaultSpan: 1,
      icon: 'sun'
    },
    {
      type: 'summary_metrics',
      label: 'Home Summary',
      description: 'Live household watts, solar output, active lights, and online devices.',
      defaultSpan: 1,
      icon: 'activity'
    },
    {
      type: 'quick_scenes',
      label: 'Quick Scenes',
      description: 'One-click scene triggers for Evening warm, Focus office, Night standby.',
      defaultSpan: 1,
      icon: 'zap'
    },
    {
      type: 'favorite_controls',
      label: 'Lights & Switches',
      description: 'Interactive room toggles and dimmers with live WebSocket state.',
      defaultSpan: 2,
      icon: 'lightbulb'
    },
    {
      type: 'climate_dial',
      label: 'Office Climate',
      description: 'Interactive thermostat target dial with live room temperature.',
      defaultSpan: 1,
      icon: 'thermometer'
    },
    {
      type: 'active_sensors',
      label: 'Environment Sensors',
      description: 'Temperature, CO2, illuminance, battery state of charge, and rack power.',
      defaultSpan: 1,
      icon: 'gauge'
    },
    {
      type: 'recent_activity',
      label: 'Recent Activity',
      description: 'Timeline of device switches, scene runs, and automation executions.',
      defaultSpan: 1,
      icon: 'clock'
    }
  ];

  function toUiSpan(span: number): WidgetSpan {
    if (span >= 12) return 'full';
    if (span >= 7) return 2;
    return 1;
  }

  function toDtoSpan(span: WidgetSpan | undefined): number {
    if (span === 'full') return 12;
    if (span === 2) return 8;
    return 4;
  }

  function fromDto(w: DashboardWidgetDto): WidgetInstance {
    return {
      id: w.id,
      type: w.kind,
      title: w.title,
      span: toUiSpan(w.span),
      config: w.config
    };
  }

  function toDto(w: WidgetInstance): DashboardWidgetDto {
    return {
      id: w.id,
      kind: w.type,
      title: w.title ?? WIDGET_CATALOG.find((c) => c.type === w.type)?.label ?? w.type,
      span: toDtoSpan(w.span),
      config: w.config ?? {}
    };
  }

  const overview = $derived(getOverview());
  const energy = $derived(getEnergy());
  const entities = $derived(getEntities());
  const scenes = $derived(getScenes());
  const automations = $derived(getAutomations());
  const serverDash = $derived(getDashboard());

  let widgets = $state<WidgetInstance[]>([]);
  let editing = $state(false);
  let saving = $state(false);
  let syncedAt = $state<string | null>(null);

  $effect(() => {
    if (serverDash && serverDash.updatedAt !== syncedAt && !editing) {
      widgets = serverDash.widgets.map(fromDto);
      syncedAt = serverDash.updatedAt;
    }
  });

  const canControl = $derived(session.can('devices.control'));
  const canTrigger = $derived(session.can('automations.trigger'));
  const canEditDash = $derived(session.can('home.dashboard.edit'));

  const controlEntities = $derived(
    entities.filter((e) =>
      ['light', 'switch', 'fan', 'cover', 'lock'].includes(e.domain)
    )
  );
  const sensorEntities = $derived(
    entities.filter((e) => ['sensor', 'binary_sensor', 'power'].includes(e.domain)).slice(0, 6)
  );
  const climateEntity = $derived(
    entities.find((e) => e.domain === 'climate') ?? null
  );
  const climateCurrentTemp = $derived(
    entities.find((e) => e.id === 'sensor.office_temperature')?.numericValue ?? null
  );

  const summaryKpis = $derived<KpiItem[]>([
    {
      label: 'Home load',
      value: Math.round(energy?.flow.homeW ?? overview?.telemetry.currentPowerW ?? 0),
      unit: 'W'
    },
    {
      label: 'Solar output',
      value: Math.round(energy?.flow.solarW ?? 0),
      unit: 'W'
    },
    {
      label: 'Solar today',
      value: (energy?.totals.solarKwh ?? 0).toFixed(1),
      unit: 'kWh'
    },
    {
      label: 'Online devices',
      value: `${overview?.summary.onlineDevices ?? 0}/${overview?.summary.devices ?? 0}`
    }
  ]);

  function entityIcon(e: EntityItem): IconName | RailIconName {
    switch (e.domain) {
      case 'light':
        return 'lightbulb';
      case 'switch':
        return 'plug';
      case 'fan':
        return 'fan';
      case 'cover':
        return 'blinds';
      case 'lock':
        return e.state === 'locked' ? 'lock' : 'unlock';
      case 'power':
        return 'zap';
      case 'climate':
        return 'thermometer';
      default:
        return 'gauge';
    }
  }

  function isEntityOn(e: EntityItem): boolean {
    if (e.domain === 'lock') return e.state === 'locked';
    if (e.domain === 'cover') return e.state === 'open';
    return e.state === 'on';
  }

  async function toggleEntity(e: EntityItem, next: boolean): Promise<void> {
    if (!canControl) return;
    if (e.domain === 'lock') {
      await sendCommand(e.id, next ? 'lock' : 'unlock');
    } else if (e.domain === 'cover') {
      await sendCommand(e.id, 'set_position', { position: next ? 100 : 0 });
    } else {
      await sendCommand(e.id, next ? 'turn_on' : 'turn_off');
    }
  }

  async function handleSave(list: WidgetInstance[]): Promise<void> {
    saving = true;
    try {
      const saved = await saveHomeDashboard(list.map(toDto));
      syncedAt = saved.updatedAt;
      editing = false;
      pushToast({ title: 'Home layout saved', tone: 'success' });
    } finally {
      saving = false;
    }
  }

  async function handleReset(): Promise<void> {
    saving = true;
    try {
      const reset = await resetHomeDashboard();
      widgets = reset.widgets.map(fromDto);
      syncedAt = reset.updatedAt;
      editing = false;
      pushToast({ title: 'Restored default Home layout', tone: 'info' });
    } finally {
      saving = false;
    }
  }
</script>

<div class="u-main-col">
  <PageHeader
    breadcrumbs={[{ label: 'Overview' }]}
    title="Home"
    description="Customize your personal dashboard widgets and control active rooms at a glance."
    meta={[
      { value: `${overview?.summary.onlineDevices ?? 0}/${overview?.summary.devices ?? 0}`, label: 'devices' },
      { value: automations.length, label: 'automations' },
      { value: Math.round(energy?.flow.solarW ?? 0), label: 'solar W' }
    ]}
  >
    {#snippet actions()}
      {#if session.can('energy.read')}
        <Button variant="ghost" size="sm" icon="sun" href="/energy">Energy details</Button>
      {/if}
    {/snippet}
  </PageHeader>

  <div class="u-main-body" style="padding: 0 var(--space-6) var(--space-8)">
    <WidgetGrid
      bind:widgets
      catalog={WIDGET_CATALOG}
      editable={canEditDash}
      bind:editing
      {saving}
      onsave={handleSave}
      onreset={handleReset}
    >
      {#snippet renderWidget(widget)}
        {#if widget.type === 'energy_flow'}
          <EnergyFlowDiagram
            compact
            solarW={energy?.flow.solarW ?? 0}
            homeW={energy?.flow.homeW ?? 0}
            gridImportW={energy?.flow.gridImportW ?? 0}
            gridExportW={energy?.flow.gridExportW ?? 0}
            batteryChargeW={energy?.flow.batteryChargeW ?? 0}
            batteryDischargeW={energy?.flow.batteryDischargeW ?? 0}
            batterySocPct={energy?.flow.batterySocPct ?? null}
            hasBattery={energy?.flow.hasBattery ?? true}
          />
        {:else if widget.type === 'summary_metrics'}
          <KpiStrip items={summaryKpis} />
        {:else if widget.type === 'quick_scenes'}
          <div class="h-scene-tiles">
            {#each scenes as scene (scene.id)}
              <EntityTile
                name={scene.name}
                icon="zap"
                kind="action"
                hue={sceneHue(scene.id)}
                state={`${scene.entities.length} target${scene.entities.length === 1 ? '' : 's'}`}
                unavailable={!canTrigger}
                onaction={() => void activateScene(scene.id)}
              />
            {/each}
            {#if scenes.length === 0}
              <Badge tone="neutral">No scenes configured</Badge>
            {/if}
          </div>
        {:else if widget.type === 'favorite_controls'}
          <div class="h-room-grid">
            {#each controlEntities as entity (entity.id)}
              <EntityTile
                name={entity.name}
                icon={entityIcon(entity)}
                kind={entity.capabilities.includes('brightness') ? 'dimmer' : 'toggle'}
                hue={entityHue(entity)}
                on={isEntityOn(entity)}
                level={entity.numericValue ?? 0}
                state={entity.state}
                area={entity.areaId ?? undefined}
                unavailable={!canControl}
                ontoggle={(next) => void toggleEntity(entity, next)}
                onlevel={(lvl) =>
                  void (canControl && sendCommand(entity.id, 'set_brightness', { brightness: lvl }))}
              />
            {/each}
          </div>
        {:else if widget.type === 'climate_dial'}
          {#if climateEntity}
            <div style="display: flex; justify-content: center; padding: var(--space-2) 0">
              <ThermostatDial
                target={climateEntity.numericValue ?? 21}
                current={climateCurrentTemp}
                mode={climateEntity.state === 'cool' ? 'cool' : 'heat'}
                action={climateEntity.state}
                unit="°C"
                onchange={(t) =>
                  void (canControl && sendCommand(climateEntity.id, 'set_temperature', { temperature: t }))}
              />
            </div>
          {:else}
            <Badge tone="neutral">No thermostat entity found</Badge>
          {/if}
        {:else if widget.type === 'active_sensors'}
          <div class="h-control-stack">
            {#each sensorEntities as sensor (sensor.id)}
              <div style="display: flex; align-items: center; justify-content: space-between; gap: var(--space-2)">
                <span style="font-size: 13px; color: var(--ink-muted)">{sensor.name}</span>
                <span class="u-num" style="font-size: 13px; font-weight: 500">
                  {sensor.state}{sensor.unit ? ` ${sensor.unit}` : ''}
                </span>
              </div>
            {/each}
          </div>
        {:else if widget.type === 'recent_activity'}
          <Timeline items={toTimelineItems((overview?.timeline ?? []).slice(0, 6))} dense />
        {/if}
      {/snippet}
    </WidgetGrid>
  </div>
</div>
