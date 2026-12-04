<script setup lang="ts">
const router = useRouter()
const { login } = useAuth()
const { refreshAll, connectWs } = useHomemanager()

const username = ref('admin')
const password = ref('')
const errorMsg = ref<string | null>(null)
const submitting = ref(false)
const health = ref<{
  instance: string
  storage: string
  auth_mode?: string
  oidc_enabled: boolean
  oidc_provider: string
} | null>(null)
const oidcConfig = ref<{
  mode?: string
  allow_dev_hints?: boolean
  enabled: boolean
  provider_name: string
} | null>(null)

const protocolCapabilities = [
  { protocol: 'Matter', transport: 'matter-server WS RPC', status: 'Supported' },
  { protocol: 'Zigbee', transport: 'Zigbee2MQTT + HA Discovery', status: 'Supported' },
  { protocol: 'Z-Wave', transport: 'zwave-js-server WS', status: 'Experimental' },
  { protocol: 'ESPHome', transport: 'Native Noise/Plaintext TCP', status: 'Experimental' }
]

onMounted(async () => {
  const [h, o] = await Promise.allSettled([
    $fetch<typeof health.value>('/api/v1/health'),
    $fetch<typeof oidcConfig.value>('/api/v1/auth/oidc/config')
  ])
  if (h.status === 'fulfilled') health.value = h.value
  if (o.status === 'fulfilled') oidcConfig.value = o.value
})

async function onSubmit() {
  errorMsg.value = null
  submitting.value = true
  try {
    await login(username.value, password.value)
    await refreshAll()
    connectWs()
    await router.push('/')
  } catch (err: any) {
    errorMsg.value =
      err?.data?.message || err?.data?.error || 'Wrong username or password. Try again.'
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <div class="h-login-grid">
    <div class="h-login-left">
      <KAsciiField />
      <span class="u-wordmark" style="position: relative; z-index: 1">homemanager</span>

      <div class="h-login-form-wrap" style="position: relative; z-index: 1">
        <form class="h-login-form" @submit.prevent="onSubmit">
          <h1 class="h-login-title">Sign in</h1>
          <KInput
            v-model="username"
            label="Username"
            autocomplete="username"
            :error="errorMsg || undefined"
          />
          <KInput
            v-model="password"
            label="Password"
            type="password"
            placeholder="••••••••••"
            autocomplete="current-password"
          />
          <KButton
            type="submit"
            variant="primary"
            block
            :loading="submitting"
            style="margin-top: 8px"
          >
            Sign in
          </KButton>
          <a
            v-if="health?.oidc_enabled || oidcConfig?.enabled"
            href="/api/v1/auth/oidc/login"
            class="u-btn u-btn-secondary u-btn-block"
            style="text-decoration: none"
          >
            Sign in with {{ health?.oidc_provider || oidcConfig?.provider_name || 'OIDC' }}
          </a>
          <p
            v-if="oidcConfig?.allow_dev_hints"
            style="margin: 4px 0 0; font-size: 13px; color: var(--ink-muted)"
          >
            Default dev account: <span class="u-mono">admin</span> / <span class="u-mono">homemanager</span>
          </p>
          <p
            v-else-if="oidcConfig?.mode === 'trusted-proxy'"
            style="margin: 4px 0 0; font-size: 13px; color: var(--ink-muted)"
          >
            Trusted-proxy SSO active. Authenticate via your Authentik outpost proxy.
          </p>
        </form>
      </div>

      <span style="position: relative; z-index: 1; font-size: 13px; color: var(--ink-muted)">
        homemanager · {{ health?.storage || 'memory' }} store
      </span>
    </div>

    <div class="h-login-right">
      <div class="u-section-head">
        <h2 class="u-section-title">Protocol bridges</h2>
      </div>
      <div class="u-table-wrap">
        <table class="u-table is-dense">
          <thead>
            <tr>
              <th>Protocol</th>
              <th>Transport</th>
              <th>Status</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="p in protocolCapabilities" :key="p.protocol">
              <td><span class="u-name">{{ p.protocol }}</span></td>
              <td class="is-mono is-muted">{{ p.transport }}</td>
              <td>
                <KStatus :tone="p.status === 'Supported' ? 'success' : 'info'">
                  {{ p.status }}
                </KStatus>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <span class="u-spacer" />
      <p style="margin: 0; font-size: 13px; line-height: 18px; color: var(--ink-muted)">
        Unified Rust control plane for smart-home bridges, YAML automations, and live Timescale telemetry.
      </p>
    </div>
  </div>
</template>
