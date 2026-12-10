import { api } from './client.js';
import type {
  ApiTokenItem,
  AreaItem,
  AutomationItem,
  DashboardLayoutResponse,
  DashboardWidgetDto,
  EnergyDashboard,
  SceneItem
} from '../types/homemanager.js';

export const homeApi = {
  getEnergy(range: 'day' | 'week' | 'month' = 'day'): Promise<EnergyDashboard> {
    return api.get<EnergyDashboard>(`/api/v1/energy?range=${range}`);
  },
  getHomeDashboard(): Promise<DashboardLayoutResponse> {
    return api.get<DashboardLayoutResponse>('/api/v1/dashboards/home');
  },
  saveHomeDashboard(widgets: DashboardWidgetDto[]): Promise<DashboardLayoutResponse> {
    return api.put<DashboardLayoutResponse>('/api/v1/dashboards/home', { widgets });
  },
  resetHomeDashboard(): Promise<DashboardLayoutResponse> {
    return api.delete<DashboardLayoutResponse>('/api/v1/dashboards/home');
  },
  createArea(area: Omit<AreaItem, 'id'> & { id?: string }): Promise<{ area: AreaItem }> {
    return api.post('/api/v1/areas', { id: area.id ?? '', ...area });
  },
  updateArea(id: string, area: AreaItem): Promise<{ area: AreaItem }> {
    return api.put(`/api/v1/areas/${id}`, area);
  },
  deleteArea(id: string): Promise<void> {
    return api.delete(`/api/v1/areas/${id}`);
  },
  createAutomation(auto: AutomationItem): Promise<{ automation: AutomationItem }> {
    return api.post('/api/v1/automations', auto);
  },
  updateAutomation(id: string, auto: AutomationItem): Promise<{ automation: AutomationItem }> {
    return api.put(`/api/v1/automations/${id}`, auto);
  },
  deleteAutomation(id: string): Promise<void> {
    return api.delete(`/api/v1/automations/${id}`);
  },
  createScene(scene: SceneItem): Promise<{ scene: SceneItem }> {
    return api.post('/api/v1/scenes', scene);
  },
  updateScene(id: string, scene: SceneItem): Promise<{ scene: SceneItem }> {
    return api.put(`/api/v1/scenes/${id}`, scene);
  },
  deleteScene(id: string): Promise<void> {
    return api.delete(`/api/v1/scenes/${id}`);
  }
};

export const tokensApi = {
  list(): Promise<{ tokens: ApiTokenItem[] }> {
    return api.get<{ tokens: ApiTokenItem[] }>('/api/v1/tokens');
  },
  create(name: string): Promise<{ token: string; record: ApiTokenItem }> {
    return api.post<{ token: string; record: ApiTokenItem }>('/api/v1/tokens', { name });
  },
  revoke(id: string): Promise<void> {
    return api.delete<void>(`/api/v1/tokens/${id}`);
  }
};
