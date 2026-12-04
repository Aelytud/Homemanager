<script setup lang="ts">
import type { ApiTokenItem } from '~/composables/useAuth'

const { user, listTokens, createToken, deleteToken, logout } = useAuth()
const { overview } = useHomemanager()
const router = useRouter()

const tokens = ref<ApiTokenItem[]>([])
const newTokenName = ref('')
const revealedToken = ref<string | null>(null)
const oidcEnabled = ref(false)
const oidcProvider = ref('authentik')

onMounted(async () => {
  try {
    tokens.value = await listTokens()
    const oidc = await $fetch<{ enabled: boolean; provider_name: string }>('/api/v1/auth/oidc/config')
    oidcEnabled.value = oidc.enabled
    oidcProvider.value = oidc.provider_name || 'authentik'
  } catch {
    // ignore
  }
})

async function handleCreateToken() {
  if (!newTokenName.value.trim()) return
  const res = await createToken(newTokenName.value.trim())
  revealedToken.value = res.token
  newTokenName.value = ''
  tokens.value = [res.record, ...tokens.value]
}

async function handleDeleteToken(id: string) {
  await deleteToken(id)
  tokens.value = tokens.value.filter(t => t.id !== id)
}

async function handleLogout() {
  await logout()
  await router.push('/login')
}
</script>

<template>
  <div class="u-main-col">
    <KPageHeader
      :breadcrumbs="[{ label: 'System' }]"
      title="Settings"
      description="Appearance, storage backend, API tokens, and OIDC identity."
    />

    <div class="h-settings-body">
      <section class="h-settings-row">
        <div>
          <h2 class="u-section-title">Appearance</h2>
          <p class="u-page-desc">Six Kronos themes stored locally across views.</p>
        </div>
        <div style="max-width: 640px">
          <KThemePicker />
        </div>
      </section>

      <section class="h-settings-row">
        <div>
          <h2 class="u-section-title">Storage & Identity</h2>
          <p class="u-page-desc">Active database backend and OIDC/authentik status.</p>
        </div>
        <div class="h-settings-fields">
          <dl class="u-kv">
            <dt>Signed in as</dt>
            <dd class="is-mono">{{ user?.username || 'admin' }}</dd>
            <dt>Storage backend</dt>
            <dd class="is-mono">{{ overview?.summary.storage || 'memory' }}</dd>
            <dt>OIDC / {{ oidcProvider }}</dt>
            <dd>{{ oidcEnabled ? 'Enabled' : 'Disabled in homemanager.yaml' }}</dd>
          </dl>
        </div>
      </section>

      <section class="h-settings-row">
        <div>
          <h2 class="u-section-title">API tokens</h2>
          <p class="u-page-desc">Long-lived Bearer tokens for scripts and integrations.</p>
        </div>
        <div class="h-settings-fields">
          <div style="display: flex; gap: 8px; align-items: flex-end">
            <div style="flex: 1">
              <KInput v-model="newTokenName" label="Token name" placeholder="cli-automation" />
            </div>
            <KButton variant="primary" @click="handleCreateToken">Create token</KButton>
          </div>
          <div v-if="revealedToken" class="u-callout">
            <span class="u-callout-word"><KStatus tone="success">Created</KStatus></span>
            <span class="u-callout-text u-mono">{{ revealedToken }}</span>
          </div>
          <div v-for="t in tokens" :key="t.id" class="u-card">
            <div class="u-card-row">
              <div>
                <div class="u-card-title">{{ t.name }}</div>
                <div class="u-card-desc u-mono">{{ t.token_prefix }}…</div>
              </div>
              <KButton size="sm" variant="danger" @click="handleDeleteToken(t.id)">Revoke</KButton>
            </div>
          </div>
        </div>
      </section>
    </div>

    <div class="h-settings-foot">
      <KButton variant="danger" @click="handleLogout">Sign out</KButton>
    </div>
  </div>
</template>
