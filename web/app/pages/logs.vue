<script setup lang="ts">
const { logs } = useHomemanager()
</script>

<template>
  <div class="u-main-col">
    <KPageHeader
      :breadcrumbs="[{ label: 'System' }]"
      title="Event logs"
      description="Live stream from the Rust EventBus, protocol bridges, and YAML automation engine."
    />
    <div class="u-main-body">
      <KLogView :lines="logs" :height="540" />
    </div>
  </div>
</template>
