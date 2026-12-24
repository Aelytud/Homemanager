<script lang="ts">
  import {
    Callout,
    EmptyState,
    KronosShell,
    PageLayout,
    ToastViewport,
    keyboardActions, installKeyNav,
    kronosApps,
    pageTransition,
    pushToast,
    type CommandGroup,
    type NavGroupDef,
    type NotificationItem
  } from '@aelytud/kronos-ui';
  import { env as publicEnv } from '$env/dynamic/public';
  import '../app.css';
  import { untrack, type Snippet } from 'svelte';
  import { page } from '$app/state';
  import { goto, onNavigate } from '$app/navigation';
  import { api } from '$lib/api/client.js';
  import { formatRunDetail, formatRunStatus, isRunError } from '$lib/entity.js';
  import { session } from '$lib/state/session.svelte.js';
  import {
    connectWs,
    disconnectWs,
    getBridges,
    getDevices,
    getEntities,
    getOverview,
    getRuns,
    isWsConnected,
    refreshAll
  } from '$lib/state/home.svelte.js';
  import type { InstanceInfo } from '$lib/types/homemanager.js';

  const kronosAppList = kronosApps(publicEnv.PUBLIC_KRONOS_APPS);

  // The live connection is only worth a word when it drops or comes back.
  let wsWasUp = false;
  let wsSeenDown = false;
  $effect(() => {
    const up = wsUp;
    if (wsWasUp && !up) pushToast({ title: 'Connection lost', description: 'Trying to reconnect. Switches may not react until then.', tone: 'warning' });
    else if (!wsWasUp && up && wsSeenDown) pushToast({ title: 'Connected again', tone: 'success' });
    if (!up && wsWasUp) wsSeenDown = true;
    wsWasUp = up;
  });

  let { children }: { children: Snippet } = $props();

  let instance = $state<InstanceInfo>({
    name: 'Homemanager',
    subtitle: 'Smart Home & Energy',
    storage: 'memory'
  });

  const isLogin = $derived(page.url.pathname === '/login');
  // Display mode is a full-screen panel without the shell.
  const isDisplay = $derived(page.url.pathname.startsWith('/display'));
  const overview = $derived(getOverview());
  const wsUp = $derived(isWsConnected());
  const hasAnyPermission = $derived(
    session.isAdmin ||
      session.canAny(
        'home.read',
        'energy.read',
        'devices.read',
        'automations.read',
        'bridges.read',
        'logs.read',
        'tokens.manage',
        'rbac.read',
        'rbac.manage'
      )
  );

  let readIds = $state<Set<string>>(new Set());
  let dismissedIds = $state<Set<string>>(new Set());

  const notifications = $derived.by<NotificationItem[]>(() => {
    const items: NotificationItem[] = [];
    for (const b of getBridges()) {
      if (b.enabled && (b.status === 'offline' || b.status === 'degraded')) {
        items.push({
          id: `bridge:${b.id}`,
          title: `${b.name} ${b.status}`,
          detail: b.detail || undefined,
          time: Date.parse(b.lastUpdated) || Date.now(),
          tone: b.status === 'offline' ? 'danger' : 'warning',
          status: b.status,
          href: '/integrations'
        });
      }
    }
    for (const d of getDevices()) {
      if (d.status === 'offline' || d.status === 'degraded') {
        items.push({
          id: `device:${d.id}`,
          title: `${d.name} is ${d.status}`,
          detail: `${d.protocol} · ${d.model}`,
          time: Date.parse(d.lastSeen) || Date.now(),
          tone: d.status === 'offline' ? 'danger' : 'warning',
          status: d.status,
          href: '/devices'
        });
      }
      if (typeof d.batteryPct === 'number' && d.batteryPct < 15) {
        items.push({
          id: `battery:${d.id}`,
          title: `Battery low: ${d.name}`,
          detail: `${d.batteryPct} % remaining`,
          time: Date.parse(d.lastSeen) || Date.now(),
          tone: 'warning',
          href: '/devices'
        });
      }
    }
    for (const e of getEntities()) {
      const cls = String(e.attributes?.device_class ?? '');
      if (e.domain === 'lock' && e.state !== 'locked') {
        items.push({
          id: `entity:${e.id}`,
          title: `${e.name} is unlocked`,
          time: Date.parse(e.lastChanged) || Date.now(),
          tone: 'warning',
          href: '/devices'
        });
      } else if (e.domain === 'binary_sensor' && cls.includes('door') && e.state === 'on') {
        items.push({
          id: `entity:${e.id}`,
          title: `${e.name} is open`,
          time: Date.parse(e.lastChanged) || Date.now(),
          tone: 'warning',
          href: '/devices'
        });
      } else if (e.unit === 'ppm' && (e.numericValue ?? 0) >= 1000) {
        items.push({
          id: `entity:${e.id}`,
          title: `${e.name} high (${Math.round(e.numericValue ?? 0)} ppm)`,
          detail: 'Open a window to ventilate.',
          time: Date.parse(e.lastChanged) || Date.now(),
          tone: 'warning',
          href: '/devices'
        });
      }
    }
    for (const r of getRuns().filter((run) => isRunError(run.status)).slice(0, 5)) {
      items.push({
        id: `run:${r.id}`,
        title: `Automation "${r.automationName}" ${formatRunStatus(r.status)}`,
        detail: formatRunDetail(r.detail) || undefined,
        time: Date.parse(r.executedAt) || Date.now(),
        tone: r.status === 'cancelled' ? 'warning' : 'danger',
        status: formatRunStatus(r.status),
        href: '/automations'
      });
    }
    return items
      .filter((n) => !dismissedIds.has(n.id))
      .map((n) => ({ ...n, read: readIds.has(n.id) }))
      .sort((a, b) => b.time - a.time);
  });

  $effect(() => {
    if (isLogin) return;
    // +layout.ts normally resolves the session before this component mounts.
    const user = untrack(() => session.user);
    void (user ? Promise.resolve(user) : session.load()).then((p) => {
      if (!p && !isLogin) {
        void goto(`/login?return_to=${encodeURIComponent(page.url.pathname + page.url.search)}`);
        return;
      }
      if (p) {
        void api.get<InstanceInfo>('/api/v1/instance').then((r) => (instance = r));
        void refreshAll();
        connectWs();
      }
    });
    return () => {
      disconnectWs();
    };
  });

  const navGroups = $derived.by<NavGroupDef[]>(() => {
    const p = page.url.pathname;
    const overviewItems = [];
    if (session.can('home.read')) {
      overviewItems.push({ label: 'Home', href: '/', icon: 'home' as const, active: p === '/' });
    }
    if (session.can('energy.read')) {
      overviewItems.push({
        label: 'Solar & energy',
        href: '/energy',
        icon: 'sun' as const,
        active: p.startsWith('/energy')
      });
    }

    const controlItems = [];
    if (session.can('devices.read')) {
      controlItems.push({
        label: 'Devices',
        href: '/devices',
        icon: 'lightbulb' as const,
        count: overview?.summary?.devices,
        active: p.startsWith('/devices') && p !== '/devices/add'
      });
    }
    if (session.can('bridges.manage') && session.can('devices.manage')) {
      controlItems.push({ label: 'Add device', href: '/devices/add', icon: 'plus' as const, active: p === '/devices/add' });
    }
    if (session.can('bridges.read')) {
      controlItems.push({
        label: 'Integrations',
        href: '/integrations',
        icon: 'plug' as const,
        active: p.startsWith('/integrations')
      });
    }
    if (session.can('automations.read')) {
      controlItems.push({
        label: 'Automations',
        href: '/automations',
        icon: 'zap' as const,
        count: overview?.summary?.automations,
        active: p.startsWith('/automations')
      });
    }
    if (session.can('bridges.read')) {
      controlItems.push({
        label: 'Topology',
        href: '/topology',
        icon: 'network' as const,
        active: p.startsWith('/topology')
      });
    }

    const systemItems = [];
    if (session.can('logs.read')) {
      systemItems.push({
        label: 'Event logs',
        href: '/logs',
        icon: 'logs' as const,
        active: p.startsWith('/logs')
      });
    }
    if (session.canViewAccess) {
      systemItems.push({
        label: 'Access & groups',
        href: '/access',
        icon: 'shield' as const,
        active: p.startsWith('/access')
      });
    }
    if (session.can('tokens.manage')) {
      systemItems.push({
        label: 'API tokens',
        href: '/tokens',
        icon: 'key' as const,
        active: p.startsWith('/tokens')
      });
    }
    systemItems.push({
      label: 'Settings',
      href: '/settings',
      icon: 'settings' as const,
      active: p.startsWith('/settings')
    });

    const groups: NavGroupDef[] = [];
    if (overviewItems.length > 0) groups.push({ title: 'Home', items: overviewItems });
    if (controlItems.length > 0) groups.push({ title: 'Automation & devices', items: controlItems });
    if (systemItems.length > 0) groups.push({ title: 'System', items: systemItems });
    return groups;
  });

  const commandGroups = $derived<CommandGroup[]>([
    {
      title: 'Navigate',
      items: navGroups.flatMap((g) =>
        g.items.map((item) => ({
          id: item.href ?? item.label,
          label: item.label,
          onRun: () => {
            if (item.href) void goto(item.href);
          }
        }))
      )
    }
  ]);

  $effect(() => keyboardActions([
    ['F', 'Search topology'],
    ['Y', 'Filter issues'],
    ['X', 'Review device deletion']
  ]));
  $effect(() => installKeyNav({ wasd: true, when: () => !document.activeElement?.closest('iframe, [data-nav=off], .xterm, .cm-editor'), onQuit: () => { const p = location.pathname; if (p.startsWith('/display')) void goto('/'); else if (p !== '/') history.back(); } }));

  // Pages rise in softly instead of popping (kit motion helper).
  onNavigate(pageTransition);
</script>

{#if isLogin || isDisplay}
  {@render children()}
{:else}
  <KronosShell
    appId="homemanager"
    apps={kronosAppList}
    {notifications}
    onNotificationsRead={(ids) => (readIds = new Set([...readIds, ...ids]))}
    onNotificationsUnread={(id) => {
      const next = new Set(readIds);
      next.delete(id);
      readIds = next;
    }}
    onNotificationsDismiss={(ids) => (dismissedIds = new Set([...dismissedIds, ...ids]))}
    appName={instance.name}
    showRail={false}
    {navGroups}
    {commandGroups}
    principal={session.shellPrincipal}
    settingsHref="/settings"
    brandLinks={[
      { label: 'Wall display', icon: 'monitor', href: '/display' }
    ]}
    accessHref={session.canViewAccess ? '/access' : undefined}
    onSignOut={() => {
      disconnectWs();
      void session.logout();
    }}
  >
    {#snippet logo()}<img src="/logo.svg" alt="" width="32" height="32" />{/snippet}

    {#if session.user && !hasAnyPermission}
      <PageLayout variant="settings">
        <Callout tone="warning" word="No permissions assigned">
          Signed in as <strong>{session.user.displayName ?? session.user.username}</strong>
          with Authentik groups:
          <code>{(session.user.groups ?? []).join(', ') || '(none)'}</code>.
          Matching <code>grp-homemanager-*</code> groups are auto-discovered and start with read-only empty permissions until an administrator configures them in Access &amp; groups.
        </Callout>
        <EmptyState
          title="Waiting for access"
          description="Ask a Homemanager administrator to enable permissions for your group."
        />
      </PageLayout>
    {:else}
      {@render children()}
    {/if}
  </KronosShell>
{/if}

{#if isLogin || isDisplay}<ToastViewport />{/if}
