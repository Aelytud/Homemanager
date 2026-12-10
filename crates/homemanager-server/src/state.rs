use std::sync::Arc;

use homemanager_bridges::BridgeManager;
use homemanager_core::automation::AutomationEngine;
use homemanager_core::config::Config;
use homemanager_core::home::HomeStore;
use homemanager_core::registry::StateRegistry;
use homemanager_db::StateStore;

/// Shared handler state. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    /// `areas.yaml`, `automations.yaml`, `scenes.yaml` (hot-reloaded, editable).
    pub home: Arc<HomeStore>,
    pub registry: Arc<StateRegistry>,
    pub store: Arc<dyn StateStore>,
    pub bridges: Arc<BridgeManager>,
    pub automation: Arc<AutomationEngine>,
    pub rbac: kronos_rbac::RbacService,
}
