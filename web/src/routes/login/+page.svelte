<script lang="ts">
  import { LoginPage } from '@aelytud/kronos-ui';
  import { session } from '$lib/state/session.svelte.js';
</script>

<LoginPage {session} appName="Homemanager" logo="/logo.svg" art="waves" tagline="Lights, climate and power at home." />