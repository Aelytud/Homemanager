<script lang="ts">
  import '../app.css';
  import type { Snippet } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    KronosShell,
    ToastViewport,
    UserRow,
    initKronosTheme,
    registerHotkey,
    type AelytudAppEntry,
    type AelytudPrincipal,
    type CommandGroup,
    type NavGroupDef,
    type StatusLineSegment
  } from '@aelytud/kronos-ui';
  import {
    activateScene,
    connectWs,
    fetchMe,
    getAutomations,
    getBridges,
    getDevices,
    getEntities,
    getOverview,
    getScenes,
    getUser,
    isAuthChecked,
    isWsConnected,
    logoutUser,
    refreshAll
  } from '$lib/state/home.svelte.js';

  interface Props {
    children: Snippet;
  }

  let { children }: Props = $props();

  let clock = $state('');
  let bootstrapped = $state(false);

  function updateClock(): void {
    const d = new Date();
    clock = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  }

  $effect(() => {
    initKronosTheme();
    updateClock();
    const timer = setInterval(updateClock, 15000);
    return () => clearInterval(timer);
  });

  const currentPath = $derived(page.url.pathname);
  const isLogin = $derived(currentPath === '/login');

  $effect(() => {
    if (isLogin) return;
    if (bootstrapped && getUser()) return;
    bootstrapped = true;

    void (async () => {
      const me = await fetchMe();
      if (!me) {
        await goto('/login', { replaceState: true });
        return;
      }
      await refreshAll();
      connectWs();
    })();
  });

  $effect(() => {
    if (isLogin) return;
    const unsubs = [
      registerHotkey('g o', () => void goto('/'), { label: 'Overview', group: 'Navigation' }),
      registerHotkey('g d', () => void goto('/devices'), {
        label: 'Devices & entities',
        group: 'Navigation'
      }),
      registerHotkey('g a', () => void goto('/automations'), {
        label: 'Automations & YAML',
        group: 'Navigation'
      }),
      registerHotkey('g t', () => void goto('/topology'), {
        label: 'Mesh topology',
        group: 'Navigation'
      }),
      registerHotkey('g b', () => void goto('/bridges'), {
        label: 'Protocol bridges',
        group: 'Navigation'
      }),
      registerHotkey('g l', () => void goto('/logs'), {
        label: 'Event logs',
        group: 'Navigation'
      }),
      registerHotkey('g s', () => void goto('/settings'), {
        label: 'Settings',
        group: 'Navigation'
      })
    ];
    return () => {
      for (const off of unsubs) off();
    };
  });

  const user = $derived(getUser());
  const checked = $derived(isAuthChecked());
  const overview = $derived(getOverview());
  const devices = $derived(getDevices());
  const entities = $derived(getEntities());
  const bridges = $derived(getBridges());
  const automations = $derived(getAutomations());
  const scenes = $derived(getScenes());
  const wsConnected = $derived(isWsConnected());

  const activeBridgeAlert = $derived(
    bridges.some((b) => b.enabled && b.status === 'degraded')
  );
  const degradedCount = $derived(overview?.summary.degraded || 0);

  const apps = $derived<AelytudAppEntry[]>([
    { id: 'autoland', name: 'Autoland', href: '#autoland', icon: 'home', description: 'Portal' },
    { id: 'keto', name: 'Keto', href: '#keto', icon: 'terminal', description: 'Workspaces' },
    { id: 'halcyon', name: 'Halcyon', href: '#halcyon', icon: 'server', description: 'Game panel' },
    {
      id: 'homemanager',
      name: 'Homemanager',
      href: '/',
      icon: 'activity',
      description: 'Smart home',
      alert: degradedCount > 0 || activeBridgeAlert
    }
  ]);

  const shellPrincipal = $derived<AelytudPrincipal | null>(
    user
      ? {
          uid: user.id,
          username: user.display_name || user.username,
          email: user.email ?? `${entities.length} entities`,
          groups: [user.role],
          isAdmin: user.role === 'admin'
        }
      : null
  );

  const navGroups = $derived<NavGroupDef[]>([
    {
      items: [
        {
          label: 'Command menu',
          shortcut: 'mod+k',
          onClick: () => window.dispatchEvent(new Event('kronos:command'))
        },
        {
          label: 'Overview',
          href: '/',
          active: currentPath === '/',
          shortcut: 'g o'
        },
        {
          label: 'Devices',
          href: '/devices',
          active: currentPath === '/devices',
          count: overview?.summary.devices ?? devices.length,
          shortcut: 'g d'
        },
        {
          label: 'Automations',
          href: '/automations',
          active: currentPath === '/automations',
          count: overview?.summary.automations ?? automations.length,
          shortcut: 'g a'
        }
      ]
    },
    {
      title: 'Protocols',
      items: [
        {
          label: 'Matter · Zigbee · Z-Wave',
          href: '/bridges',
          active: currentPath === '/bridges',
          shortcut: 'g b'
        },
        {
          label: 'Mesh topology',
          href: '/topology',
          active: currentPath === '/topology',
          shortcut: 'g t'
        },
        {
          label: 'Event logs',
          href: '/logs',
          active: currentPath === '/logs',
          shortcut: 'g l'
        }
      ]
    }
  ]);

  const statusLeft = $derived<StatusLineSegment[]>([
    { text: '1:overview', href: '/', active: currentPath === '/' },
    { text: '2:devices', href: '/devices', active: currentPath === '/devices' },
    { text: '3:automations', href: '/automations', active: currentPath === '/automations' },
    { text: '4:topology', href: '/topology', active: currentPath === '/topology' },
    { text: '5:bridges', href: '/bridges', active: currentPath === '/bridges' },
    { text: '6:logs', href: '/logs', active: currentPath === '/logs' }
  ]);

  const statusRight = $derived.by<StatusLineSegment[]>(() => {
    const segs: StatusLineSegment[] = [];
    if (degradedCount > 0) {
      segs.push({ text: `${degradedCount} degraded`, tone: 'warning' });
    }
    const power = overview?.telemetry.current_power_w;
    if (power != null) {
      segs.push({ text: `${Math.round(power)} W` });
    }
    segs.push({
      text: wsConnected ? 'ws live' : 'ws offline',
      tone: wsConnected ? 'success' : 'warning'
    });
    if (clock) {
      segs.push({ text: clock });
    }
    return segs;
  });

  const commandGroups = $derived<CommandGroup[]>([
    {
      title: 'Go to',
      items: [
        { label: 'Overview', shortcut: 'g o', onRun: () => void goto('/') },
        { label: 'Devices & Entities', shortcut: 'g d', onRun: () => void goto('/devices') },
        { label: 'Automations & YAML', shortcut: 'g a', onRun: () => void goto('/automations') },
        { label: 'Mesh Topology', shortcut: 'g t', onRun: () => void goto('/topology') },
        { label: 'Protocol Bridges', shortcut: 'g b', onRun: () => void goto('/bridges') },
        { label: 'Live Logs', shortcut: 'g l', onRun: () => void goto('/logs') },
        { label: 'Settings & Appearance', shortcut: 'g s', onRun: () => void goto('/settings') }
      ]
    },
    {
      title: 'Scenes',
      items: scenes.map((s) => ({
        label: `Activate ${s.name}`,
        hint: s.description,
        onRun: () => void activateScene(s.id)
      }))
    },
    {
      title: 'System',
      items: [
        { label: 'Refresh telemetry', onRun: () => void refreshAll() },
        {
          label: 'Sign out',
          onRun: async () => {
            await logoutUser();
            await goto('/login');
          }
        }
      ]
    }
  ]);
</script>

{#if isLogin}
  {@render children()}
  <ToastViewport />
{:else}
  <KronosShell
    appId="homemanager"
    appName="homemanager"
    appSub={overview?.summary.storage || 'home'}
    {apps}
    {navGroups}
    {commandGroups}
    principal={shellPrincipal}
    settingsHref="/settings"
    {statusLeft}
    {statusRight}
  >
    {#snippet sidebarFooter()}
      <UserRow
        name={user?.display_name || (checked ? 'Administrator' : 'Loading')}
        email={user?.email || `${entities.length} entities`}
        onclick={() => void goto('/settings')}
      />
    {/snippet}

    {@render children()}
  </KronosShell>
{/if}
