<script lang="ts">
  import { goto } from '$app/navigation';

  $effect(() => {
    void goto('/settings?tab=integrations', { replaceState: true });
  });
</script>
