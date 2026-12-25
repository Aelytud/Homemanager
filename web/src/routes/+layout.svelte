<script lang="ts">
  import {
    Button,
    Callout,
    EmptyState,
    KronosShell,
    PageLayout,
    Skeleton,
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
  import { alertsOf } from '$lib/alerts.js';
  import { api } from '$lib/api/client.js';
  import { connectionProblem, integrationName } from '$lib/connection.svelte.js';
  import { formatRunDetail, formatRunStatus, isRunError } from '$lib/entity.js';
  import { discovery } from '$lib/state/discovery.svelte.js';
  import { session } from '$lib/state/session.svelte.js';
  import {
    connectWs,
    disconnectWs,
    getBridges,
    getDevices,
    getEntities,
    getOverview,
    getPhase,
    getProblem,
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

  // What was read or closed stays that way after a reload.
  const stored = (key: string): Set<string> => {
    try {
      const v: unknown = JSON.parse(localStorage.getItem(key) ?? '[]');
      return new Set(Array.isArray(v) ? v.filter((x) => typeof x === 'string') : []);
    } catch {
      return new Set();
    }
  };
  const READ = 'homemanager:notifications:read';
  const CLOSED = 'homemanager:notifications:closed';
  let readIds = $state<Set<string>>(stored(READ));
  let dismissedIds = $state<Set<string>>(stored(CLOSED));
  $effect(() => {
    try {
      localStorage.setItem(READ, JSON.stringify([...readIds].slice(-300)));
      localStorage.setItem(CLOSED, JSON.stringify([...dismissedIds].slice(-300)));
    } catch {
      // Private mode: kept until the page is closed.
    }
  });

  const notifications = $derived.by<NotificationItem[]>(() => {
    const items: NotificationItem[] = [];
    for (const b of getBridges()) {
      if (b.enabled && (b.status === 'offline' || b.status === 'degraded')) {
        items.push({
          id: `bridge:${b.id}:${b.failingSince ?? ''}`,
          title: `${integrationName(b.id)} does not connect`,
          detail: connectionProblem(b),
          time: Date.parse(b.failingSince ?? b.lastUpdated) || Date.now(),
          tone: b.status === 'offline' ? 'danger' : 'warning',
          href: '/integrations'
        });
      }
    }
    if (session.can('bridges.manage')) {
      const found = discovery.items;
      if (found.length) {
        items.push({
          id: `found:${found.map((f) => f.id).sort().join()}`,
          title: found.length === 1 ? `Found: ${found[0]!.name}` : `Found ${found.length} things to connect`,
          detail: found.length === 1 ? found[0]!.detail : [...new Set(found.map((f) => f.name))].slice(0, 3).join(', ') + (found.length > 3 ? ' and more' : ''),
          time: Math.max(...found.map((f) => Date.parse(f.firstSeen) || 0)),
          tone: 'info',
          href: '/devices'
        });
      }
    }
    if (session.can('devices.manage')) {
      const fresh = getDevices().filter((d) => d.metadata.is_new === true);
      if (fresh.length) {
        items.push({
          // A new id when one more joins, so it is shown again.
          id: `new:${fresh.map((d) => d.id).sort().join().slice(0, 40)}:${fresh.length}`,
          title: fresh.length === 1 ? `New device: ${fresh[0]!.name}` : `${fresh.length} new devices`,
          detail: 'Check the name and choose a room.',
          time: Math.max(...fresh.map((d) => Date.parse(d.lastSeen) || 0)),
          tone: 'info',
          href: '/devices'
        });
      }
    }
    for (const d of getDevices()) {
      if (d.status === 'offline' || d.status === 'degraded') {
        items.push({
          id: `device:${d.id}`,
          title: d.status === 'offline' ? `${d.name} does not answer` : `${d.name} has a bad connection`,
          time: Date.parse(d.lastSeen) || Date.now(),
          tone: d.status === 'offline' ? 'danger' : 'warning',
          href: `/devices?device=${encodeURIComponent(d.id)}`
        });
      }
      if (typeof d.batteryPct === 'number' && d.batteryPct < 15) {
        items.push({
          id: `battery:${d.id}`,
          title: `Battery low: ${d.name}`,
          detail: `${d.batteryPct} % left`,
          time: Date.parse(d.lastSeen) || Date.now(),
          tone: 'warning',
          href: `/devices?device=${encodeURIComponent(d.id)}`
        });
      }
    }
    for (const a of alertsOf(getEntities())) {
      // Batteries are named above, by device.
      if (a.icon === 'battery') continue;
      items.push({
        id: `entity:${a.entity.id}:${a.urgent ? a.entity.lastChanged : ''}`,
        title: a.text,
        detail: a.detail,
        time: Date.parse(a.entity.lastChanged) || Date.now(),
        tone: a.urgent ? 'danger' : 'warning',
        href: `/devices?device=${encodeURIComponent(a.entity.deviceId)}`
      });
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

  /** The server did not answer at all; tried again every few seconds. */
  let unreachable = $state(false);
  let again: ReturnType<typeof setTimeout> | undefined;

  async function start(): Promise<void> {
    clearTimeout(again);
    let user = session.user;
    try {
      // +layout.ts normally resolves the session before this component mounts.
      user ??= await session.load();
      unreachable = false;
    } catch {
      unreachable = true;
      again = setTimeout(() => void start(), 4000);
      return;
    }
    if (!user) {
      if (!isLogin) void goto(`/login?return_to=${encodeURIComponent(page.url.pathname + page.url.search)}`);
      return;
    }
    void api.get<InstanceInfo>('/api/v1/instance').then((r) => (instance = r), () => undefined);
    void refreshAll();
    connectWs();
  }
  $effect(() => {
    if (isLogin) return;
    untrack(() => void start());
    return () => {
      clearTimeout(again);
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

{#snippet waiting(title: string, text: string)}
  <EmptyState {title} description={text}>
    {#snippet action()}<Button variant="secondary" onclick={() => void start()}>Try again</Button>{/snippet}
  </EmptyState>
{/snippet}

{#if unreachable && !isLogin}
  <main class="la-out">{@render waiting('Homemanager does not answer', 'The server may be restarting. This page tries again by itself.')}</main>
{:else if isLogin || isDisplay}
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
    {:else if getPhase() === 'failed'}
      <PageLayout>{@render waiting('Your devices could not be loaded', getProblem())}</PageLayout>
    {:else if getPhase() === 'loading' && page.url.pathname !== '/'}
      <PageLayout><div class="la-wait" aria-busy="true" aria-label="Loading"><Skeleton shape="block" height="32px" width="240px" /><Skeleton shape="block" height="40px" /><Skeleton shape="block" height="280px" /></div></PageLayout>
    {:else}
      {@render children()}
    {/if}
  </KronosShell>
{/if}

{#if isLogin || isDisplay}<ToastViewport />{/if}

<style>
  .la-out { min-height: 100dvh; display: grid; place-content: center; padding: var(--space-6); }
  .la-wait { display: flex; flex-direction: column; gap: var(--space-6); animation: la-in 200ms 150ms both; }
  @keyframes la-in { from { opacity: 0; } }
</style>
