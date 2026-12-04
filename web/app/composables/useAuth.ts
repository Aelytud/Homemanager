export interface HomemanagerUser {
  id: string
  username: string
  display_name: string
  email?: string | null
  role: string
}

export interface ApiTokenItem {
  id: string
  name: string
  token_prefix: string
  last_used_at?: string | null
  created_at: string
}

export function useAuth() {
  const user = useState<HomemanagerUser | null>('auth-user', () => null)
  const checked = useState<boolean>('auth-checked', () => false)

  async function fetchMe(): Promise<HomemanagerUser | null> {
    try {
      const res = await $fetch<{ user: HomemanagerUser }>('/api/v1/auth/me')
      user.value = res.user
    } catch {
      user.value = null
    } finally {
      checked.value = true
    }
    return user.value
  }

  async function login(username: string, password: string): Promise<HomemanagerUser> {
    const res = await $fetch<{ token: string; user: HomemanagerUser }>('/api/v1/auth/login', {
      method: 'POST',
      body: { username, password }
    })
    user.value = res.user
    checked.value = true
    return res.user
  }

  async function logout() {
    try {
      await $fetch('/api/v1/auth/logout', { method: 'POST' })
    } finally {
      user.value = null
    }
  }

  async function listTokens(): Promise<ApiTokenItem[]> {
    const res = await $fetch<{ tokens: ApiTokenItem[] }>('/api/v1/auth/tokens')
    return res.tokens
  }

  async function createToken(name: string): Promise<{ token: string; record: ApiTokenItem }> {
    return await $fetch('/api/v1/auth/tokens', {
      method: 'POST',
      body: { name }
    })
  }

  async function deleteToken(id: string): Promise<void> {
    await $fetch(`/api/v1/auth/tokens/${id}`, { method: 'DELETE' })
  }

  return {
    user,
    checked,
    fetchMe,
    login,
    logout,
    listTokens,
    createToken,
    deleteToken
  }
}
