import { api } from './client.js';
import type { ApiTokenItem, InstanceInfo } from '../types/homemanager.js';

/** The editable home files (`home.dir`). */
export type HomeFile = 'areas' | 'automations' | 'scenes';

export const homeApi = {
  instance: () => api.get<InstanceInfo>('/instance'),
  getFile: (file: HomeFile) =>
    api.get<{ name: string; yaml: string }>(`/home/${encodeURIComponent(file)}`),
  saveFile: (file: HomeFile, yaml: string) =>
    api.put<void>(`/home/${encodeURIComponent(file)}`, { yaml })
};

export const tokensApi = {
  list: () => api.get<{ tokens: ApiTokenItem[] }>('/tokens'),
  create: (name: string) => api.post<{ token: string; record: ApiTokenItem }>('/tokens', { name }),
  remove: (id: string) => api.delete(`/tokens/${encodeURIComponent(id)}`)
};
