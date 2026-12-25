import { api } from './client.js';
import type {
  ApiTokenItem,
  AreaItem,
  AutomationItem,
  BridgeConfigItem,
  BridgeItem,
  DashboardLayoutResponse,
  DashboardWidgetDto,
  DesignAnswer,
  DesignOptions,
  DeviceItem,
  EnergyDashboard,
  EntityItem,
  SceneItem
} from '../types/homemanager.js';

export const homeApi = {
  getEnergy(range: 'day' | 'week' | 'month' = 'day'): Promise<EnergyDashboard> {
    return api.get<EnergyDashboard>(`/api/v1/energy?range=${range}`);
  },
  listDashboards(): Promise<DashboardLayoutResponse[]> {
    return api.get<DashboardLayoutResponse[]>('/api/v1/dashboards');
  },
  createDashboard(title: string, icon?: string | null): Promise<DashboardLayoutResponse> {
    return api.post<DashboardLayoutResponse>('/api/v1/dashboards', { title, icon: icon ?? null });
  },
  saveDashboard(
    id: string,
    body: { widgets: DashboardWidgetDto[]; title?: string; icon?: string | null; position?: number }
  ): Promise<DashboardLayoutResponse> {
    return api.put<DashboardLayoutResponse>(`/api/v1/dashboards/${encodeURIComponent(id)}`, body);
  },
  resetDashboard(id: string): Promise<DashboardLayoutResponse> {
    return api.post<DashboardLayoutResponse>(`/api/v1/dashboards/${encodeURIComponent(id)}/reset`, {});
  },
  /** Proposes layouts; nothing is saved. */
  designDashboard(id: string, body: { options: DesignOptions; wish: string; ai: boolean; style?: string }): Promise<DesignAnswer> {
    return api.post(`/api/v1/dashboards/${encodeURIComponent(id)}/design`, body);
  },
  /** Devices that joined lately and are not on this dashboard, with cards for them. */
  missingDevices(id: string): Promise<{ devices: { id: string; name: string }[]; widgets: DashboardWidgetDto[] }> {
    return api.get(`/api/v1/dashboards/${encodeURIComponent(id)}/missing`);
  },
  deleteDashboard(id: string): Promise<void> {
    return api.delete<void>(`/api/v1/dashboards/${encodeURIComponent(id)}`);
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
  },
  updateDevice(
    id: string,
    body: { name?: string; areaId?: string | null }
  ): Promise<{ device: DeviceItem }> {
    return api.patch(`/api/v1/devices/${encodeURIComponent(id)}`, body);
  },
  deleteDevice(id: string): Promise<void> {
    return api.delete(`/api/v1/devices/${encodeURIComponent(id)}`);
  },
  updateEntity(
    id: string,
    body: { name?: string; areaId?: string | null; energyRole?: string | null }
  ): Promise<{ entity: EntityItem }> {
    return api.patch(`/api/v1/entities/${encodeURIComponent(id)}`, body);
  },
  deleteEntity(id: string): Promise<void> {
    return api.delete(`/api/v1/entities/${encodeURIComponent(id)}`);
  },
  listBridgeConfigs(): Promise<{ configs: BridgeConfigItem[] }> {
    return api.get<{ configs: BridgeConfigItem[] }>('/api/v1/bridges/configs');
  },
  updateBridgeConfig(
    id: string,
    body: { enabled: boolean; endpoint: string; config: Record<string, unknown> }
  ): Promise<{ bridge: BridgeItem }> {
    return api.put(`/api/v1/bridges/${encodeURIComponent(id)}/config`, body);
  },
  deleteBridgeConfig(id: string): Promise<{ bridge: BridgeItem }> {
    return api.delete(`/api/v1/bridges/${encodeURIComponent(id)}/config`);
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
