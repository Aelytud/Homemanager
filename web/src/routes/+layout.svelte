<script lang="ts">
  import { installKeyNav } from '@aelytud/kronos-ui';
  import '../app.css';
  import type { Snippet } from 'svelte';
  import { page } from '$app/state';
  import {
    Callout,
    DataSourceBanner,
    EmptyState,
    KronosShell,
    Status,
    ToastViewport,
    type CommandGroup,
    type NavGroupDef
  } from '@aelytud/kronos-ui';
  import { goto } from '$app/navigation';
  import { api } from '$lib/api/client.js';
  import { session } from '$lib/state/session.svelte.js';
  import {
    connectWs,
    disconnectWs,
    getOverview,
    isWsConnected,
    refreshAll
  } from '$lib/state/home.svelte.js';
  import type { InstanceInfo } from '$lib/types/homemanager.js';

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

  $effect(() => {
    void session.load().then((p) => {
      if (!p && !isLogin) {
        void goto(`/login?returnTo=${encodeURIComponent(page.url.pathname + page.url.search)}`);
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
        label: 'Solar & Energy',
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
        count: overview?.summary.devices,
        active: p.startsWith('/devices')
      });
    }
    if (session.can('automations.read')) {
      controlItems.push({
        label: 'Automations',
        href: '/automations',
        icon: 'zap' as const,
        count: overview?.summary.automations,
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
    systemItems.push({
      label: 'Settings',
      href: '/settings',
      icon: 'settings' as const,
      active: p.startsWith('/settings') || p.startsWith('/bridges')
    });

    const groups: NavGroupDef[] = [];
    if (overviewItems.length > 0) groups.push({ title: 'Home', items: overviewItems });
    if (controlItems.length > 0) groups.push({ title: 'Automation & Devices', items: controlItems });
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

  // Arrows or WASD move, E or Enter presses, Q closes or goes back.
  $effect(() => installKeyNav({ onQuit: () => { const p = location.pathname; if (p.startsWith('/display')) void goto('/'); else if (p !== '/') history.back(); } }));
</script>

<!-- TEMPORARY: mock/live data switch for local testing -->
<DataSourceBanner />

{#if isLogin || isDisplay}
  {@render children()}
{:else}
  <KronosShell
    appId="homemanager"
    appName={instance.name}
    appSub={instance.subtitle}
    showRail={false}
    {navGroups}
    {commandGroups}
    principal={session.shellPrincipal}
    settingsHref="/settings"
    accessHref={session.canViewAccess ? '/settings?tab=access' : undefined}
    onSignOut={() => {
      disconnectWs();
      void session.logout();
    }}
  >
    {#snippet logo()}<img src="/logo.svg" alt="" width="24" height="24" />{/snippet}
    {#snippet topbar()}
      <Status tone={wsUp ? 'success' : 'warning'}>
        {wsUp ? 'Live' : 'Reconnecting'}
      </Status>
    {/snippet}

    {#if session.user && !hasAnyPermission}
      <div class="h-settings-body" style="padding-top: var(--space-6)">
        <Callout tone="warning" word="No permissions assigned">
          Signed in as <strong>{session.user.displayName ?? session.user.username}</strong>
          with Authentik groups:
          <code>{(session.user.groups ?? []).join(', ') || '(none)'}</code>.
          Matching <code>grp-homemanager-*</code> groups are auto-discovered and start with read-only empty permissions until an administrator configures them in Settings → Access.
        </Callout>
        <EmptyState
          title="Waiting for access"
          description="Ask a Homemanager administrator to enable permissions for your group."
        />
      </div>
    {:else}
      {@render children()}
    {/if}
  </KronosShell>
{/if}

{#if isLogin || isDisplay}<ToastViewport />{/if}
