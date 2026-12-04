import type { ApiTokenItem, HomemanagerUser } from '../types/homemanager.js';

export class ApiError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

export async function apiFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const headers = new Headers(init?.headers);
  if (init?.body !== undefined && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }

  const res = await fetch(path, {
    credentials: 'include',
    ...init,
    headers
  });

  if (!res.ok) {
    let msg = `${res.status} ${res.statusText}`;
    try {
      const body = (await res.json()) as {
        message?: string;
        error?: string;
        data?: { message?: string };
      };
      if (typeof body.message === 'string' && body.message) msg = body.message;
      else if (typeof body.error === 'string' && body.error) msg = body.error;
      else if (body.data && typeof body.data.message === 'string') msg = body.data.message;
    } catch {
      // ignore non-JSON error payloads
    }
    throw new ApiError(res.status, msg);
  }

  if (res.status === 204) {
    return undefined as T;
  }

  const text = await res.text();
  if (!text) {
    return undefined as T;
  }
  return JSON.parse(text) as T;
}

export const authApi = {
  getMe: () => apiFetch<{ user: HomemanagerUser }>('/api/v1/auth/me'),
  login: (username: string, password: string) =>
    apiFetch<{ token: string; user: HomemanagerUser }>('/api/v1/auth/login', {
      method: 'POST',
      body: JSON.stringify({ username, password })
    }),
  logout: () => apiFetch<void>('/api/v1/auth/logout', { method: 'POST' }),
  listTokens: () => apiFetch<{ tokens: ApiTokenItem[] }>('/api/v1/auth/tokens'),
  createToken: (name: string) =>
    apiFetch<{ token: string; record: ApiTokenItem }>('/api/v1/auth/tokens', {
      method: 'POST',
      body: JSON.stringify({ name })
    }),
  deleteToken: (id: string) =>
    apiFetch<void>(`/api/v1/auth/tokens/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  getOidcConfig: () =>
    apiFetch<{
      mode?: string;
      allow_dev_hints?: boolean;
      enabled: boolean;
      provider_name: string;
    }>('/api/v1/auth/oidc/config'),
  getHealth: () =>
    apiFetch<{
      instance: string;
      storage: string;
      auth_mode?: string;
      oidc_enabled: boolean;
      oidc_provider: string;
    }>('/api/v1/health')
};

export const configApi = {
  getYaml: (name: string) =>
    apiFetch<{ name: string; yaml: string }>(`/api/v1/config/${encodeURIComponent(name)}`),
  saveYaml: (name: string, yaml: string) =>
    apiFetch<void>(`/api/v1/config/${encodeURIComponent(name)}`, {
      method: 'PUT',
      body: JSON.stringify({ yaml })
    })
};
