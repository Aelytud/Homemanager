<script lang="ts">
  import { AccessManager, PageHeader, PageLayout } from '@aelytud/kronos-ui';
  import { api } from '$lib/api/client.js';
  import { session } from '$lib/state/session.svelte.js';
</script>

<PageLayout>
  {#snippet header()}
    <PageHeader
      breadcrumbs={[{ label: 'System' }]}
      title="Access & groups"
      description="Map Authentik groups to Homemanager permissions."
    />
  {/snippet}

  <AccessManager {api} canManage={session.canManageAccess} />
</PageLayout>
